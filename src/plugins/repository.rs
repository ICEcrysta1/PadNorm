//! 在线仓库的来源配置、清单获取与插件目录下载；安装和更新由管理模块负责。

use crate::i18n::message;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, VecDeque},
    fs, io,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use ureq::http::Uri;

pub const OFFICIAL_URL: &str =
    "https://raw.githubusercontent.com/icecrysta1/padnorm_plugins/HEAD/online_repo.yaml";

/// 官方源独立生成，草稿只能添加、移除和启停第三方源。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sources {
    third_party: Vec<Source>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub url: String,
    pub enabled: bool,
}

impl Source {
    pub fn is_official(&self) -> bool {
        self.url == OFFICIAL_URL
    }
}

impl Sources {
    /// 官方源总在首位并保持启用，随后按添加顺序返回第三方源。
    pub fn list(&self) -> Vec<Source> {
        std::iter::once(Source {
            url: OFFICIAL_URL.into(),
            enabled: true,
        })
        .chain(self.third_party.iter().cloned())
        .collect()
    }

    pub fn add(&mut self, address: &str) -> io::Result<()> {
        let url = index_url(address)?;
        if url == OFFICIAL_URL || self.third_party.iter().any(|source| source.url == url) {
            return Err(super::invalid(message::err_repository_exists()));
        }
        self.third_party.push(Source { url, enabled: true });
        Ok(())
    }

    pub fn remove(&mut self, address: &str) -> io::Result<()> {
        let url = index_url(address)?;
        let position = self
            .third_party
            .iter()
            .position(|source| source.url == url)
            .ok_or_else(|| super::invalid(message::err_repository_remove()))?;
        self.third_party.remove(position);
        Ok(())
    }

    pub fn set_enabled(&mut self, address: &str, enabled: bool) -> io::Result<()> {
        let url = index_url(address)?;
        let source = self
            .third_party
            .iter_mut()
            .find(|source| source.url == url)
            .ok_or_else(|| super::invalid(message::err_repository_toggle()))?;
        source.enabled = enabled;
        Ok(())
    }

    pub(crate) fn validate(&mut self) -> io::Result<()> {
        let mut urls = BTreeSet::from([OFFICIAL_URL.to_owned()]);
        for source in &mut self.third_party {
            source.url = index_url(&source.url)?;
            if !urls.insert(source.url.clone()) {
                return Err(super::invalid(message::err_repository_duplicate(
                    &source.url,
                )));
            }
        }
        Ok(())
    }

    /// 按 url 三方合并第三方仓库：草稿改过的仓库（启停/新增/删除）优先，草稿未触碰的
    /// 仓库采纳外部值，外部其它改动得以保留。顺序先随外部、再补草稿独有的新增。
    pub(crate) fn merge_three_way(base: &Self, ours: &Self, theirs: &Self) -> Self {
        let find = |sources: &Self, url: &str| {
            sources
                .third_party
                .iter()
                .find(|source| source.url == url)
                .cloned()
        };
        let mut third_party = Vec::new();
        let mut seen = BTreeSet::new();
        for external in &theirs.third_party {
            let base_source = find(base, &external.url);
            let draft_source = find(ours, &external.url);
            // 草稿未改（含双方均无）采纳外部；草稿改过则草稿赢。
            let merged = if draft_source == base_source {
                Some(external.clone())
            } else {
                draft_source
            };
            if let Some(source) = merged {
                third_party.push(source);
            }
            seen.insert(external.url.clone());
        }
        for draft in &ours.third_party {
            if seen.contains(&draft.url) {
                continue;
            }
            // 外部已无此仓库：草稿未改则采纳外部删除，草稿改过/新增则保留草稿。
            if find(base, &draft.url).as_ref() != Some(draft) {
                third_party.push(draft.clone());
            }
            seen.insert(draft.url.clone());
        }
        Self { third_party }
    }
}

