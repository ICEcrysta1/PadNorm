#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::fs;

use padnorm_i18n::render_in;
use padnorm_message::Language;

use super::*;

fn error_text(error: io::Error) -> String {
    render_in(Language::ZhHans, &Text::from(error)).into_owned()
}

impl Plugin {
    fn load_preview(&mut self, agent: &ureq::Agent) -> io::Result<()> {
        self.load_manifest(agent)?;
        self.load_logo(agent)?;
        Ok(())
    }
}

#[test]
fn refresh_publishes_list_then_prioritizes_capabilities_and_reuses_previews() {
    use std::io::Read;
    use std::io::Write;
    use std::sync::mpsc;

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
        if name == "fast" {
            yaml.push_str("  updated_at: 1795996800\n");
        }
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
        catalog.refresh(
            &sources,
            |update| published.send(update).unwrap(),
            &Output::discard(),
        );
        catalog
    });
    let Update::Index(index) = updates.recv_timeout(Duration::from_secs(3)).unwrap() else {
        panic!("必须先显示列表");
    };
    assert_eq!(index.plugins.len(), 2);
    assert_eq!(index.plugins[0].listing.updated_at, None);
    assert_eq!(index.plugins[1].listing.updated_at, Some(1_795_996_800));
    assert!(
        index
            .plugins
            .iter()
            .all(|plugin| plugin.manifest().is_none() && plugin.logo().is_none())
    );
    let mut visible = Catalog::default();
    visible.update(Update::Index(index));
    let update = updates.recv_timeout(Duration::from_secs(3)).unwrap();
    let Update::Preview {
        source: preview_source,
        release: preview_release,
        preview: Preview::Ready { package, logo },
    } = &update
    else {
        panic!("列表后应逐项补齐能力");
    };
    assert_eq!(package.manifest.id, "fast");
    assert!(logo.is_none());
    let mut outdated = preview_release.clone();
    outdated.version = "0.0.1".into();
    visible.update(Update::Preview {
        source: preview_source.clone(),
        release: outdated,
        preview: Preview::Failed,
    });
    assert!(visible.indexes[0].plugins[1].is_preview_pending());
    visible.update(update);
    assert!(visible.indexes[0].plugins[1].manifest().is_some());
    assert!(visible.indexes[0].plugins[0].manifest().is_none());
    let update = updates.recv_timeout(Duration::from_secs(3)).unwrap();
    let Update::Preview {
        preview: Preview::Ready { package, logo },
        ..
    } = &update
    else {
        panic!("能力后应补齐图标");
    };
    assert_eq!(package.manifest.id, "fast");
    assert!(logo.is_some());
    visible.update(update);
    release.send(()).unwrap();
    let mut capabilities = BTreeSet::from(["fast".to_owned()]);
    let mut icons = 1;
    for update in updates {
        let Update::Preview {
            preview: Preview::Ready { package, logo },
            ..
        } = &update
        else {
            panic!("清单只发布一次");
        };
        if logo.is_some() {
            assert!(capabilities.contains(&package.manifest.id));
            icons += 1;
        } else {
            capabilities.insert(package.manifest.id.clone());
        }
        visible.update(update);
    }
    assert_eq!(icons, 2);
    let mut catalog = work.join().unwrap();
    assert_eq!(visible.indexes[0].plugins, catalog.indexes[0].plugins);
    let cached = catalog.indexes[0].plugins.clone();
    let events = Mutex::new(Vec::new());
    catalog.refresh(
        &[source],
        |update| events.lock().unwrap().push(update),
        &Output::discard(),
    );
    assert_eq!(events.lock().unwrap().len(), 1);
    for (before, after) in cached.iter().zip(&catalog.indexes[0].plugins) {
        let (
            Preview::Ready {
                package: before,
                logo: before_logo,
            },
            Preview::Ready {
                package: after,
                logo: after_logo,
            },
        ) = (&before.preview, &after.preview)
        else {
            panic!("已校验预览必须复用")
        };
        assert!(Arc::ptr_eq(before, after));
        assert!(Arc::ptr_eq(
            before_logo.as_ref().unwrap(),
            after_logo.as_ref().unwrap()
        ));
    }
    server.join().unwrap();
    assert_eq!(requests.lock().unwrap().len(), 6);
}

