#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use padnorm_plugin_api::ConfigControl;

use super::*;
use crate::ui::workspace::plugin_name;

fn apply_pending_assets(page: &mut Page) {
    let registry = page.registry.clone();
    let assets = LocalAssets::load(&registry, &page.local.cache);
    drop(page.update(Message::LocalAssets(registry, Ok(Arc::new(assets)))));
}

#[test]
fn online_install_without_source_cannot_be_claimed_by_a_repository() {
    use padnorm_core::plugins::repository::Index;
    use padnorm_core::plugins::repository::Listing;

    let guid = "019b6bae-8fc4-49c9-aef2-2e392d022e7e";
    let index = |source: &str, id: &str| {
        let listing: Listing = serde_saphyr::from_str(&format!(
            "id: {id}\nguid: {guid}\nname: {{en: {id}}}\nversion: '2.0.0'\ndownload_url: https://{source}/manifest.yaml\n"
        ))
        .unwrap();
        Index {
            source: Source {
                url: source.into(),
                enabled: true,
            },
            plugins: vec![listing.into()],
            fetched_at: None,
            error: None,
        }
    };
    let catalog = Catalog {
        indexes: vec![
            index("other", "Example"),
            index("first", "example"),
            index("second", "example"),
        ],
    };
    let (commands, _) = mpsc::channel();
    let mut page = Page::new(commands, Wake::new().unwrap(), Output::new(|_| {}));
    assert_eq!(page.online_plugins(&catalog).count(), 3);
    let root = std::env::temp_dir().join(format!("padnorm-gui-identity-{}", std::process::id()));
    let offline = root.join("offline/example");
    std::fs::create_dir_all(&offline).unwrap();
    std::fs::write(
        offline.join("manifest.yaml"),
        format!("id: example\nguid: {guid}\nname: {{en: Local}}\nreadme: {{en: README.md}}\n"),
    )
    .unwrap();
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert_eq!(page.online_plugins(&catalog).count(), 3);
    assert!(
        page.online_plugins(&catalog)
            .all(|(_, _, entry)| entry.is_none())
    );

    let online = root.join("online/example");
    std::fs::create_dir_all(root.join("online")).unwrap();
    std::fs::rename(offline, &online).unwrap();
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert_eq!(page.online_plugins(&catalog).count(), 0);
    assert_eq!(page.selected_entry().unwrap().directory, online);
    assert_eq!(page.readme_subscription(&catalog).units(), 1);
    for (source, id) in [("other", "Example"), ("first", "example")] {
        drop(page.update(Message::Select(Selection::Online {
            source: source.into(),
            guid: guid.into(),
            id: id.into(),
        })));
        assert!(page.selected_entry().is_none());
        assert_eq!(page.readme_subscription(&catalog).units(), 0);
    }
    std::fs::remove_dir_all(root).unwrap();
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
    apply_pending_assets(&mut page);
    let first_logo = page.local.logos[&directory].id();
    drop(page.set_registry(Arc::new((*page.registry).clone())));
    apply_pending_assets(&mut page);
    assert_eq!(page.local.logos[&directory].id(), first_logo);
    let previous_snapshot = page.registry.clone();
    let previous_assets = LocalAssets::load(&previous_snapshot, &page.local.cache);
    resvg::tiny_skia::Pixmap::new(3, 1)
        .unwrap()
        .save_png(logo)
        .unwrap();
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    apply_pending_assets(&mut page);
    assert_ne!(page.local.logos[&directory].id(), first_logo);
    drop(page.update(Message::LocalAssets(
        previous_snapshot,
        Ok(Arc::new(previous_assets)),
    )));
    assert_ne!(page.local.logos[&directory].id(), first_logo);
    assert_eq!(
        page.registry
            .installed(PluginSource::Online, "019b6bae-8fc4-49c9-aef2-2e392d022e7e")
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
    let edit = |page: &Page, value| {
        Message::Configure(
            page.registry.clone(),
            directory.clone(),
            0,
            ConfigControl::Slider {
                min: 0.0,
                max: 100.0,
                step: 1.0,
                value,
                unit: String::new(),
                pair_with_next: false,
            },
        )
    };
    // 同一拖动合成一次编辑。搜索、筛选和分组折叠均不参与配置历史。
    drop(page.update(edit(&page, 20.0)));
    drop(page.update(edit(&page, 40.0)));
    page.end_edit();
    let edited = page.configurations.clone();
    drop(page.update(Message::Search("example".into())));
    drop(page.update(Message::Filter(Filter::Disabled)));
    drop(page.update(Message::ToggleGroup(PluginSource::Online)));
    drop(page.update(Message::Undo));
    assert!(page.configurations.is_empty());
    assert!(!page.history.can_undo());
    assert_eq!(page.search, "example");
    assert_eq!(page.filter, Filter::Disabled);
    assert!(!page.sections[&PluginSource::Online].is_expanded());
    drop(page.update(Message::Redo));
    assert_eq!(page.configurations, edited);
    drop(page.update(edit(&page, 5.0)));
    assert!(page.configurations.is_empty());
    drop(page.update(Message::Undo));
    assert_eq!(page.configurations, edited);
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
            let _ = page.update(edit(&page, 40.0));
            std::fs::write(directory.join("config.yaml"), updated).unwrap();
            drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
            assert!(page.configurations.is_empty());
        }
    // 配置路径或目录中插件身份变化时，即使字段相同也不能沿用草稿。
    for updated in [
        manifest.replace("config.yaml", "options.yaml"),
        manifest.replace("id: example", "id: Example"),
        manifest.replace(
            "019b6bae-8fc4-49c9-aef2-2e392d022e7e",
            "00000000-0000-4000-8000-000000000001",
        ),
    ] {
        std::fs::write(directory.join("manifest.yaml"), manifest).unwrap();
        std::fs::write(directory.join("config.yaml"), original).unwrap();
        drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
        apply_pending_assets(&mut page);
        let stale = edit(&page, 60.0);
        drop(page.update(edit(&page, 40.0)));
        drop(page.update(Message::Undo));
        assert!(page.history.can_redo());
        std::fs::write(directory.join("options.yaml"), original).unwrap();
        std::fs::write(directory.join("manifest.yaml"), updated).unwrap();
        drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
        drop(page.update(stale));
        assert!(page.configurations.is_empty());
        assert!(!page.history.can_redo());
        if page.registry.entries()[0].manifest.as_ref().unwrap().id != "example" {
            assert!(!page.local.logos.contains_key(&directory));
        }
    }
    assert!(
        page.registry
            .installed(PluginSource::Online, "019b6bae-8fc4-49c9-aef2-2e392d022e7e")
            .is_none()
    );
    assert_eq!(
        page.registry
            .installed(PluginSource::Online, "00000000-0000-4000-8000-000000000001")
            .map(|entry| &entry.directory),
        Some(&directory)
    );
    std::fs::remove_file(directory.join("manifest.yaml")).unwrap();
    let missing = Registry::load(&root).unwrap();
    assert_eq!(
        plugin_name(&missing.entries()[0], padnorm_message::Language::ZhHans),
        "example"
    );
    // 同一 GUID 的失败目录可单独选中，安装索引仍定位已注册声明。
    let broken = root.join("online/a");
    std::fs::create_dir(&broken).unwrap();
    std::fs::write(broken.join("manifest.yaml"), manifest).unwrap();
    std::fs::write(directory.join("manifest.yaml"), manifest).unwrap();
    page.selected = None;
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert_eq!(page.registry.entries().len(), 2);
    assert_eq!(
        page.selected_entry().map(|entry| &entry.directory),
        Some(&directory)
    );
    drop(page.update(Message::Select(Selection::Directory(broken.clone()))));
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert!(!page.selected_entry().unwrap().is_registered());
    assert_eq!(
        page.selected_entry().map(|entry| &entry.directory),
        Some(&broken)
    );
    let guid = "019b6bae-8fc4-49c9-aef2-2e392d022e7e";
    assert_eq!(
        page.registry
            .installed(PluginSource::Online, guid)
            .map(|entry| &entry.directory),
        Some(&directory)
    );
    // 两个目录声明都完整时，后一个目录因 GUID 冲突而拒绝注册。
    std::fs::write(broken.join("config.yaml"), original).unwrap();
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert_eq!(
        page.registry
            .installed(PluginSource::Online, guid)
            .map(|entry| &entry.directory),
        Some(&broken)
    );
    assert!(
        page.registry
            .entries()
            .iter()
            .any(|item| item.directory == directory && !item.is_registered())
    );
    std::fs::remove_dir_all(&directory).unwrap();
    drop(page.set_registry(Arc::new(Registry::load(&root).unwrap())));
    assert_eq!(
        page.selected_entry().map(|entry| &entry.directory),
        Some(&broken)
    );
    std::fs::remove_dir_all(root).unwrap();
}
