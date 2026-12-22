//! 检查不同型号的草稿隔离、外部同步与保存回执。

#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::sync::Arc;

use super::*;
use crate::ui::pages::catalog;
use crate::ui::pages::catalog::Catalog;
use crate::ui::test_helpers::default_snapshot;

#[test]
fn select_builds_draft_pages_from_catalog_and_routes_messages_per_device() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-workspace-{}-{unique}", std::process::id()));
    let first = padnorm_core::mapping::gamepad::models::DEVICES[0];
    let second = padnorm_core::mapping::gamepad::models::DEVICES[1];
    let mut catalog = Catalog::new_test(directory.clone());
    let mut workspace = Workspace::new(Output::new(|_| {}));
    let sync = |workspace: &mut Workspace, catalog: &mut Catalog, snapshot| {
        let message = catalog::Message::Synced(
            catalog.revision(),
            std::time::Instant::now(),
            Arc::new(snapshot),
        );
        drop(workspace.apply_catalog(catalog, message));
    };
    sync(
        &mut workspace,
        &mut catalog,
        default_snapshot(&directory, first),
    );
    // 选择设备直接以 Catalog 基线建草稿页，不在界面线程异步读盘。
    workspace.select(Some((first, first.input_capabilities())), &mut catalog);
    assert_eq!(catalog.selected(), Some(first.id));
    assert_eq!(
        workspace.pages[first.id].draft,
        catalog.snapshot(first.id).unwrap().profile
    );
    workspace.select(Some((second, second.input_capabilities())), &mut catalog);
    assert!(workspace.pages.contains_key(first.id));
    assert!(!workspace.pages.contains_key(second.id));
    // 第二个型号首次加载尚未完成；收到基线后创建草稿页。
    sync(
        &mut workspace,
        &mut catalog,
        default_snapshot(&directory, second),
    );
    assert_eq!(
        workspace.pages[second.id].draft,
        catalog.snapshot(second.id).unwrap().profile
    );
    // 消息携带型号标识；编辑非选中型号仍交回原页面，不串草稿。
    drop(workspace.update(
        Message::ForDevice(
            first.id,
            mapping::Message::Binding(
                padnorm_core::mapping::GamepadButton::South.into(),
                mapping::BindingEdit::Turbo(true),
            ),
        ),
        &mut catalog,
        &Registry::default(),
    ));
    assert!(workspace.dirty(first.id));
    assert!(!workspace.dirty(second.id));
    // 重复选择保留已有草稿，不重建页面。
    workspace.select(Some((first, first.input_capabilities())), &mut catalog);
    assert!(workspace.dirty(first.id));

    // 基线刷新经 Workspace 分发：未脏草稿跟随新基线，脏草稿保留。
    let mut refreshed = catalog.snapshot(second.id).unwrap().profile.clone();
    refreshed.layers[0]
        .binding_mut(second.input_capabilities().press_sources().next().unwrap())
        .unwrap()
        .turbo = true;
    std::fs::write(
        directory.join(second.id).join("default.yaml"),
        refreshed.to_yaml().unwrap(),
    )
    .unwrap();
    let new_baseline = Snapshot::read(&directory, second).unwrap();
    sync(&mut workspace, &mut catalog, new_baseline);
    assert_eq!(workspace.pages[second.id].draft, refreshed);
    assert!(!workspace.dirty(second.id));
    let draft = workspace.pages[first.id].draft.clone();
    let mut first_refreshed = catalog.snapshot(first.id).unwrap().profile.clone();
    first_refreshed.layers[0]
        .binding_mut(first.input_capabilities().press_sources().nth(1).unwrap())
        .unwrap()
        .turbo = true;
    std::fs::write(
        directory.join(first.id).join("default.yaml"),
        first_refreshed.to_yaml().unwrap(),
    )
    .unwrap();
    let first_baseline = Snapshot::read(&directory, first).unwrap();
    sync(&mut workspace, &mut catalog, first_baseline);
    assert_eq!(workspace.pages[first.id].draft, draft);
    assert!(workspace.dirty(first.id));
    assert!(workspace.pages[first.id].conflict);
    assert!(!workspace.pages[first.id].history.can_undo());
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
    let device = padnorm_core::mapping::gamepad::models::DEVICES[0];
    let original = default_snapshot(&directory, device);
    let mut catalog = Catalog::new_test(directory.clone());
    let mut workspace = Workspace::new(Output::new(|_| {}));
    workspace.select(Some((device, device.input_capabilities())), &mut catalog);
    drop(workspace.apply_catalog(
        &mut catalog,
        catalog::Message::Finished(Some(Arc::new(original.clone()))),
    ));

    let copied = original
        .copy(&directory, "default.yaml", |stem| format!("copy-{stem}"))
        .unwrap();
    assert_eq!(copied.path, original.path);
    assert_eq!(copied.profile, original.profile);
    let copied = catalog::Message::Finished(Some(Arc::new(copied)));
    drop(workspace.apply_catalog(&mut catalog, copied.clone()));

    let registry = Registry::default();
    drop(workspace.update(
        Message::ForDevice(
            device.id,
            mapping::Message::Binding(
                padnorm_core::mapping::GamepadButton::South.into(),
                mapping::BindingEdit::Turbo(true),
            ),
        ),
        &mut catalog,
        &registry,
    ));
    let edited = workspace.pages[device.id].draft.clone();
    assert!(workspace.dirty(device.id));
    // 撤销后收到相同目录基线，重做仍应可用。
    let edit = |message| Message::ForDevice(device.id, message);
    drop(workspace.update(edit(mapping::Message::Undo), &mut catalog, &registry));
    drop(workspace.apply_catalog(&mut catalog, copied));
    assert!(workspace.pages[device.id].history.can_redo());
    drop(workspace.update(edit(mapping::Message::Redo), &mut catalog, &registry));
    drop(workspace.update(Message::Save(device.id), &mut catalog, &registry));
    assert!(catalog.locks_mapping());
    let saved = workspace.pages[device.id]
        .saved
        .save(&directory, &edited)
        .unwrap();
    // 回执到达时，目录基线和草稿应在同一次更新内同步。
    drop(workspace.update(
        Message::Catalog(catalog::Message::Finished(Some(Arc::new(saved)))),
        &mut catalog,
        &registry,
    ));
    assert_eq!(catalog.snapshot(device.id).unwrap().profile, edited);
    assert_eq!(workspace.pages[device.id].draft, edited);
    assert!(!workspace.dirty(device.id));
    assert!(!workspace.pages[device.id].history.can_undo());
    assert!(!workspace.pages[device.id].conflict);
    assert!(!catalog.locks_mapping());
    std::fs::remove_dir_all(directory).unwrap();
}
