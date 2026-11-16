//! 在线仓库的来源配置、清单获取与插件目录下载；安装和更新由管理模块负责。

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
            return Err(super::invalid(i18n!(err_repository_exists)));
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
            .ok_or_else(|| super::invalid(i18n!(err_repository_remove)))?;
        self.third_party.remove(position);
        Ok(())
    }

    pub fn set_enabled(&mut self, address: &str, enabled: bool) -> io::Result<()> {
        let url = index_url(address)?;
        let source = self
            .third_party
            .iter_mut()
            .find(|source| source.url == url)
            .ok_or_else(|| super::invalid(i18n!(err_repository_toggle)))?;
        source.enabled = enabled;
        Ok(())
    }

    pub(crate) fn validate(&mut self) -> io::Result<()> {
        let mut urls = BTreeSet::from([OFFICIAL_URL.to_owned()]);
        for source in &mut self.third_party {
            source.url = index_url(&source.url)?;
            if !urls.insert(source.url.clone()) {
                return Err(super::invalid(i18n!(err_repository_duplicate, source.url)));
            }
        }
        Ok(())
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
    #[serde(default)]
    pub description: padnorm_plugin_api::LocalizedText,
    pub download_url: String,
    /// 在线预览只持有声明和 PNG，不进入插件注册表或运行时。
    #[serde(skip)]
    pub manifest: Option<Arc<super::Manifest>>,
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
                            Err(error) => index.error = Some(error.to_string()),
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
                            plugin.preview_error = result.err().map(|error| error.to_string());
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
        super::validate_id(&plugin.id)?;
        super::validate_guid(&plugin.guid)?;
        let default_language = plugin.default_language.as_deref().unwrap_or("en");
        super::validate_id(default_language)?;
        super::validate_name(
            plugin
                .name
                .0
                .get(default_language)
                .map_or("", String::as_str),
        )?;
        plugin.guid.make_ascii_lowercase();
        if !guids.insert(plugin.guid.clone()) {
            return Err(super::invalid(i18n!(
                err_repository_duplicate_guid,
                plugin.guid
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
            return Err(super::invalid(i18n!(err_repository_manifest_mismatch)));
        }
        manifest.guid.make_ascii_lowercase();
        Ok((content, manifest))
    }

    fn load_manifest(&mut self, agent: &ureq::Agent) -> io::Result<bool> {
        if self.manifest.is_some() {
            return Ok(false);
        }
        let (_, manifest) = self.fetch_manifest(agent)?;
        self.manifest = Some(Arc::new(manifest));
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
                return Err(super::invalid(i18n!(err_plugin_preview_png)));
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
                return Err(super::invalid(i18n!(err_plugin_preview_png)));
            }
            let dimensions = bytes
                .get(16..24)
                .ok_or_else(|| super::invalid(i18n!(err_plugin_preview_png)))?;
            if dimensions
                .as_chunks::<4>()
                .0
                .iter()
                .any(|value| u32::from_be_bytes(*value) > 4096)
            {
                return Err(super::invalid(i18n!(err_plugin_preview_png)));
            }
            let image = resvg::tiny_skia::Pixmap::decode_png(&bytes).map_err(io::Error::other)?;
            self.logo = Some(Arc::new(super::PngIcon::from_pixmap(image)));
            return Ok(true);
        }
        Ok(false)
    }

    #[cfg(all(test, windows))]
    fn load_preview(&mut self, agent: &ureq::Agent) -> io::Result<()> {
        self.load_manifest(agent)?;
        self.load_logo(agent)?;
        Ok(())
    }
}