#[test]
fn preview_only_reads_manifest_and_png_without_registering_or_loading_logic() {
    use std::io::Read;
    use std::io::Write;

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
    let mut plugin = Plugin::from(serde_saphyr::from_str::<Listing>(&yaml).unwrap());
    plugin.load_preview(&agent).unwrap();
    let preview = plugin.manifest().unwrap();
    assert_eq!(preview.buttons.len(), 1);
    assert_eq!(preview.sticks.len(), 1);
    assert_eq!(preview.triggers.len(), 1);
    assert_eq!(preview.themes.len(), 1);
    let logo = plugin.logo().unwrap();
    assert_eq!((logo.width, logo.height), (2, 1));
    assert_eq!(logo.rgba[3], 128);
    assert!(logo.rgba[0] >= 238);
    // 预览数据不参与 YAML 字段解析或序列化。
    let roundtrip: Listing =
        serde_saphyr::from_str(&serde_saphyr::to_string(&plugin.listing).unwrap()).unwrap();
    assert_eq!(roundtrip, plugin.listing);
    assert!(Plugin::from(roundtrip).is_preview_pending());
    for _ in 0..invalid_paths.len() + 2 {
        let mut plugin = Plugin::from(serde_saphyr::from_str::<Listing>(&yaml).unwrap());
        assert!(plugin.load_preview(&agent).is_err());
        assert!(plugin.manifest().is_some());
        assert!(plugin.logo().is_none());
    }
    let mut without_logo = Plugin::from(serde_saphyr::from_str::<Listing>(&yaml).unwrap());
    without_logo.load_preview(&agent).unwrap();
    assert!(without_logo.manifest().is_some());
    assert!(without_logo.logo().is_none());
    let mut mismatched = Plugin::from(serde_saphyr::from_str::<Listing>(&yaml).unwrap());
    assert!(mismatched.load_preview(&agent).is_err());
    assert!(mismatched.manifest().is_none());
    server.join().unwrap();
}

