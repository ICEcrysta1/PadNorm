#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use padnorm_plugin_api::ConfigControl;

use super::*;

#[test]
fn registry_refresh_discards_drafts_when_configuration_baseline_changes() {
    let root = std::env::temp_dir().join(format!("padnorm-plugin-drafts-{}", std::process::id()));
    let directory = root.join("online/example");
    std::fs::create_dir_all(&directory).unwrap();
    let manifest = "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nconfig: config.yaml\nlogo: icon.png\n";
    let original = "fields: [{id: strength, name: {en: 强度}, type: slider, min: 0, max: 100, step: 1, value: 5}]\n";
    std::fs::write(directory.join("manifest.yaml"), manifest).unwrap();
    std::fs::write(directory.join("config.yaml"), original).unwrap();
    let logo = directory.join("icon.png");
    resvg::tiny_skia::Pixmap::new(2, 1)
        .unwrap()
        .save_png(&logo)
        .unwrap();
    let (commands, _receiver) = mpsc::channel();
    let mut page = Page::new(commands, Wake::new().unwrap());
    page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
    let first_logo = page.logos[&directory].handle.id();
    page.refresh_registry(Arc::new((*page.registry).clone()));
    assert_eq!(page.logos[&directory].handle.id(), first_logo);
    resvg::tiny_skia::Pixmap::new(3, 1)
        .unwrap()
        .save_png(logo)
        .unwrap();
    page.refresh_registry(Arc::new(page.registry.reload(&root).unwrap()));
    assert_ne!(page.logos[&directory].handle.id(), first_logo);
    assert_eq!(
        page.installed("019b6bae-8fc4-49c9-aef2-2e392d022e7e")
            .map(|entry| &entry.directory),
        Some(&directory)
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
    page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
    assert!(page.configurations.contains_key(&directory));

    // 偏好和展示版本变化不修改配置基线，未保存的编辑仍然有效。
    std::fs::write(
        directory.join("manifest.yaml"),
        format!("{manifest}version: '0.2.0'\n"),
    )
    .unwrap();
    let mut registry = Registry::load(&root).unwrap();
    registry
        .preferences
        .entry("019b6bae-8fc4-49c9-aef2-2e392d022e7e".into())
        .or_default()
        .enabled = false;
    page.refresh_registry(Arc::new(registry));
    assert!(page.configurations.contains_key(&directory));

    // 更新改变当前值、范围、类型或新增字段时，不能用旧草稿覆盖新声明。
    for updated in [
            original.replace("value: 5", "value: 10"),
            original.replace("max: 100", "max: 10"),
            "fields: [{id: strength, name: {en: 强度}, type: toggle, value: true}]\n".into(),
            "fields: [{id: strength, name: {en: 强度}, type: slider, min: 0, max: 100, step: 1, value: 5}, {id: enabled, name: {en: 启用}, type: toggle, value: true}]\n".into(),
        ] {
            std::fs::write(directory.join("config.yaml"), original).unwrap();
            page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
            let _ = page.update(edit(), &mut false);
            std::fs::write(directory.join("config.yaml"), updated).unwrap();
            page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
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
        page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
        let _ = page.update(edit(), &mut false);
        std::fs::write(directory.join("options.yaml"), original).unwrap();
        std::fs::write(directory.join("manifest.yaml"), updated).unwrap();
        page.refresh_registry(Arc::new(Registry::load(&root).unwrap()));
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
    std::fs::remove_dir_all(root).unwrap();
}