/// 按 manifest.yaml 中的相对文件列表下载，不依赖任何代码托管平台的 API。
pub(crate) fn download(plugin: &Plugin, destination: &Path) -> io::Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    let (content, manifest) = plugin.fetch_manifest(&agent)?;
    if !manifest.files.iter().any(|file| file == "main.lua") {
        return Err(super::invalid(i18n!(err_repository_missing_main)));
    }
    fs::create_dir_all(destination)?;
    fs::write(destination.join("manifest.yaml"), content)?;
    for file in &manifest.files {
        if file.eq_ignore_ascii_case("manifest.yaml") {
            continue;
        }
        let url = file_url(&plugin.download_url, file)?;
        let mut response = agent
            .get(&url)
            .header("User-Agent", "PadNorm")
            .call()
            .map_err(io::Error::other)?;
        let target = destination.join(file);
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
        .map_err(|error| super::invalid(i18n!(err_repository_invalid_url, error = error)))?;
    if !matches!(uri.scheme_str(), Some("http" | "https")) || uri.host().is_none() {
        return Err(super::invalid(i18n!(err_repository_http)));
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
                return Err(super::invalid(i18n!(err_repository_github_name)));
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
        return Err(super::invalid(i18n!(err_repository_github_root)));
    }
    Ok(uri.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn refresh_publishes_list_then_prioritizes_capabilities_and_reuses_previews() {
        use std::{
            io::{Read, Write},
            sync::mpsc,
        };

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let guids = [
            "feec8662-65cf-439d-a7d6-3fa2b22d30c4",
            "f9827be8-969b-42fe-9f51-c019b60d8a08",
        ];
        let mut yaml = String::new();
        let mut manifests = std::collections::BTreeMap::new();
        for (name, guid) in ["slow", "fast"].into_iter().zip(guids) {
            yaml.push_str(&format!("- id: {name}\n  guid: {guid}\n  version: '0.1.0'\n  name: {{en: {name}}}\n  download_url: {base}/{name}/manifest.yaml\n"));
            manifests.insert(format!("/{name}/manifest.yaml"), format!("id: {name}\nguid: {guid}\nversion: '0.1.0'\nname: {{en: {name}}}\nlogo: icon.png\nbuttons: [{{id: action, name: {{en: Action}}}}]\n").into_bytes());
        }
        let png = resvg::tiny_skia::Pixmap::new(2, 1)
            .unwrap()
            .encode_png()
            .unwrap();
        let (release, slow) = mpsc::channel();
        let slow = Arc::new(Mutex::new(slow));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        let server = std::thread::spawn(move || {
            // 首次五个请求，第二次刷新仅重新获取清单。
            std::thread::scope(|scope| {
                for _ in 0..6 {
                    let (mut stream, _) = listener.accept().unwrap();
                    let yaml = &yaml;
                    let manifests = &manifests;
                    let png = &png;
                    let slow = &slow;
                    let seen = &seen;
                    scope.spawn(move || {
                        stream
                            .set_read_timeout(Some(Duration::from_secs(3)))
                            .unwrap();
                        let mut request = [0; 4096];
                        let length = stream.read(&mut request).unwrap();
                        let request = String::from_utf8_lossy(&request[..length]);
                        let path = request.split_whitespace().nth(1).unwrap();
                        seen.lock().unwrap().push(path.to_owned());
                        if path == "/slow/manifest.yaml" {
                            slow.lock()
                                .unwrap()
                                .recv_timeout(Duration::from_secs(3))
                                .unwrap();
                        }
                        let bytes = match path {
                            "/online_repo.yaml" => yaml.as_bytes(),
                            "/slow/icon.png" | "/fast/icon.png" => png.as_slice(),
                            _ => manifests
                                .get(path)
                                .expect("预览只请求声明与图标")
                                .as_slice(),
                        };
                        write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            bytes.len()
                        )
                        .unwrap();
                        stream.write_all(bytes).unwrap();
                    });
                }
            });
        });
        let source = Source {
            url: format!("{base}/online_repo.yaml"),
            enabled: true,
        };
        let sources = vec![source.clone()];
        let (published, updates) = mpsc::channel();
        let work = std::thread::spawn(move || {
            let mut catalog = Catalog::default();
            catalog.refresh(&sources, |update| published.send(update).unwrap());
            catalog
        });
        let Update::Index(index) = updates.recv_timeout(Duration::from_secs(3)).unwrap() else {
            panic!("必须先显示列表");
        };
        assert_eq!(index.plugins.len(), 2);
        assert!(
            index
                .plugins
                .iter()
                .all(|plugin| plugin.manifest.is_none() && plugin.logo.is_none())
        );
        let mut visible = Catalog::default();
        visible.update(Update::Index(index));
        let update = updates.recv_timeout(Duration::from_secs(3)).unwrap();
        let Update::Plugin(_, plugin) = &update else {
            panic!("列表后应逐项补齐能力")
        };
        assert_eq!(plugin.id, "fast");
        assert!(plugin.manifest.is_some());
        assert!(plugin.logo.is_none());
        visible.update(update);
        assert!(visible.indexes[0].plugins[1].manifest.is_some());
        assert!(visible.indexes[0].plugins[0].manifest.is_none());
        let update = updates.recv_timeout(Duration::from_secs(3)).unwrap();
        let Update::Plugin(_, plugin) = &update else {
            panic!("能力后应补齐图标")
        };
        assert_eq!(plugin.id, "fast");
        assert!(plugin.logo.is_some());
        visible.update(update);
        release.send(()).unwrap();
        let mut capabilities = BTreeSet::from(["fast".to_owned()]);
        let mut icons = 1;
        for update in updates {
            let Update::Plugin(_, plugin) = &update else {
                panic!("清单只发布一次")
            };
            if plugin.logo.is_some() {
                assert!(capabilities.contains(&plugin.id));
                icons += 1;
            } else {
                capabilities.insert(plugin.id.clone());
            }
            visible.update(update);
        }
        assert_eq!(icons, 2);
        let mut catalog = work.join().unwrap();
        assert_eq!(visible.indexes[0].plugins, catalog.indexes[0].plugins);
        let cached = catalog.indexes[0].plugins.clone();
        let events = Mutex::new(Vec::new());
        catalog.refresh(&[source], |update| events.lock().unwrap().push(update));
        assert_eq!(events.lock().unwrap().len(), 1);
        for (before, after) in cached.iter().zip(&catalog.indexes[0].plugins) {
            assert!(Arc::ptr_eq(
                before.manifest.as_ref().unwrap(),
                after.manifest.as_ref().unwrap()
            ));
            assert!(Arc::ptr_eq(
                before.logo.as_ref().unwrap(),
                after.logo.as_ref().unwrap()
            ));
        }
        server.join().unwrap();
        assert_eq!(requests.lock().unwrap().len(), 6);
    }

    #[cfg(windows)]
    #[test]
    fn preview_only_reads_manifest_and_png_without_registering_or_loading_logic() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let guid = "75aceb2e-0a46-45f6-8746-9ce73550e27f";
        let manifest = format!(
            "id: preview\nguid: {guid}\nname: {{en: Preview}}\nversion: '0.1.0'\nfiles: [main.lua, native.dll, config.yaml, 'images/图标.png']\nconfig: config.yaml\nlogo: images/图标.png\nbuttons: [{{id: action, name: {{en: Action}}}}]\nsticks: [{{id: stick, name: {{en: Stick}}}}]\ntriggers: [{{id: trigger, name: {{en: Trigger}}}}]\nthemes: [{{id: theme, name: {{en: Theme}}}}]\n"
        );
        let mut image = resvg::tiny_skia::Pixmap::new(2, 1).unwrap();
        image.fill(resvg::tiny_skia::Color::from_rgba8(240, 100, 10, 128));
        let png = image.encode_png().unwrap();
        let mut oversized = png.clone();
        oversized[16..20].copy_from_slice(&4097u32.to_be_bytes());
        let invalid_paths = [
            "../outside.png",
            "https://other.example/icon.png",
            "main.lua",
        ];
        let mut responses = vec![
            (
                "/plugin/manifest.yaml".to_owned(),
                manifest.as_bytes().to_vec(),
            ),
            ("/plugin/images/%E5%9B%BE%E6%A0%87.png".to_owned(), png),
        ];
        for path in invalid_paths {
            responses.push((
                "/plugin/manifest.yaml".into(),
                manifest
                    .replace("logo: images/图标.png", &format!("logo: {path}"))
                    .into_bytes(),
            ));
        }
        for bytes in [b"return os.execute('unexpected')".to_vec(), oversized] {
            responses.push(("/plugin/manifest.yaml".into(), manifest.as_bytes().to_vec()));
            responses.push(("/plugin/images/%E5%9B%BE%E6%A0%87.png".into(), bytes));
        }
        responses.push((
            "/plugin/manifest.yaml".into(),
            manifest.replace("logo: images/图标.png\n", "").into_bytes(),
        ));
        responses.push((
            "/plugin/manifest.yaml".into(),
            manifest
                .replace("version: '0.1.0'", "version: '0.2.0'")
                .into_bytes(),
        ));
        let server = std::thread::spawn(move || {
            for (path, content) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = [0; 4096];
                let length = stream.read(&mut request).unwrap();
                // 任何脚本、配置、原生库或越界图标请求都会在这里失败。
                assert!(
                    String::from_utf8_lossy(&request[..length])
                        .starts_with(&format!("GET {path} HTTP/1.1"))
                );
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    content.len()
                )
                .unwrap();
                stream.write_all(&content).unwrap();
            }
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let yaml = format!(
            "id: preview\nguid: {guid}\nname: {{en: Preview}}\nversion: '0.1.0'\ndownload_url: {base}/plugin/manifest.yaml\n"
        );
        let mut plugin: Plugin = serde_saphyr::from_str(&yaml).unwrap();
        plugin.load_preview(&agent).unwrap();
        let preview = plugin.manifest.as_ref().unwrap();
        assert_eq!(preview.buttons.len(), 1);
        assert_eq!(preview.sticks.len(), 1);
        assert_eq!(preview.triggers.len(), 1);
        assert_eq!(preview.themes.len(), 1);
        let logo = plugin.logo.as_ref().unwrap();
        assert_eq!((logo.width, logo.height), (2, 1));
        assert_eq!(logo.rgba[3], 128);
        assert!(logo.rgba[0] >= 238);
        // 预览数据不参与 YAML 字段解析或序列化。
        let roundtrip: Plugin =
            serde_saphyr::from_str(&serde_saphyr::to_string(&plugin).unwrap()).unwrap();
        assert!(roundtrip.manifest.is_none());
        assert!(roundtrip.logo.is_none());
        for _ in 0..invalid_paths.len() + 2 {
            let mut plugin: Plugin = serde_saphyr::from_str(&yaml).unwrap();
            assert!(plugin.load_preview(&agent).is_err());
            assert!(plugin.manifest.is_some());
            assert!(plugin.logo.is_none());
        }
        let mut without_logo: Plugin = serde_saphyr::from_str(&yaml).unwrap();
        without_logo.load_preview(&agent).unwrap();
        assert!(without_logo.manifest.is_some());
        assert!(without_logo.logo.is_none());
        let mut mismatched: Plugin = serde_saphyr::from_str(&yaml).unwrap();
        assert!(mismatched.load_preview(&agent).is_err());
        assert!(mismatched.manifest.is_none());
        assert!(
            !super::super::REFERENCES
                .read()
                .unwrap()
                .iter()
                .any(|key| key.plugin == guid)
        );
        server.join().unwrap();
    }

    #[test]
    fn manifest_files_download_on_any_server_and_reject_paths_before_writing() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let manifest = "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nversion: '0.1.0'\nfiles: [main.lua, 'images/图标.png']\n";
        let prefixes = [
            "/plain/plugin",
            "/gitlab/repo/-/raw/feature/foo/plugin",
            "/gitea/repo/raw/branch/feature/foo/plugin",
        ];
        let invalid_paths = [
            "../outside.lua",
            "/outside.lua",
            "C:/outside.lua",
            "folder/../../outside.lua",
            "folder/.. /outside.lua",
            "https://server/file",
            "folder\\outside.lua",
        ];
        let mut responses = Vec::new();
        for prefix in prefixes {
            responses.push((
                format!("{prefix}/manifest.yaml"),
                manifest.as_bytes().to_vec(),
            ));
            responses.push((format!("{prefix}/main.lua"), b"return {}".to_vec()));
            responses.push((
                format!("{prefix}/images/%E5%9B%BE%E6%A0%87.png"),
                vec![137, 80, 78, 71, 0, 255],
            ));
        }
        for path in invalid_paths {
            let mut invalid: super::super::Manifest = serde_saphyr::from_str(manifest).unwrap();
            invalid.files = vec!["main.lua".into(), path.into()];
            responses.push((
                "/invalid/manifest.yaml".into(),
                serde_saphyr::to_string(&invalid).unwrap().into_bytes(),
            ));
        }
        responses.push((
            "/mismatch/manifest.yaml".into(),
            manifest.replace("0.1.0", "0.2.0").into_bytes(),
        ));
        let server = std::thread::spawn(move || {
            for (path, content) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = [0; 4096];
                let length = stream.read(&mut request).unwrap();
                assert!(
                    String::from_utf8_lossy(&request[..length])
                        .starts_with(&format!("GET {path} HTTP/1.1"))
                );
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    content.len()
                )
                .unwrap();
                stream.write_all(&content).unwrap();
            }
        });
        let root = std::env::temp_dir().join(format!(
            "padnorm-download-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut plugin = Plugin {
            id: "../untrusted-id".into(),
            guid: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
            name: padnorm_plugin_api::LocalizedText([("en".into(), "示例".into())].into()),
            version: "0.1.0".into(),
            author: String::new(),
            description: Default::default(),
            default_language: None,
            download_url: String::new(),
            manifest: None,
            #[cfg(windows)]
            logo: None,
            preview_error: None,
        };
        for (index, prefix) in prefixes.iter().enumerate() {
            plugin.download_url = format!("{base}{prefix}/manifest.yaml");
            let directory = root.join(index.to_string());
            download(&plugin, &directory).unwrap();
            assert_eq!(fs::read(directory.join("main.lua")).unwrap(), b"return {}");
            assert_eq!(
                fs::read(directory.join("images/图标.png")).unwrap(),
                [137, 80, 78, 71, 0, 255]
            );
            assert_eq!(
                fs::read_to_string(directory.join("manifest.yaml")).unwrap(),
                manifest
            );
        }
        for _ in invalid_paths {
            plugin.download_url = format!("{base}/invalid/manifest.yaml");
            assert!(download(&plugin, &root.join("invalid")).is_err());
            assert!(!root.join("invalid").exists());
        }
        plugin.download_url = format!("{base}/mismatch/manifest.yaml");
        assert!(download(&plugin, &root.join("mismatch")).is_err());
        assert!(!root.join("mismatch").exists());
        assert!(!root.join("outside.lua").exists());
        server.join().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn third_party_sources_save_without_overwriting_other_settings() {
        let root = std::env::temp_dir().join(format!(
            "padnorm-repositories-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = root.join("settings.yaml");
        let mut settings = crate::settings::Settings::load_at(&path).unwrap();
        let mut sources = settings.repositories.clone();
        assert_eq!(sources.list().len(), 1);
        assert!(sources.list()[0].is_official());
        assert!(sources.remove(OFFICIAL_URL).is_err());
        assert!(sources.set_enabled(OFFICIAL_URL, false).is_err());
        assert!(
            sources
                .add("https://github.com/ICEcrysta1/padnorm_plugins.git")
                .is_err()
        );
        sources
            .add(" https://github.com/Example/Plugins.git/ ")
            .unwrap();
        sources
            .add("https://mirror.example/online_repo.yaml")
            .unwrap();
        assert!(sources.add("https://github.com/example/plugins").is_err());
        assert!(sources.add("file:///local.yaml").is_err());
        sources
            .set_enabled("https://github.com/example/plugins", false)
            .unwrap();
        settings.debug = true;
        crate::settings::Settings::update_at(&path, |current| {
            current.debug = true;
            Ok(())
        })
        .unwrap();
        crate::settings::Settings::save_preferences_at(
            &path,
            &sources,
            settings.language,
            None,
            settings.restore_mapping,
            &Default::default(),
        )
        .unwrap();
        let saved = crate::settings::Settings::load_at(&path).unwrap();
        assert!(saved.debug);
        assert_eq!(saved.devices, settings.devices);
        assert_eq!(saved.repositories, sources);
        assert!(!saved.repositories.list()[1].enabled);
        assert_eq!(
            saved.repositories.list()[1].url,
            "https://raw.githubusercontent.com/example/plugins/HEAD/online_repo.yaml"
        );
        crate::settings::Settings::save_window_at(&path, saved.window).unwrap();
        assert_eq!(
            crate::settings::Settings::load_at(&path)
                .unwrap()
                .repositories,
            sources
        );
        sources
            .remove("https://mirror.example/online_repo.yaml")
            .unwrap();
        assert_eq!(sources.list().len(), 2);
        std::fs::write(&path, "debug: [").unwrap();
        let repaired = crate::settings::Settings::save_preferences_at(
            &path,
            &sources,
            settings.language,
            None,
            settings.restore_mapping,
            &Default::default(),
        )
        .unwrap();
        assert_eq!(repaired.repositories, sources);
        assert!(repaired.debug);
        assert_eq!(
            crate::settings::Settings::parse(&std::fs::read_to_string(&path).unwrap()).unwrap(),
            repaired
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn yaml_indexes_keep_metadata_and_reject_invalid_declarations_and_http_errors() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/online_repo.yaml", listener.local_addr().unwrap());
        let yaml = "- id: example\n  guid: 019B6BAE-8FC4-49C9-AEF2-2E392D022E7E\n  name: {en: 示例}\n  version: '0.1.0'\n  author: 作者\n  description: {en: 简介}\n  download_url: https://example.com/manifest.yaml\n";
        let responses = [
            (200, yaml.to_owned()),
            (
                200,
                yaml.replace(
                    "  name: {en: 示例}",
                    "  default_language: fr\n  name: {zh-hans: 示例, en: Example, fr: Exemple}",
                )
                .replace(
                    "  description: {en: 简介}",
                    "  description: {fr: Description par défaut}",
                ),
            ),
            (200, format!("{yaml}  default_language: fr\n")),
            (200, format!("{yaml}{yaml}")),
            (
                200,
                yaml.replace("019B6BAE-8FC4-49C9-AEF2-2E392D022E7E", "bad-guid"),
            ),
            (503, "Unavailable".to_owned()),
        ];
        let server = std::thread::spawn(move || {
            for (status, content) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = [0; 4096];
                assert!(stream.read(&mut request).unwrap() > 0);
                write!(stream, "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{content}", content.len()).unwrap();
            }
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let plugins = fetch(&agent, &url).unwrap();
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].guid, "019b6bae-8fc4-49c9-aef2-2e392d022e7e");
        assert_eq!(plugins[0].author, "作者");
        assert_eq!(plugins[0].description.get("en", "en"), "简介");
        let localized = fetch(&agent, &url).unwrap();
        assert_eq!(localized[0].default_language.as_deref(), Some("fr"));
        assert_eq!(localized[0].name.get("de", "fr"), "Exemple");
        assert_eq!(
            localized[0].description.get("de", "fr"),
            "Description par défaut"
        );
        assert!(fetch(&agent, &url).is_err());
        assert!(
            fetch(&agent, &url)
                .unwrap_err()
                .to_string()
                .contains("GUID 重复")
        );
        assert!(
            fetch(&agent, &url)
                .unwrap_err()
                .to_string()
                .contains("GUID 格式无效")
        );
        assert!(fetch(&agent, &url).unwrap_err().to_string().contains("503"));
        server.join().unwrap();
    }
}