/// 对应 online_repo.yaml 的每项；download_url 是能力声明地址，不是压缩包。
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Plugin {
    pub id: String,
    pub guid: String,
    pub name: padnorm_plugin_api::LocalizedText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_language: Option<String>,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license: String,
    #[serde(default)]
    pub description: padnorm_plugin_api::LocalizedText,
    pub download_url: String,
    /// 在线预览只持有声明和 PNG，不进入插件注册表或运行时。
    #[serde(skip)]
    pub manifest: Option<Arc<super::Manifest>>,
    /// 预览校验过的清单原文；安装时直接落盘，不重复下载。
    #[serde(skip)]
    pub manifest_text: Option<Arc<str>>,
    #[cfg(windows)]
    #[serde(skip)]
    pub logo: Option<Arc<super::PngIcon>>,
    #[serde(skip)]
    pub preview_error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Index {
    pub source: Source,
    pub plugins: Vec<Plugin>,
    /// 最近一次成功获取清单的 Unix 秒数，失败时保留旧值和旧清单。
    pub fetched_at: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub indexes: Vec<Index>,
}

#[derive(Clone, Debug)]
pub(crate) enum Update {
    Index(Index),
    Plugin(String, Box<Plugin>),
}

#[derive(Clone, Copy)]
enum PreviewStage {
    Manifest,
    #[cfg(windows)]
    Logo,
}

impl Catalog {
    /// 清单先发布，随后并发补齐声明和图标；同步请求由后台任务调用。
    pub(crate) fn refresh(&mut self, sources: &[Source], publish: impl Fn(Update) + Sync) {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        let mut previous = std::mem::take(&mut self.indexes);
        self.indexes = std::thread::scope(|scope| {
            let requests: Vec<_> = sources
                .iter()
                .cloned()
                .map(|source| {
                    let old = previous
                        .iter()
                        .position(|index| index.source.url == source.url)
                        .map(|position| previous.remove(position));
                    let agent = agent.clone();
                    let publish = &publish;
                    scope.spawn(move || {
                        let mut index = old.unwrap_or(Index {
                            source: source.clone(),
                            plugins: Vec::new(),
                            fetched_at: None,
                            error: None,
                        });
                        index.source = source;
                        if !index.source.enabled {
                            index.plugins.clear();
                            index.fetched_at = None;
                            index.error = None;
                            return index;
                        }
                        match fetch(&agent, &index.source.url) {
                            Ok(mut plugins) => {
                                for plugin in &mut plugins {
                                    // 已发布版本的成功预览按身份、版本和声明地址复用。
                                    if let Some(cached) = index.plugins.iter().find(|cached| {
                                        cached.guid == plugin.guid
                                            && cached.version == plugin.version
                                            && cached.download_url == plugin.download_url
                                    }) {
                                        plugin.manifest = cached.manifest.clone();
                                        plugin.manifest_text = cached.manifest_text.clone();
                                        #[cfg(windows)]
                                        {
                                            plugin.logo = cached.logo.clone();
                                        }
                                    }
                                }
                                index.plugins = plugins;
                                index.fetched_at = Some(
                                    SystemTime::now()
                                        .duration_since(UNIX_EPOCH)
                                        .unwrap_or_default()
                                        .as_secs(),
                                );
                                index.error = None;
                            }
                            Err(error) => {
                                let error = error.to_string();
                                crate::messages::error(
                                    crate::messages::Category::Plugin,
                                    crate::i18n::display::context(&index.source.url, &error),
                                );
                                index.error = Some(error);
                            }
                        }
                        publish(Update::Index(index.clone()));
                        index
                    })
                })
                .collect();
            requests
                .into_iter()
                .map(|request| request.join().expect("仓库获取线程异常退出"))
                .collect()
        });
        self.refresh_plugins(&agent, &publish);
    }

    fn refresh_plugins(&mut self, agent: &ureq::Agent, publish: &(impl Fn(Update) + Sync)) {
        let plugins: VecDeque<_> = self
            .indexes
            .iter_mut()
            .filter(|index| index.source.enabled && index.error.is_none())
            .flat_map(|index| {
                let source = &index.source.url;
                index
                    .plugins
                    .iter_mut()
                    .map(move |plugin| (PreviewStage::Manifest, source, plugin))
            })
            .collect();
        let workers = plugins.len().min(8);
        let pending = Mutex::new(plugins);
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let next = pending.lock().expect("插件预览队列锁已中毒").pop_front();
                        let Some((stage, source, plugin)) = next else {
                            break;
                        };
                        let result = match stage {
                            PreviewStage::Manifest => plugin.load_manifest(agent),
                            #[cfg(windows)]
                            PreviewStage::Logo => plugin.load_logo(agent),
                        };
                        if !matches!(result, Ok(false)) {
                            let error = result.err().map(|error| error.to_string());
                            if let Some(error) = &error {
                                crate::messages::error(
                                    crate::messages::Category::Plugin,
                                    crate::i18n::display::context(source, error),
                                );
                            }
                            plugin.preview_error = error;
                            publish(Update::Plugin(source.clone(), Box::new(plugin.clone())));
                        }
                        #[cfg(windows)]
                        if matches!(stage, PreviewStage::Manifest) && plugin.manifest.is_some() {
                            // 图标排在尚未开始的能力请求之后，不等待慢能力请求全部结束。
                            pending.lock().expect("插件预览队列锁已中毒").push_back((
                                PreviewStage::Logo,
                                source,
                                plugin,
                            ));
                        }
                    }
                });
            }
        });
    }

    pub(crate) fn update(&mut self, update: Update) {
        match update {
            Update::Index(index) => {
                if let Some(current) = self
                    .indexes
                    .iter_mut()
                    .find(|current| current.source.url == index.source.url)
                {
                    *current = index;
                } else {
                    self.indexes.push(index);
                }
            }
            Update::Plugin(source, plugin) => {
                if let Some(current) = self
                    .indexes
                    .iter_mut()
                    .find(|index| index.source.enabled && index.source.url == source)
                    .and_then(|index| {
                        index.plugins.iter_mut().find(|current| {
                            current.guid == plugin.guid
                                && current.version == plugin.version
                                && current.download_url == plugin.download_url
                        })
                    })
                {
                    *current = *plugin;
                }
            }
        }
    }
}

