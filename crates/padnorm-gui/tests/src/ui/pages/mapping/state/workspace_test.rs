//! 契约C适配：Workspace 只持 per-device 草稿页，基线一律来自共享 Catalog；
//! 刷新归 Catalog 订阅，本模块不再有 Loaded/RetryLoad 与周期订阅。
//! 配置操作（新建/导入等）语义由 tests/src/ui/pages/catalog/state_test.rs 覆盖。

#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;
use crate::ui::pages::catalog;
use crate::ui::pages::catalog::Catalog;

#[test]
fn select_builds_draft_pages_from_catalog_and_routes_messages_per_device() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-workspace-{}-{unique}", std::process::id()));
    let first = padnorm::mapping::gamepad::models::DEVICES[0];
    let second = padnorm::mapping::gamepad::models::DEVICES[1];
    let settings =
        padnorm::test_support::load_settings_at(&directory.join("settings.yaml")).unwrap();
    let mut catalog = Catalog::new_test(directory.clone());
    // 基线经后台同步消息进入 Catalog，不依赖映射页订阅。
    padnorm::test_support::load_active_profile(&directory, &settings, first).unwrap();
    let first_snapshot = Snapshot::read(&directory, first).unwrap();
    drop(catalog.update(catalog::Message::Synced(
        first.id,
        catalog.revision(),
        std::time::Instant::now(),
        std::sync::Arc::new(first_snapshot),
    )));
    let mut workspace = Workspace::new(Output::new(|_| {}));
    // 选择设备直接以 Catalog 基线建草稿页，不在界面线程异步读盘。
    workspace.select(Some(first), None, &catalog);
    assert_eq!(workspace.selected, Some(first.id));
    assert_eq!(
        workspace.pages[first.id].draft,
        catalog.snapshot(first.id).unwrap().profile
    );
    workspace.select(Some(second), None, &catalog);
    assert!(workspace.pages.contains_key(first.id));
    assert!(!workspace.pages.contains_key(second.id));
    // 第二个型号首次加载尚未完成；收到基线后创建草稿页。
    padnorm::test_support::load_active_profile(&directory, &settings, second).unwrap();
    let second_snapshot = Snapshot::read(&directory, second).unwrap();
    drop(catalog.update(catalog::Message::Synced(
        second.id,
        catalog.revision(),
        std::time::Instant::now(),
        std::sync::Arc::new(second_snapshot.clone()),
    )));
    workspace.ensure_page(&second_snapshot);
    assert_eq!(
        workspace.pages[second.id].draft,
        catalog.snapshot(second.id).unwrap().profile
    );
    // 消息携带型号标识；编辑非选中型号仍交回原页面，不串草稿。
    drop(workspace.update(
        Message::ButtonMapping(
            first.id,
            mapping::Message::Binding(
                padnorm::mapping::GamepadButton::South.into(),
                mapping::BindingEdit::Turbo(true),
            ),
        ),
        &mut catalog,
        &Registry::default(),
    ));
    assert!(workspace.dirty(first.id));
    assert!(!workspace.dirty(second.id));
    // 重复选择保留已有草稿，不重建页面。
    workspace.select(Some(first), None, &catalog);
    assert!(workspace.dirty(first.id));

    // 基线刷新经 Workspace 分发：未脏草稿跟随新基线，脏草稿保留。
    let mut refreshed = catalog.snapshot(second.id).unwrap().profile.clone();
    refreshed.layers[0]
        .binding_mut(second.input_capabilities().buttons().next().unwrap())
        .unwrap()
        .turbo = true;
    std::fs::write(
        directory.join(second.id).join("default.yaml"),
        refreshed.to_yaml().unwrap(),
    )
    .unwrap();
    let new_baseline = Snapshot::read(&directory, second).unwrap();
    let old_second = catalog.snapshot(second.id).unwrap().clone();
    drop(catalog.update(catalog::Message::Synced(
        second.id,
        catalog.revision(),
        std::time::Instant::now(),
        std::sync::Arc::new(new_baseline.clone()),
    )));
    workspace.sync_baseline(second.id, &old_second, &new_baseline);
    assert_eq!(workspace.pages[second.id].draft, refreshed);
    assert!(!workspace.dirty(second.id));
    let draft = workspace.pages[first.id].draft.clone();
    let mut first_refreshed = catalog.snapshot(first.id).unwrap().profile.clone();
    first_refreshed.layers[0]
        .binding_mut(first.input_capabilities().buttons().nth(1).unwrap())
        .unwrap()
        .turbo = true;
    std::fs::write(
        directory.join(first.id).join("default.yaml"),
        first_refreshed.to_yaml().unwrap(),
    )
    .unwrap();
    let first_baseline = Snapshot::read(&directory, first).unwrap();
    let old_first = catalog.snapshot(first.id).unwrap().clone();
    workspace.sync_baseline(first.id, &old_first, &first_baseline);
    assert_eq!(workspace.pages[first.id].draft, draft);
    assert!(workspace.dirty(first.id));
    assert!(workspace.pages[first.id].conflict);
    std::fs::remove_dir_all(directory).unwrap();
}
#[test]
fn directory_only_change_advances_the_clean_drafts_save_baseline() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-workspace-directory-{}-{unique}",
        std::process::id()
    ));
    let device = padnorm::mapping::gamepad::models::DEVICES[0];
    let settings =
        padnorm::test_support::load_settings_at(&directory.join("settings.yaml")).unwrap();
    padnorm::test_support::load_active_profile(&directory, &settings, device).unwrap();
    let original = Snapshot::read(&directory, device).unwrap();
    let mut catalog = Catalog::new_test(directory.clone());
    let mut workspace = Workspace::new(Output::new(|_| {}));
    drop(catalog.select(Some(device)));
    workspace.select(Some(device), None, &catalog);
    drop(workspace.apply_catalog(
        &mut catalog,
        catalog::Message::Written(Ok(Box::new(original.clone()))),
    ));

    let copied = original
        .copy(&directory, "default.yaml", |stem| format!("copy-{stem}"))
        .unwrap();
    assert_eq!(copied.path, original.path);
    assert_eq!(copied.profile, original.profile);
    drop(workspace.apply_catalog(
        &mut catalog,
        catalog::Message::Written(Ok(Box::new(copied))),
    ));

    let mut edited = original.profile;
    edited.layers[0]
        .binding_mut(padnorm::mapping::GamepadButton::South)
        .unwrap()
        .turbo = true;
    assert_eq!(
        workspace.pages[device.id]
            .saved
            .save(&directory, &edited)
            .unwrap()
            .profile,
        edited
    );
    std::fs::remove_dir_all(directory).unwrap();
}