#[test]
fn manifest_files_download_on_any_server_and_reject_paths_before_writing() {
    use std::io::Read;
    use std::io::Write;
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
        let mut invalid: Manifest = serde_saphyr::from_str(manifest).unwrap();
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
    let mut plugin = Plugin::from(Listing {
        id: "../untrusted-id".into(),
        name: padnorm_plugin_api::LocalizedText([("en".into(), "示例".into())].into()),
        author: String::new(),
        license: String::new(),
        description: Default::default(),
        default_language: None,
        updated_at: None,
        release: Release {
            guid: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
            version: "0.1.0".into(),
            download_url: String::new(),
        },
    });
    for (index, prefix) in prefixes.iter().enumerate() {
        plugin.listing.release.download_url = format!("{base}{prefix}/manifest.yaml");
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
        plugin.listing.release.download_url = format!("{base}/invalid/manifest.yaml");
        assert!(download(&plugin, &root.join("invalid")).is_err());
        assert!(!root.join("invalid").exists());
    }
    plugin.listing.release.download_url = format!("{base}/mismatch/manifest.yaml");
    assert!(download(&plugin, &root.join("mismatch")).is_err());
    assert!(!root.join("mismatch").exists());
    assert!(!root.join("outside.lua").exists());
    server.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn download_reuses_the_previewed_manifest_without_refetching() {
    use std::io::Read;
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let manifest = "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nversion: '0.1.0'\nfiles: [main.lua]\n";
    let responses = [
        ("/plugin/manifest.yaml", manifest.as_bytes().to_vec()),
        ("/plugin/main.lua", b"return {}".to_vec()),
    ];
    let server = std::thread::spawn(move || {
        // 预览取一次清单；安装只补脚本，不得重拉清单。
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
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(2)))
        .build()
        .into();
    let yaml = format!(
        "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {{en: 示例}}\nversion: '0.1.0'\ndownload_url: {base}/plugin/manifest.yaml\n"
    );
    let mut plugin = Plugin::from(serde_saphyr::from_str::<Listing>(&yaml).unwrap());
    plugin.load_preview(&agent).unwrap();
    assert!(plugin.manifest().is_some());
    let root = std::env::temp_dir().join(format!("padnorm-warm-download-{}", std::process::id()));
    download(&plugin, &root).unwrap();
    // 落盘清单与预览原文逐字一致。
    assert_eq!(
        fs::read_to_string(root.join("manifest.yaml")).unwrap(),
        manifest
    );
    assert_eq!(fs::read(root.join("main.lua")).unwrap(), b"return {}");
    server.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn three_way_sources_preserve_external_order_and_draft_membership_changes() {
    let [
        removed_by_draft,
        removed_on_disk,
        edited_by_draft,
        added_on_disk,
        added_by_draft,
    ] = [
        "https://draft-removes.example/online_repo.yaml",
        "https://disk-removes.example/online_repo.yaml",
        "https://draft-edits.example/online_repo.yaml",
        "https://disk-adds.example/online_repo.yaml",
        "https://draft-adds.example/online_repo.yaml",
    ];
    let mut base = Sources::default();
    for url in [removed_by_draft, removed_on_disk, edited_by_draft] {
        base.add(url).unwrap();
    }
    let mut draft = base.clone();
    draft.remove(removed_by_draft).unwrap();
    draft.set_enabled(edited_by_draft, false).unwrap();
    draft.add(added_by_draft).unwrap();
    let mut disk = base.clone();
    disk.remove(removed_on_disk).unwrap();
    disk.remove(edited_by_draft).unwrap();
    disk.add(added_on_disk).unwrap();

    let sources = Sources::merge_three_way(&base, &draft, &disk).list();
    let actual: Vec<_> = sources
        .iter()
        .map(|source| (source.url.as_str(), source.enabled))
        .collect();
    assert_eq!(
        actual,
        [
            (OFFICIAL_URL, true),
            (added_on_disk, true),
            (edited_by_draft, false),
            (added_by_draft, true)
        ]
    );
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
    let external_language = if settings.language == crate::settings::Language::Ja {
        crate::settings::Language::En
    } else {
        crate::settings::Language::Ja
    };
    let external_restore_mapping = !settings.restore_mapping;
    settings.debug = true;
    crate::settings::Settings::update_at(&path, |current| {
        current.debug = true;
        current.language = external_language;
        current.restore_mapping = external_restore_mapping;
        Ok(())
    })
    .unwrap();
    let original = std::fs::read_to_string(&path).unwrap();
    assert!(
        crate::settings::Settings::save_preferences_at(
            &path,
            &settings.repositories,
            &sources,
            crate::settings::PreferenceChanges::default(),
            &Default::default(),
            |candidate| {
                assert_eq!(candidate.language, external_language);
                assert_eq!(candidate.restore_mapping, external_restore_mapping);
                Err(std::io::Error::other("配色校验失败"))
            },
        )
        .is_err()
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    crate::settings::Settings::save_preferences_at(
        &path,
        &settings.repositories,
        &sources,
        crate::settings::PreferenceChanges::default(),
        &Default::default(),
        |_| Ok(()),
    )
    .unwrap();
    let saved = crate::settings::Settings::load_at(&path).unwrap();
    assert!(saved.debug);
    assert_eq!(saved.language, external_language);
    assert_eq!(saved.restore_mapping, external_restore_mapping);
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
        &saved.repositories,
        &sources,
        crate::settings::PreferenceChanges::default(),
        &Default::default(),
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(repaired.repositories, sources);
    assert!(repaired.debug);
    assert_eq!(repaired.language, external_language);
    assert_eq!(repaired.restore_mapping, external_restore_mapping);
    assert_eq!(
        crate::settings::Settings::parse(&std::fs::read_to_string(&path).unwrap()).unwrap(),
        repaired
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn yaml_indexes_keep_metadata_and_reject_invalid_declarations_and_http_errors() {
    use std::io::Read;
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/online_repo.yaml", listener.local_addr().unwrap());
    let yaml = "- id: example\n  guid: 019B6BAE-8FC4-49C9-AEF2-2E392D022E7E\n  name: {en: 示例}\n  version: '0.1.0'\n  author: 作者\n  description: {en: 简介}\n  download_url: https://example.com/manifest.yaml\n";
    let responses = [
        (200, yaml.to_owned()),
        (
            200,
            yaml.replace(
                "  name: {en: 示例}",
                "  default_language: fr\n  license: MIT\n  name: {zh-hans: 示例, en: Example, fr: Exemple}",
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
    assert_eq!(
        plugins[0].release.guid,
        "019b6bae-8fc4-49c9-aef2-2e392d022e7e"
    );
    assert_eq!(plugins[0].author, "作者");
    assert!(plugins[0].license.is_empty());
    assert_eq!(plugins[0].description.get("en", "en"), "简介");
    let localized = fetch(&agent, &url).unwrap();
    assert_eq!(localized[0].license, "MIT");
    assert_eq!(localized[0].default_language.as_deref(), Some("fr"));
    assert_eq!(localized[0].name.get("de", "fr"), "Exemple");
    assert_eq!(
        localized[0].description.get("de", "fr"),
        "Description par défaut"
    );
    assert!(fetch(&agent, &url).is_err());
    assert!(error_text(fetch(&agent, &url).unwrap_err()).contains("GUID 重复"));
    assert!(error_text(fetch(&agent, &url).unwrap_err()).contains("GUID 格式无效"));
    assert!(error_text(fetch(&agent, &url).unwrap_err()).contains("503"));
    server.join().unwrap();
}
