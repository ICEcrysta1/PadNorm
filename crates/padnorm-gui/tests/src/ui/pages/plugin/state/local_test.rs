#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;

#[test]
fn installed_pngs_use_straight_rgba_and_warn_for_unreadable_images() {
    use iced_controls::render::image::Handle;

    let root = std::env::temp_dir().join(format!("padnorm-gui-png-{}", std::process::id()));
    let directory = root.join("offline/plugin");
    std::fs::create_dir_all(&directory).unwrap();
    let mut image = resvg::tiny_skia::Pixmap::new(80, 40).unwrap();
    image.fill(resvg::tiny_skia::Color::from_rgba8(240, 80, 20, 128));
    image.save_png(directory.join("button.png")).unwrap();
    std::fs::write(directory.join("broken.png"), "不是 PNG").unwrap();
    let manifest_path = directory.join("manifest.yaml");
    let manifest = "id: png\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: PNG测试}\nlogo: button.png\nfiles: [button.png, broken.png, manifest.yaml]\n";
    std::fs::write(&manifest_path, format!("{manifest}buttons:\n  - {{id: good, name: {{en: 图标按钮}}, icon: button.png}}\n  - {{id: bad, name: {{en: 坏图标}}, icon: broken.png}}\n  - {{id: absent, name: {{en: 缺失图标}}, icon: missing.png}}\n")).unwrap();

    let registry = Registry::load(&root).unwrap();
    assert!(registry.entries()[0].is_registered());
    assert!(registry.entries()[0].diagnostics.is_empty());
    let icons = LocalAssets::load(&registry, &IconCache::new());
    let total: u64 = ["manifest.yaml", "button.png", "broken.png"]
        .map(|file| std::fs::metadata(directory.join(file)).unwrap().len())
        .into_iter()
        .sum();
    assert_eq!(icons.sizes[&directory], total);
    let Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = &icons.logos[&directory]
    else {
        panic!("图标应交付直 RGBA 像素");
    };
    assert_eq!((*width, *height), (80, 40));
    assert_eq!(pixels[3], 128);
    assert!(pixels[0] >= 238);
    assert_eq!(icons.buttons.len(), 1);
    assert!(icons.buttons.contains_key(&registry.button_targets()[0]));
    let diagnostics = &icons.diagnostics[&directory];
    assert_eq!(diagnostics.len(), 2);
    assert!(diagnostics.iter().all(|diagnostic| {
        diagnostic.level == DiagnosticLevel::Warning
            && diagnostic.plugin.as_deref() == Some("019b6bae-8fc4-49c9-aef2-2e392d022e7e")
    }));

    // 有声明但注册被拒的插件仍按目录显示其 logo。
    std::fs::write(&manifest_path, format!("{manifest}buttons: [{{id: duplicate, name: {{en: A}}}}, {{id: duplicate, name: {{en: B}}}}]\n")).unwrap();
    let rejected = Registry::load(&root).unwrap();
    assert!(!rejected.entries()[0].is_registered());
    assert!(
        LocalAssets::load(&rejected, &icons.cache)
            .logos
            .contains_key(&directory)
    );

    std::fs::create_dir(root.join("offline/a-broken")).unwrap();
    std::fs::write(&manifest_path, manifest).unwrap();
    let mixed = Registry::load(&root).unwrap();
    assert!(!mixed.entries()[0].is_registered());
    assert!(mixed.entries()[1].is_registered());
    let logos = LocalAssets::load(&mixed, &icons.cache).logos;
    assert_eq!(logos.len(), 1);
    assert_eq!(logos[&directory].id(), icons.logos[&directory].id());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn installed_icon_cache_rejects_junctions_even_inside_plugin() {
    use padnorm_platform::filesystem::test_support;

    let root =
        std::env::temp_dir().join(format!("padnorm-gui-icon-junction-{}", std::process::id()));
    let directory = root.join("offline/plugin");
    let assets = directory.join("assets");
    let real = directory.join("real-assets");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(
        directory.join("manifest.yaml"),
        "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: Example}\nlogo: assets/icon.png\nfiles: [assets/icon.png]\n",
    )
    .unwrap();
    resvg::tiny_skia::Pixmap::new(1, 1)
        .unwrap()
        .save_png(assets.join("icon.png"))
        .unwrap();
    let registry = Registry::load(&root).unwrap();
    let original = LocalAssets::load(&registry, &IconCache::new());
    assert!(original.logos.contains_key(&directory));
    assert!(original.sizes.contains_key(&directory));

    std::fs::rename(&assets, &real).unwrap();
    test_support::create_directory_link(&real, &assets).unwrap();
    let changed = LocalAssets::load(&registry, &original.cache);
    assert!(changed.logos.is_empty());
    assert!(changed.sizes.is_empty());
    assert_eq!(changed.diagnostics[&directory].len(), 1);
    let warning = &changed.diagnostics[&directory][0].message;
    assert!(
        padnorm_i18n::render_in(padnorm_message::Language::ZhHans, warning).contains("重解析点")
    );
    assert!(
        padnorm_i18n::render_in(padnorm_message::Language::En, warning)
            .contains("links or reparse points")
    );
    test_support::remove_directory_link(&assets).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}
