//! 在线仓库的来源配置、清单获取与插件目录下载；安装和更新由管理模块负责。

use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs, io,
    path::Path,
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

impl Catalog {
    /// 同步网络操作，应由后台任务调用；各源独立请求，失败不撤销其他源的结果。
    pub fn refresh(&mut self, sources: &Sources) {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        let mut previous = std::mem::take(&mut self.indexes);
        self.indexes = std::thread::scope(|scope| {
            let requests: Vec<_> = sources
                .list()
                .into_iter()
                .map(|source| {
                    let old = previous
                        .iter()
                        .position(|index| index.source.url == source.url)
                        .map(|position| previous.remove(position));
                    let agent = agent.clone();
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
                            Ok(plugins) => {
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
                        index
                    })
                })
                .collect();
            requests
                .into_iter()
                .map(|request| request.join().expect("仓库获取线程异常退出"))
                .collect()
        });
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

/// 按 manifest.yaml 中的相对文件列表下载，不依赖任何代码托管平台的 API。
pub(crate) fn download(plugin: &Plugin, destination: &Path) -> io::Result<()> {
    let uri = http_url(&plugin.download_url)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    let content = agent
        .get(&plugin.download_url)
        .header("User-Agent", "PadNorm")
        .call()
        .map_err(io::Error::other)?
        .body_mut()
        .read_to_string()
        .map_err(io::Error::other)?;
    let manifest: super::Manifest = serde_saphyr::from_str(&content).map_err(io::Error::other)?;
    let mut validation = super::Registry::default();
    validation.register(manifest.clone())?;
    if !manifest.guid.eq_ignore_ascii_case(&plugin.guid) || manifest.version != plugin.version {
        return Err(super::invalid(i18n!(err_repository_manifest_mismatch)));
    }
    if !manifest.files.iter().any(|file| file == "main.lua") {
        return Err(super::invalid(i18n!(err_repository_missing_main)));
    }
    let parent = uri.path().rsplit_once('/').map_or("", |(parent, _)| parent);
    let base = format!(
        "{}://{}{parent}",
        uri.scheme_str().expect("已验证 HTTP(S)"),
        uri.authority().expect("已验证服务器地址")
    );
    fs::create_dir_all(destination)?;
    fs::write(destination.join("manifest.yaml"), content)?;
    for file in &manifest.files {
        if file.eq_ignore_ascii_case("manifest.yaml") {
            continue;
        }
        // 文件名按 URL 路径编码，不能把 ?、#、% 或中文误当成链接语法。
        let mut encoded = String::new();
        for byte in file.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
                encoded.push(char::from(byte));
            } else {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        }
        let mut response = agent
            .get(&format!("{base}/{encoded}"))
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
