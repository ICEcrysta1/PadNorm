#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use padnorm_plugin_api::ConfigControl;

use super::*;
use crate::ui::display::plugin_name;

fn apply_pending_icons(page: &mut Page) {
    let registry = page.registry.clone();
    let icons = LocalIcons::load(&registry, &page.icon_cache);
    drop(page.update(
        Message::LocalIcons(registry, Ok(Box::new(icons))),
        &mut false,
    ));
}

#[test]
fn registry_refresh_discards_drafts_when_configuration_baseline_changes() {
    let root = std::env::temp_dir().join(format!("padnorm-plugin-drafts-{}", std::process::id()));
    let directory = root.join("online/example");
    std::fs::create_dir_all(&directory).unwrap();
    let manifest = "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nconfig_file: config.yaml\nlogo: icon.png\n";
    let original = "fields: [{id: strength, name: {en: 强度}, type: slider, min: 0, max: 100, step: 1, value: 5}]\n";
    std::fs::write(directory.join("manifest.yaml"), manifest).unwrap();
    std::fs::write(directory.join("config.yaml"), original).unwrap();
    let logo = directory.join("icon.png");
    resvg::tiny_skia::Pixmap::new(2, 1)
        .unwrap()
        .save_png(&logo)
        .unwrap();
    let (commands, _receiver) = mpsc::channel();
    let mut page = Page::new(commands, Wake::new().unwrap(), Output::new(|_| {}));
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    apply_pending_icons(&mut page);
    let first_logo = page.logos[&directory].id();
    drop(page.set_registry(Arc::new((*page.registry).clone())));
    apply_pending_icons(&mut page);
    assert_eq!(page.logos[&directory].id(), first_logo);
    let previous_snapshot = page.registry.clone();
    let previous_icons = LocalIcons::load(&previous_snapshot, &page.icon_cache);
    resvg::tiny_skia::Pixmap::new(3, 1)
        .unwrap()
        .save_png(logo)
        .unwrap();
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    apply_pending_icons(&mut page);
    assert_ne!(page.logos[&directory].id(), first_logo);
    drop(page.update(
        Message::LocalIcons(previous_snapshot, Ok(Box::new(previous_icons))),
        &mut false,
    ));
    assert_ne!(page.logos[&directory].id(), first_logo);
    assert_eq!(
        page.installed("019b6bae-8fc4-49c9-aef2-2e392d022e7e")
            .map(|entry| &entry.directory),
        Some(&directory)
    );
    assert_eq!(
        plugin_name(
            &page.registry.entries()[0],
            padnorm_message::Language::ZhHans
        ),
        "示例"
    );
    let edit = || {
        Message::Configure(
            directory.clone(),
            0,
            ConfigControl::Slider {
                min: 0.0,
                max: 100.0,
                step: 1.0,
                value: 40.0,
                unit: String::new(),
                pair_with_next: false,
            },
        )
    };
    let _ = page.update(edit(), &mut false);
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert!(page.configurations.contains_key(&directory));

    // 展示版本变化不修改配置基线，未保存的编辑仍然有效。
    std::fs::write(
        directory.join("manifest.yaml"),
        format!("{manifest}version: '0.2.0'\n"),
    )
    .unwrap();
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert!(page.configurations.contains_key(&directory));

    // 更新改变当前值、范围、类型或新增字段时，不能用旧草稿覆盖新声明。
    for updated in [
            original.replace("value: 5", "value: 10"),
            original.replace("max: 100", "max: 10"),
            "fields: [{id: strength, name: {en: 强度}, type: toggle, value: true}]\n".into(),
            "fields: [{id: strength, name: {en: 强度}, type: slider, min: 0, max: 100, step: 1, value: 5}, {id: enabled, name: {en: 启用}, type: toggle, value: true}]\n".into(),
        ] {
            std::fs::write(directory.join("config.yaml"), original).unwrap();
            drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
            let _ = page.update(edit(), &mut false);
            std::fs::write(directory.join("config.yaml"), updated).unwrap();
            drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
            assert!(page.configurations.is_empty());
        }
    // 配置路径或目录中插件身份变化时，即使字段相同也不能沿用草稿。
    for updated in [
        manifest.replace("config.yaml", "options.yaml"),
        manifest.replace(
            "019b6bae-8fc4-49c9-aef2-2e392d022e7e",
            "00000000-0000-4000-8000-000000000001",
        ),
    ] {
        std::fs::write(directory.join("manifest.yaml"), manifest).unwrap();
        std::fs::write(directory.join("config.yaml"), original).unwrap();
        drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
        let _ = page.update(edit(), &mut false);
        std::fs::write(directory.join("options.yaml"), original).unwrap();
        std::fs::write(directory.join("manifest.yaml"), updated).unwrap();
        drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
        assert!(page.configurations.is_empty());
    }
    assert!(
        page.installed("019b6bae-8fc4-49c9-aef2-2e392d022e7e")
            .is_none()
    );
    assert_eq!(
        page.installed("00000000-0000-4000-8000-000000000001")
            .map(|entry| &entry.directory),
        Some(&directory)
    );
    std::fs::remove_file(directory.join("manifest.yaml")).unwrap();
    let missing = Registry::load(&root).unwrap();
    assert_eq!(
        plugin_name(&missing.entries()[0], padnorm_message::Language::ZhHans),
        "example"
    );
    // 同一 GUID 的失败目录可单独选中，仓库条目仍定位已注册声明。
    let broken = root.join("online/a");
    std::fs::create_dir(&broken).unwrap();
    std::fs::write(broken.join("manifest.yaml"), manifest).unwrap();
    std::fs::write(directory.join("manifest.yaml"), manifest).unwrap();
    page.selected = None;
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert_eq!(page.unlisted_online_entries(BTreeSet::new()).count(), 2);
    assert_eq!(page.selected.as_ref(), Some(&directory));
    let listed = BTreeSet::from([directory.as_path()]);
    assert!(page.unlisted_online_entries(listed).map(|item| &item.directory).eq([&broken]));
    drop(page.update(Message::Select(broken.clone()), &mut false));
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert_eq!(page.selected.as_ref(), Some(&broken));
    assert!(page.online_selected.is_none());
    let guid = "019b6bae-8fc4-49c9-aef2-2e392d022e7e";
    drop(page.update(Message::SelectOnline("repo".into(), guid.into()), &mut false));
    assert_eq!(page.selected.as_ref(), Some(&directory));
    // 两个目录声明都完整时，后一个目录因 GUID 冲突而拒绝注册。
    std::fs::write(broken.join("config.yaml"), original).unwrap();
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert_eq!(page.selected.as_ref(), Some(&broken));
    let listed = BTreeSet::from([broken.as_path()]);
    assert!(page.unlisted_online_entries(listed).any(|item| item.directory == directory && !item.is_registered()));
    std::fs::remove_dir_all(&directory).unwrap();
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert_eq!(page.selected.as_ref(), Some(&broken));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn installed_pngs_use_straight_rgba_and_warn_for_unreadable_images() {
    use iced_controls::render::image::Handle;
    use padnorm_core::plugins::DiagnosticLevel;

    let root = std::env::temp_dir().join(format!("padnorm-gui-png-{}", std::process::id()));
    let directory = root.join("offline/plugin");
    std::fs::create_dir_all(&directory).unwrap();
    let mut image = resvg::tiny_skia::Pixmap::new(80, 40).unwrap();
    image.fill(resvg::tiny_skia::Color::from_rgba8(240, 80, 20, 128));
    image.save_png(directory.join("button.png")).unwrap();
    std::fs::write(directory.join("broken.png"), "不是 PNG").unwrap();
    let manifest_path = directory.join("manifest.yaml");
    let manifest = "id: png\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: PNG测试}\nlogo: button.png\n";
    std::fs::write(&manifest_path, format!("{manifest}buttons:\n  - {{id: good, name: {{en: 图标按钮}}, icon: button.png}}\n  - {{id: bad, name: {{en: 坏图标}}, icon: broken.png}}\n  - {{id: absent, name: {{en: 缺失图标}}, icon: missing.png}}\n")).unwrap();

    let registry = Registry::load(&root).unwrap();
    assert!(registry.entries()[0].is_registered());
    assert!(registry.entries()[0].diagnostics.is_empty());
    let icons = LocalIcons::load(&registry, &IconCache::new());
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
        LocalIcons::load(&rejected, &icons.cache)
            .logos
            .contains_key(&directory)
    );

    std::fs::create_dir(root.join("offline/a-broken")).unwrap();
    std::fs::write(&manifest_path, manifest).unwrap();
    let mixed = Registry::load(&root).unwrap();
    assert!(!mixed.entries()[0].is_registered());
    assert!(mixed.entries()[1].is_registered());
    let logos = LocalIcons::load(&mixed, &icons.cache).logos;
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
        "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: Example}\nlogo: assets/icon.png\n",
    )
    .unwrap();
    resvg::tiny_skia::Pixmap::new(1, 1)
        .unwrap()
        .save_png(assets.join("icon.png"))
        .unwrap();
    let registry = Registry::load(&root).unwrap();
    let original = LocalIcons::load(&registry, &IconCache::new());
    assert!(original.logos.contains_key(&directory));

    std::fs::rename(&assets, &real).unwrap();
    test_support::create_directory_link(&real, &assets).unwrap();
    let changed = LocalIcons::load(&registry, &original.cache);
    assert!(changed.logos.is_empty());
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
