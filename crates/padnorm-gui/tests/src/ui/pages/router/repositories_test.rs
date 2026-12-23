use std::io;

use padnorm_core::plugins::repository::Index;

use super::*;

#[test]
fn refresh_results_for_removed_repositories_are_discarded() {
    let mut old = Sources::default();
    old.add("https://removed.example/online_repo.yaml").unwrap();
    let mut online = OnlineCatalog::new(old.clone(), Output::new(|_| {}));
    let current = Sources::default();
    drop(online.refresh());
    assert!(online.update_sources(&current));
    let catalog = |sources: &Sources, time| repository::Catalog {
        indexes: sources
            .list()
            .into_iter()
            .map(|source| Index {
                source,
                plugins: Vec::new(),
                fetched_at: Some(time),
                error: None,
            })
            .collect(),
    };
    let late = catalog(&old, 1);
    for index in late.indexes.iter().cloned() {
        assert!(online.apply(Update::Index(index)).is_none());
    }
    assert!(online.catalog.indexes.is_empty());
    let retry = online.complete(Ok(late));
    assert!(retry.units() > 0);
    assert!(online.catalog.indexes.is_empty());
    let latest = catalog(&current, 2);
    for index in latest.indexes.iter().cloned() {
        let source = index.source.url.clone();
        assert_eq!(online.apply(Update::Index(index)), Some(source));
    }
    assert_eq!(online.catalog.indexes[0].fetched_at, Some(2));
    assert_eq!(online.complete(Ok(latest)).units(), 0);
    assert!(!online.refresh.running());
    assert_eq!(online.catalog.indexes.len(), 1);
    assert!(online.catalog.indexes[0].source.is_official());
    assert_eq!(online.catalog.indexes[0].fetched_at, Some(2));
}