fn fetch(agent: &ureq::Agent, url: &str) -> io::Result<Vec<Plugin>> {
    let content = agent
        .get(url)
        .header("User-Agent", "PadNorm")
        .call()
        .map_err(io::Error::other)?
        .body_mut()
        .read_to_string()
        .map_err(io::Error::other)?;
    let mut plugins: Vec<Plugin> = serde_saphyr::from_str(&content).map_err(io::Error::other)?;
    let mut guids = BTreeSet::new();
    for plugin in &mut plugins {
        let language = plugin.default_language.as_deref();
        let language = language.unwrap_or(super::DEFAULT_LANGUAGE);
        super::validate_identity(&plugin.id, &plugin.guid, &plugin.name, language)?;
        plugin.guid.make_ascii_lowercase();
        if !guids.insert(plugin.guid.clone()) {
            return Err(super::invalid(message::err_repository_duplicate_guid(
                &plugin.guid,
            )));
        }
        http_url(&plugin.download_url)?;
    }
    Ok(plugins)
}

impl Plugin {
    fn fetch_manifest(&self, agent: &ureq::Agent) -> io::Result<(String, super::Manifest)> {
        http_url(&self.download_url)?;
        let content = agent
            .get(&self.download_url)
            .header("User-Agent", "PadNorm")
            .call()
            .map_err(io::Error::other)?
            .body_mut()
            .read_to_string()
            .map_err(io::Error::other)?;
        let mut manifest: super::Manifest =
            serde_saphyr::from_str(&content).map_err(io::Error::other)?;
        super::validate_manifest(&manifest)?;
        if !manifest.guid.eq_ignore_ascii_case(&self.guid) || manifest.version != self.version {
            return Err(super::invalid(message::err_repository_manifest_mismatch()));
        }
        manifest.guid.make_ascii_lowercase();
        Ok((content, manifest))
    }

    fn load_manifest(&mut self, agent: &ureq::Agent) -> io::Result<bool> {
        if self.manifest.is_some() {
            return Ok(false);
        }
        let (content, manifest) = self.fetch_manifest(agent)?;
        self.manifest = Some(Arc::new(manifest));
        self.manifest_text = Some(Arc::from(content));
        Ok(true)
    }

    #[cfg(windows)]
    fn load_logo(&mut self, agent: &ureq::Agent) -> io::Result<bool> {
        if self.logo.is_some() {
            return Ok(false);
        }
        if let Some(path) = self
            .manifest
            .as_ref()
            .and_then(|manifest| manifest.logo.as_ref())
        {
            // 只获取声明中的 PNG，能力、配置和主题预览均不调用插件逻辑。
            if !path.to_ascii_lowercase().ends_with(".png") {
                return Err(super::invalid(message::err_plugin_preview_png()));
            }
            let url = file_url(&self.download_url, path)?;
            let bytes = agent
                .get(&url)
                .header("User-Agent", "PadNorm")
                .call()
                .map_err(io::Error::other)?
                .body_mut()
                .read_to_vec()
                .map_err(io::Error::other)?;
            // 在 PNG 解码分配像素缓冲区前限制尺寸。
            if bytes.get(..16) != Some(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
                return Err(super::invalid(message::err_plugin_preview_png()));
            }
            let dimensions = bytes
                .get(16..24)
                .ok_or_else(|| super::invalid(message::err_plugin_preview_png()))?;
            if dimensions
                .as_chunks::<4>()
                .0
                .iter()
                .any(|value| u32::from_be_bytes(*value) > 4096)
            {
                return Err(super::invalid(message::err_plugin_preview_png()));
            }
            let image = resvg::tiny_skia::Pixmap::decode_png(&bytes).map_err(io::Error::other)?;
            self.logo = Some(Arc::new(super::PngIcon::from_pixmap(image)));
            return Ok(true);
        }
        Ok(false)
    }
}

