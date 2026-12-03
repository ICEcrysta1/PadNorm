//! 在线仓库的来源配置、清单获取与插件目录下载；安装和更新由管理模块负责。

use std::collections::BTreeSet;
use std::collections::VecDeque;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use padnorm_message::Text;
use padnorm_message::ToText;
use padnorm_message::message;
use padnorm_plugin_api::DEFAULT_LANGUAGE;
use padnorm_plugin_api::Manifest;
use serde::Deserialize;
use serde::Serialize;
use ureq::http::Uri;

use super::manifest::invalid;
use super::manifest::validate_identity;
use super::manifest::validate_manifest;
use super::manifest::validate_relative_file;
use crate::files::io::WriteMode;
use crate::files::io::checked_target;
use crate::files::io::save_file;
use crate::files::io::save_stream;
use crate::integrations::output::Category;
use crate::integrations::output::Output;
use crate::settings::apply_draft_diff;

pub const OFFICIAL_URL: &str =
    "https://raw.githubusercontent.com/icecrysta1/padnorm_plugins/HEAD/online_repo.yaml";

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// 距上次抓取的秒数，系统时间回拨时按零处理。
#[cfg(padnorm_desktop)]
pub(crate) fn age_since(timestamp: u64) -> u64 {
    unix_seconds().saturating_sub(timestamp)
}

fn report_source_error(output: &Output, url: &str, error: &impl ToText) {
    output.error(Category::Plugin, message::message_context(url, error));
}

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
            return Err(invalid(message::err_repository_exists()));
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
            .ok_or_else(|| invalid(message::err_repository_remove()))?;
        self.third_party.remove(position);
        Ok(())
    }

    pub fn set_enabled(&mut self, address: &str, enabled: bool) -> io::Result<()> {
        let url = index_url(address)?;
        let source = self
            .third_party
            .iter_mut()
            .find(|source| source.url == url)
            .ok_or_else(|| invalid(message::err_repository_toggle()))?;
        source.enabled = enabled;
        Ok(())
    }

    pub(crate) fn validate(&mut self) -> io::Result<()> {
        let mut urls = BTreeSet::from([OFFICIAL_URL.to_owned()]);
        for source in &mut self.third_party {
            source.url = index_url(&source.url)?;
            if !urls.insert(source.url.clone()) {
                return Err(invalid(message::err_repository_duplicate(&source.url)));
            }
        }
        Ok(())
    }

    /// 按 url 三方合并第三方仓库：草稿改过的仓库（启停/新增/删除）优先，草稿未触碰的
    /// 仓库采纳外部值，外部其它改动得以保留。顺序先随外部、再补草稿独有的新增。
    pub(crate) fn merge_three_way(base: &Self, ours: &Self, theirs: &Self) -> Self {
        fn find<'a>(sources: &'a Sources, url: &str) -> Option<&'a Source> {
            sources.third_party.iter().find(|source| source.url == url)
        }
        let mut third_party = Vec::new();
        let mut seen = BTreeSet::new();
        for external in &theirs.third_party {
            if let Some(source) = apply_draft_diff(
                &find(base, &external.url),
                &find(ours, &external.url),
                &Some(external),
            ) {
                third_party.push(source.clone());
            }
            seen.insert(&external.url);
        }
        for draft in &ours.third_party {
            if seen.insert(&draft.url)
                && let Some(source) = apply_draft_diff(&find(base, &draft.url), &Some(draft), &None)
            {
                third_party.push(source.clone());
            }
        }
        Self { third_party }
    }
}

/// 远端清单的发布身份。只有匹配该身份的预览可复用或用于下载。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub(crate) struct Release {
    pub guid: String,
    pub version: String,
    pub download_url: String,
}

/// online_repo.yaml 的展示摘要及发布身份。
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Listing {
    pub id: String,
    pub name: padnorm_plugin_api::LocalizedText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_language: Option<String>,
    #[serde(default)]
    pub author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license: String,
    #[serde(default)]
    pub description: padnorm_plugin_api::LocalizedText,
    /// 此版插件最近一次更新的 Unix 秒数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
    #[serde(flatten)]
    pub release: Release,
}