#[test]
fn online_preview_loads_only_the_verified_manifest_logo_and_requested_readme() {
    use std::io::Read;
    use std::io::Write;
    use std::sync::Mutex;
    use std::time::Duration;

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let guid = "75aceb2e-0a46-45f6-8746-9ce73550e27f";
    let index = format!(
        "- id: preview\n  guid: {guid}\n  name: {{en: Preview}}\n  version: '0.1.0'\n  readme: {{en: 'docs/README en.md', zh-hans: README_zh-hans.md}}\n  download_url: {base}/plugin/manifest.yaml\n"
    );
    let manifest = format!(
        "id: preview\nguid: {guid}\nname: {{en: Preview}}\nversion: '0.1.0'\nfiles: [main.lua, native.dll, config.yaml, 'images/图标.png']\nconfig_file: config.yaml\nlogo: images/图标.png\nbuttons: [{{id: action, name: {{en: Action}}}}]\nsticks: [{{id: stick, name: {{en: Stick}}}}]\ntriggers: [{{id: trigger, name: {{en: Trigger}}}}]\nthemes: [{{id: theme, name: {{en: Theme}}}}]\n"
    );
    let mut image = resvg::tiny_skia::Pixmap::new(2, 1).unwrap();
    image.fill(resvg::tiny_skia::Color::from_rgba8(240, 100, 10, 128));
    let png = image.encode_png().unwrap();
    let invalid_images = [
        b"return {}".to_vec(),
        resvg::tiny_skia::Pixmap::new(4097, 1)
            .unwrap()
            .encode_png()
            .unwrap(),
        resvg::tiny_skia::Pixmap::new(1, 4097)
            .unwrap()
            .encode_png()
            .unwrap(),
    ];
    let invalid_paths = [
        "../outside.png",
        "https://other.example/icon.png",
        "main.lua",
    ];
    let mut responses = Vec::new();
    let mut preview = |manifest: String, png: Option<Vec<u8>>| {
        responses.push(("/online_repo.yaml", index.as_bytes().to_vec()));
        responses.push(("/plugin/manifest.yaml", manifest.into_bytes()));
        if let Some(png) = png {
            responses.push(("/plugin/images/%E5%9B%BE%E6%A0%87.png", png));
        }
    };
    preview(manifest.clone(), Some(png.clone()));
    for path in invalid_paths {
        preview(
            manifest.replace("logo: images/图标.png", &format!("logo: {path}")),
            None,
        );
    }
    for image in &invalid_images {
        preview(manifest.clone(), Some(image.clone()));
    }
    preview(manifest.replace("logo: images/图标.png\n", ""), None);
    preview(
        manifest.replace("version: '0.1.0'", "version: '0.2.0'"),
        None,
    );
    responses.insert(3, ("/plugin/docs/README%20en.md", b"# Preview".to_vec()));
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
    let source = repository::Source {
        url: format!("{base}/online_repo.yaml"),
        enabled: true,
    };
    let refresh = || {
        let mut catalog = repository::Catalog::default();
        let logo = Mutex::new(None);
        catalog.refresh(
            std::slice::from_ref(&source),
            |_| {},
            |fetch_logo, _, plugin| {
                let mut fetched = None;
                let decoded = load_online_logo(plugin, || {
                    let bytes = fetch_logo()?;
                    fetched = bytes.clone();
                    Ok(bytes)
                });
                *logo.lock().unwrap() = Some((decoded, fetched));
            },
            &Output::new(|_| {}),
        );
        (catalog, logo.into_inner().unwrap())
    };
    let (catalog, logo) = refresh();
    let plugin = &catalog.indexes[0].plugins[0];
    let preview = plugin.manifest().unwrap();
    let release = plugin.release();
    let path = plugin.listing().readme.get("fr", "en");
    assert!(release.fetch_readme("../outside.md").is_err());
    assert_eq!(release.fetch_readme(path).unwrap(), "# Preview");
    assert_eq!(preview.buttons.len(), 1);
    assert_eq!(preview.sticks.len(), 1);
    assert_eq!(preview.triggers.len(), 1);
    assert_eq!(preview.themes.len(), 1);
    let (logo, fetched) = logo.unwrap();
    assert_eq!(fetched, Some(png));
    let logo = logo.unwrap().unwrap();
    let iced_controls::render::image::Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = &logo
    else {
        panic!("在线图标必须传递已解码的 RGBA");
    };
    assert_eq!((*width, *height), (2, 1));
    assert_eq!(pixels[3], 128);
    assert!(pixels[0] >= 238);
    let roundtrip: repository::Listing =
        serde_saphyr::from_str(&serde_saphyr::to_string(plugin.listing()).unwrap()).unwrap();
    assert_eq!(&roundtrip, plugin.listing());
    assert!(repository::Plugin::from(roundtrip).manifest().is_none());

    let release = plugin.release().clone();
    let mut sources = Sources::default();
    sources.add(&source.url).unwrap();
    let mut online = OnlineCatalog::new(sources, Output::new(|_| {}));
    online.catalog = catalog;
    drop(online.refresh());
    let mut outdated = release.clone();
    outdated.version = "0.0.1".into();
    online.apply_logo(&source.url, outdated, logo.clone());
    let mut unrelated = release.clone();
    unrelated.id = "Preview".into();
    online.apply_logo(&source.url, unrelated, logo.clone());
    online.apply_logo("https://other.example", release.clone(), logo.clone());
    assert!(online.logos.is_empty());
    online.apply_logo(&source.url, release.clone(), logo.clone());
    assert!(online.logos.contains_key(&release));
    assert!(online.update_sources(&Sources::default()));
    assert!(online.logos.is_empty());
    online.apply_logo(&source.url, release, logo);
    assert!(online.logos.is_empty());

    let check_invalid_logo = |expected_bytes| {
        let (catalog, logo) = refresh();
        assert!(catalog.indexes[0].plugins[0].manifest().is_some());
        let (decoded, fetched) = logo.unwrap();
        assert_eq!(fetched.as_deref(), expected_bytes);
        assert_eq!(decoded.unwrap_err().kind(), io::ErrorKind::InvalidData);
    };
    for _ in invalid_paths {
        check_invalid_logo(None);
    }
    for image in &invalid_images {
        check_invalid_logo(Some(image.as_slice()));
    }
    let (catalog, logo) = refresh();
    assert!(catalog.indexes[0].plugins[0].manifest().is_some());
    let (decoded, fetched) = logo.unwrap();
    assert!(decoded.unwrap().is_none());
    assert!(fetched.is_none());
    let (catalog, logo) = refresh();
    assert!(catalog.indexes[0].plugins[0].manifest().is_none());
    assert!(logo.is_none());
    server.join().unwrap();
}