/// 按 manifest.yaml 中的相对文件列表下载，不依赖任何代码托管平台的 API。
pub(crate) fn download(plugin: &Plugin, destination: &Path) -> io::Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    // 预览已下载并校验过清单时直接复用；未预览或预览失败才重新获取。
    let (content, manifest) = match (&plugin.manifest, &plugin.manifest_text) {
        (Some(manifest), Some(text)) => (text.to_string(), manifest.as_ref().clone()),
        _ => plugin.fetch_manifest(&agent)?,
    };
    if !manifest.files.iter().any(|file| file == "main.lua") {
        return Err(super::invalid(message::err_repository_missing_main()));
    }
    let manifest_path =
        crate::paths::checked_target(Some(destination), Path::new("manifest.yaml"))?;
    fs::create_dir_all(destination)?;
    fs::write(manifest_path, content)?;
    for file in &manifest.files {
        if file.eq_ignore_ascii_case("manifest.yaml") {
            continue;
        }
        let target = crate::paths::checked_target(Some(destination), Path::new(file))?;
        let url = file_url(&plugin.download_url, file)?;
        let mut response = agent
            .get(&url)
            .header("User-Agent", "PadNorm")
            .call()
            .map_err(io::Error::other)?;
        fs::create_dir_all(target.parent().expect("插件文件位于下载目录内"))?;
        io::copy(
            &mut response.body_mut().as_reader(),
            &mut fs::File::create(target)?,
        )?;
    }
    Ok(())
}

fn file_url(manifest_url: &str, file: &str) -> io::Result<String> {
    super::validate_relative_file(file)?;
    let uri = http_url(manifest_url)?;
    let parent = uri.path().rsplit_once('/').map_or("", |(parent, _)| parent);
    // 文件名按 URL 路径编码，不能把 ?、#、% 或中文误当成链接语法。
    let mut encoded = String::new();
    for byte in file.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    Ok(format!(
        "{}://{}{parent}/{encoded}",
        uri.scheme_str().expect("已验证 HTTP(S)"),
        uri.authority().expect("已验证服务器地址")
    ))
}

fn http_url(address: &str) -> io::Result<Uri> {
    let uri: Uri = address
        .parse()
        .map_err(|error| super::invalid(message::err_repository_invalid_url(&error)))?;
    if !matches!(uri.scheme_str(), Some("http" | "https")) || uri.host().is_none() {
        return Err(super::invalid(message::err_repository_http()));
    }
    Ok(uri)
}

/// GitHub 仓库根链接使用默认分支的 online_repo.yaml；也接受直接索引链接。
fn index_url(address: &str) -> io::Result<String> {
    let address = address.trim();
    let uri = http_url(address)?;
    if uri
        .host()
        .is_some_and(|host| host.eq_ignore_ascii_case("github.com"))
    {
        let parts: Vec<_> = uri.path().trim_matches('/').split('/').collect();
        if parts.len() == 2 && !parts[0].is_empty() && !parts[1].is_empty() {
            let owner = parts[0].to_ascii_lowercase();
            let repo = parts[1].trim_end_matches(".git").to_ascii_lowercase();
            if repo.is_empty() {
                return Err(super::invalid(message::err_repository_github_name()));
            }
            return Ok(format!(
                "https://raw.githubusercontent.com/{owner}/{repo}/HEAD/online_repo.yaml"
            ));
        }
        if parts.len() >= 5 && parts[2] == "blob" {
            return Ok(format!(
                "https://raw.githubusercontent.com/{}/{}/{}",
                parts[0].to_ascii_lowercase(),
                parts[1].to_ascii_lowercase(),
                parts[3..].join("/")
            ));
        }
        return Err(super::invalid(message::err_repository_github_root()));
    }
    Ok(uri.to_string())
}

#[cfg(test)]
#[path = "../../tests/src/plugins/repository_test.rs"]
mod tests;