/// 校验后的声明与原文一起缓存，安装直接使用同一份数据。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct VerifiedManifest {
    manifest: Manifest,
    text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Preview {
    #[default]
    Pending,
    Failed,
    Ready {
        package: Arc<VerifiedManifest>,
        logo: Option<Arc<super::PngIcon>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub(crate) listing: Listing,
    preview: Preview,
}

impl From<Listing> for Plugin {
    fn from(listing: Listing) -> Self {
        Self {
            listing,
            preview: Preview::Pending,
        }
    }
}

impl Plugin {
    pub(crate) fn release(&self) -> &Release {
        &self.listing.release
    }

    pub(crate) fn manifest(&self) -> Option<&Manifest> {
        match &self.preview {
            Preview::Ready { package, .. } => Some(&package.manifest),
            _ => None,
        }
    }

    #[cfg(any(padnorm_desktop, test))]
    pub(crate) fn logo(&self) -> Option<&Arc<super::PngIcon>> {
        match &self.preview {
            Preview::Ready { logo, .. } => logo.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn is_preview_pending(&self) -> bool {
        matches!(self.preview, Preview::Pending)
    }
}

#[derive(Clone, Debug)]
pub struct Index {
    pub source: Source,
    pub plugins: Vec<Plugin>,
    /// 最近一次成功获取清单的 Unix 秒数，失败时保留旧值和旧清单。
    pub fetched_at: Option<u64>,
    pub error: Option<Text>,
}

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub indexes: Vec<Index>,
}

#[derive(Clone, Debug)]
pub(crate) enum Update {
    Index(Index),
    Preview {
        source: String,
        release: Release,
        preview: Preview,
    },
}

#[derive(Clone, Copy)]
enum PreviewStage {
    Manifest,
    Logo,
}

impl Catalog {
    /// 清单先发布，随后并发补齐声明和图标；同步请求由后台任务调用。
    pub(crate) fn refresh(
        &mut self,
        sources: &[Source],
        publish: impl Fn(Update) + Sync,
        output: &Output,
    ) {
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
                            Ok(listings) => {
                                index.plugins = listings
                                    .into_iter()
                                    .map(|listing| {
                                        let mut plugin = Plugin::from(listing);
                                        if let Some(cached) = index
                                            .plugins
                                            .iter()
                                            .find(|cached| cached.release() == plugin.release())
                                            && matches!(cached.preview, Preview::Ready { .. })
                                        {
                                            plugin.preview = cached.preview.clone();
                                        }
                                        plugin
                                    })
                                    .collect();
                                index.fetched_at = Some(unix_seconds());
                                index.error = None;
                            }
                            Err(error) => {
                                let error = Text::from(error);
                                report_source_error(output, &index.source.url, &error);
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
                .map(|request| {
                    request
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect()
        });
        self.refresh_plugins(&agent, &publish, output);
    }

    fn refresh_plugins(
        &mut self,
        agent: &ureq::Agent,
        publish: &(impl Fn(Update) + Sync),
        output: &Output,
    ) {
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
                        // 锁内只取放队列元素，下载和发布均在释放锁后进行。
                        let next = pending
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .pop_front();
                        let Some((stage, source, plugin)) = next else {
                            break;
                        };
                        let result = match stage {
                            PreviewStage::Manifest => plugin.load_manifest(agent),
                            PreviewStage::Logo => plugin.load_logo(agent),
                        };
                        let changed = match result {
                            Ok(changed) => changed,
                            Err(error) => {
                                report_source_error(output, source, &error);
                                if matches!(stage, PreviewStage::Manifest) {
                                    plugin.preview = Preview::Failed;
                                    true
                                } else {
                                    false
                                }
                            }
                        };
                        if changed {
                            publish(Update::Preview {
                                source: source.clone(),
                                release: plugin.release().clone(),
                                preview: plugin.preview.clone(),
                            });
                        }
                        if matches!(stage, PreviewStage::Manifest) && plugin.manifest().is_some() {
                            // 图标排在尚未开始的能力请求之后，不等待慢能力请求全部结束。
                            pending
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .push_back((PreviewStage::Logo, source, plugin));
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
            Update::Preview {
                source,
                release,
                preview,
            } => {
                if let Some(current) = self
                    .indexes
                    .iter_mut()
                    .find(|index| index.source.enabled && index.source.url == source)
                    .and_then(|index| {
                        index
                            .plugins
                            .iter_mut()
                            .find(|current| current.release() == &release)
                    })
                {
                    current.preview = preview;
                }
            }
        }
    }
}

fn fetch(agent: &ureq::Agent, url: &str) -> io::Result<Vec<Listing>> {
    let content = agent
        .get(url)
        .header("User-Agent", "PadNorm")
        .call()
        .map_err(io::Error::other)?
        .body_mut()
        .read_to_string()
        .map_err(io::Error::other)?;
    let mut plugins: Vec<Listing> = serde_saphyr::from_str(&content).map_err(io::Error::other)?;
    let mut guids = BTreeSet::new();
    for plugin in &mut plugins {
        let language = plugin.default_language.as_deref();
        let language = language.unwrap_or(DEFAULT_LANGUAGE);
        validate_identity(&plugin.id, &plugin.release.guid, &plugin.name, language)?;
        plugin.release.guid.make_ascii_lowercase();
        if !guids.insert(plugin.release.guid.clone()) {
            return Err(invalid(message::err_repository_duplicate_guid(
                &plugin.release.guid,
            )));
        }
        http_url(&plugin.release.download_url)?;
    }
    Ok(plugins)
}

impl Release {
    fn fetch_manifest(&self, agent: &ureq::Agent) -> io::Result<VerifiedManifest> {
        http_url(&self.download_url)?;
        let content = agent
            .get(&self.download_url)
            .header("User-Agent", "PadNorm")
            .call()
            .map_err(io::Error::other)?
            .body_mut()
            .read_to_string()
            .map_err(io::Error::other)?;
        let mut manifest: Manifest = serde_saphyr::from_str(&content).map_err(io::Error::other)?;
        validate_manifest(&manifest)?;
        if !manifest.guid.eq_ignore_ascii_case(&self.guid) || manifest.version != self.version {
            return Err(invalid(message::err_repository_manifest_mismatch()));
        }
        manifest.guid.make_ascii_lowercase();
        Ok(VerifiedManifest {
            manifest,
            text: content,
        })
    }
}

impl Plugin {
    fn load_manifest(&mut self, agent: &ureq::Agent) -> io::Result<bool> {
        if matches!(self.preview, Preview::Ready { .. }) {
            return Ok(false);
        }
        self.preview = Preview::Ready {
            package: Arc::new(self.release().fetch_manifest(agent)?),
            logo: None,
        };
        Ok(true)
    }

    fn load_logo(&mut self, agent: &ureq::Agent) -> io::Result<bool> {
        let Preview::Ready { package, logo } = &mut self.preview else {
            return Ok(false);
        };
        if logo.is_some() {
            return Ok(false);
        }
        if let Some(path) = &package.manifest.logo {
            // 只获取声明中的 PNG，能力、配置和主题预览均不调用插件逻辑。
            if !path.to_ascii_lowercase().ends_with(".png") {
                return Err(invalid(message::err_plugin_preview_png()));
            }
            let url = file_url(&self.listing.release.download_url, path)?;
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
                return Err(invalid(message::err_plugin_preview_png()));
            }
            let dimensions = bytes
                .get(16..24)
                .ok_or_else(|| invalid(message::err_plugin_preview_png()))?;
            if dimensions
                .as_chunks::<4>()
                .0
                .iter()
                .any(|value| u32::from_be_bytes(*value) > 4096)
            {
                return Err(invalid(message::err_plugin_preview_png()));
            }
            let image = resvg::tiny_skia::Pixmap::decode_png(&bytes).map_err(io::Error::other)?;
            *logo = Some(Arc::new(super::PngIcon::from_pixmap(image)));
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
    let package = match &plugin.preview {
        Preview::Ready { package, .. } => package.clone(),
        _ => Arc::new(plugin.release().fetch_manifest(&agent)?),
    };
    let manifest = &package.manifest;
    if !manifest.files.iter().any(|file| file == "main.lua") {
        return Err(invalid(message::err_repository_missing_main()));
    }
    let manifest_path = checked_target(Some(destination), Path::new("manifest.yaml"))?;
    save_file(&manifest_path, &package.text, WriteMode::Overwrite)?;
    for file in &manifest.files {
        if file.eq_ignore_ascii_case("manifest.yaml") {
            continue;
        }
        let target = checked_target(Some(destination), Path::new(file))?;
        let url = file_url(&plugin.release().download_url, file)?;
        let mut response = agent
            .get(&url)
            .header("User-Agent", "PadNorm")
            .call()
            .map_err(io::Error::other)?;
        save_stream(&target, response.body_mut().as_reader())?;
    }
    Ok(())
}

fn file_url(manifest_url: &str, file: &str) -> io::Result<String> {
    validate_relative_file(file)?;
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
    let path = format!("{parent}/{encoded}")
        .parse()
        .map_err(|error| invalid(message::err_repository_invalid_url(&Text::raw(error))))?;
    let mut parts = uri.into_parts();
    parts.path_and_query = Some(path);
    Uri::from_parts(parts)
        .map(|uri| uri.to_string())
        .map_err(|error| invalid(message::err_repository_invalid_url(&Text::raw(error))))
}

fn http_url(address: &str) -> io::Result<Uri> {
    let uri: Uri = address
        .parse()
        .map_err(|error| invalid(message::err_repository_invalid_url(&Text::raw(error))))?;
    if !matches!(uri.scheme_str(), Some("http" | "https")) || uri.host().is_none() {
        return Err(invalid(message::err_repository_http()));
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
                return Err(invalid(message::err_repository_github_name()));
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
        return Err(invalid(message::err_repository_github_root()));
    }
    Ok(uri.to_string())
}

#[cfg(test)]
#[path = "../../tests/src/plugins/repository_test.rs"]
mod tests;
