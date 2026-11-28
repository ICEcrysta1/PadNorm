//! 契约C适配：Workspace 只持 per-device 草稿页，基线一律来自共享 Catalog；
//! 刷新归 Catalog 订阅，本模块不再有 Loaded/RetryLoad 与周期订阅。
//! 配置操作（新建/导入等）语义回归已迁至 tests/src/ui/catalog/mod_test.rs。

#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;
use crate::ui::catalog;
use crate::ui::catalog::Catalog;

#[test]
fn select_builds_draft_pages_from_catalog_and_routes_messages_per_device() {
    let _guard = crate::messages::serial_guard();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-workspace-{}-{unique}", std::process::id()));
    let first = crate::mapping::gamepad::device::models::DEVICES[0];
    let second = crate::mapping::gamepad::device::models::DEVICES[1];
    let settings = crate::settings::Settings::load_at(&directory.join("settings.yaml")).unwrap();
    let mut catalog = Catalog::new_test(directory.clone());
    // 基线经后台同步消息进入 Catalog，不依赖映射页订阅。
    crate::settings::catalog::load_active(&directory, &settings, first).unwrap();
    let first_snapshot = Snapshot::read(&directory, first).unwrap();
    drop(catalog.update(catalog::Message::Synced(
        first.id,
        catalog.revision(),
        std::time::Instant::now(),
        std::sync::Arc::new(first_snapshot),
    )));
    let mut workspace = Workspace::new();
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
    crate::settings::catalog::load_active(&directory, &settings, second).unwrap();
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
            button_mapping::Message::Binding(
                crate::mapping::GamepadButton::South.into(),
                button_mapping::BindingEdit::Turbo(true),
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
    let device = crate::mapping::gamepad::device::models::DEVICES[0];
    let settings = crate::settings::Settings::load_at(&directory.join("settings.yaml")).unwrap();
    crate::settings::catalog::load_active(&directory, &settings, device).unwrap();
    let original = Snapshot::read(&directory, device).unwrap();
    let mut catalog = Catalog::new_test(directory.clone());
    let mut workspace = Workspace::new();
    drop(catalog.select(Some(device)));
    workspace.select(Some(device), None, &catalog);
    drop(workspace.apply_catalog(
        &mut catalog,
        catalog::Message::Written(Ok(Box::new(original.clone()))),
    ));

    let copied = original.copy(&directory, "default.yaml").unwrap();
    assert_eq!(copied.path, original.path);
    assert_eq!(copied.profile, original.profile);
    drop(workspace.apply_catalog(
        &mut catalog,
        catalog::Message::Written(Ok(Box::new(copied))),
    ));

    let mut edited = original.profile;
    edited.layers[0]
        .binding_mut(crate::mapping::GamepadButton::South)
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

/// 冲突回归：草稿脏时外部修改不得覆盖草稿且必须报冲突；未脏则同步草稿。
#[test]
fn sync_baseline_keeps_dirty_drafts_and_reports_external_changes() {
    let _guard = crate::messages::serial_guard();
    use button_mapping::BindingEdit;
    use button_mapping::Message;
    use button_mapping::Page;
    use button_mapping::selection::Selection;
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-conflict-{}-{unique}", std::process::id()));
    let device = crate::mapping::gamepad::device::models::find("dualsense_edge").unwrap();
    let settings = crate::settings::Settings::load_at(&directory.join("settings.yaml")).unwrap();
    crate::settings::catalog::load_active(&directory, &settings, device).unwrap();
    let baseline = Snapshot::read(&directory, device).unwrap();
    let mut page = Page::new(&baseline);
    assert!(!page.dirty());

    // 未脏：外部修改直接同步草稿，不报冲突。
    let mut external = baseline.profile.clone();
    external.layers[0]
        .binding_mut(crate::mapping::GamepadButton::South)
        .unwrap()
        .turbo = true;
    std::fs::write(&baseline.path, external.to_yaml().unwrap()).unwrap();
    let changed = Snapshot::read(&directory, device).unwrap();
    page.sync_baseline(&baseline, &changed);
    assert_eq!(page.draft, external);
    assert!(!page.dirty());
    assert!(!page.conflict);

    // 草稿脏：外部修改不得覆盖草稿，且必须报冲突。
    drop(page.update(
        Message::Select(Selection::Button(crate::mapping::GamepadButton::East)),
        &changed,
        &Registry::default(),
    ));
    drop(page.update(
        Message::Binding(
            crate::mapping::GamepadButton::East.into(),
            BindingEdit::Turbo(true),
        ),
        &changed,
        &Registry::default(),
    ));
    assert!(page.dirty());
    let draft = page.draft.clone();
    let mut further = external.clone();
    further.layers[0]
        .binding_mut(crate::mapping::GamepadButton::West)
        .unwrap()
        .turbo = true;
    std::fs::write(&baseline.path, further.to_yaml().unwrap()).unwrap();
    let conflict = Snapshot::read(&directory, device).unwrap();
    page.sync_baseline(&changed, &conflict);
    assert_eq!(page.draft, draft);
    assert!(page.dirty());
    assert!(page.conflict);
    // 草稿原始基线不被外部刷新覆盖；保存以原始基线为 base 三方合并，
    // 草稿改过的字段（East）与外部改动（West）都保留，不再整份覆盖或拒绝。
    assert_eq!(page.saved.profile, changed.profile);
    let merged = page.saved.save(&directory, &page.draft).unwrap();
    let layer = &merged.profile.layers[0];
    assert!(
        layer
            .binding(crate::mapping::GamepadButton::South)
            .unwrap()
            .turbo
    );
    assert!(
        layer
            .binding(crate::mapping::GamepadButton::East)
            .unwrap()
            .turbo
    );
    assert!(
        layer
            .binding(crate::mapping::GamepadButton::West)
            .unwrap()
            .turbo
    );
    // 恢复外部修改后的磁盘内容，隔离后续“仅索引变化不报冲突”用例。
    std::fs::write(&baseline.path, further.to_yaml().unwrap()).unwrap();

    // 脏但激活文件路径与内容未变（仅目录索引变化）不报冲突。
    let mut settings = conflict.settings.clone();
    settings
        .devices
        .get_mut(device.id)
        .unwrap()
        .profiles
        .push("未登记.yaml".into());
    crate::settings::Settings::update_at(&directory.join("settings.yaml"), |current| {
        *current = settings.clone();
        Ok(())
    })
    .unwrap();
    let index_only = Snapshot::read(&directory, device).unwrap();
    page.conflict = false;
    page.sync_baseline(&conflict, &index_only);
    assert_eq!(page.draft, draft);
    assert!(!page.conflict);

    // 放弃草稿回到基线：内存权威，不再读盘。
    drop(page.update(Message::Discard, &index_only, &Registry::default()));
    assert_eq!(page.draft, index_only.profile);
    assert!(!page.dirty());
    std::fs::remove_dir_all(directory).unwrap();
}

/// 连续两次外部修改不得替换脏草稿：脏判断按草稿原始基线 saved，即便外部第一次
/// 修改恰好等于草稿内容，第二次修改也不能把草稿误判未脏而跟随走。
#[test]
fn consecutive_external_changes_preserve_dirty_draft() {
    let _guard = crate::messages::serial_guard();
    use button_mapping::Page;
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-consecutive-{}-{unique}",
        std::process::id()
    ));
    let device = crate::mapping::gamepad::device::models::find("dualsense_edge").unwrap();
    let settings = crate::settings::Settings::load_at(&directory.join("settings.yaml")).unwrap();
    crate::settings::catalog::load_active(&directory, &settings, device).unwrap();
    let baseline = Snapshot::read(&directory, device).unwrap();
    let mut page = Page::new(&baseline);

    // 用户草稿 B：South turbo（原始基线 saved 仍为 A）。
    let south = crate::mapping::GamepadButton::South;
    drop(page.update(
        button_mapping::Message::Binding(south.into(), button_mapping::BindingEdit::Turbo(true)),
        &baseline,
        &Registry::default(),
    ));
    let draft_b = page.draft.clone();
    assert!(page.dirty());
    assert_eq!(
        page.differences[0].selections,
        [button_mapping::Selection::Button(south)].into()
    );
    assert!(page.differences[1..].iter().all(|layer| !layer.dirty));

    // 外部第一次改成 B（与草稿同内容）：old=A new=B，草稿相对 saved A 仍脏，保留。
    std::fs::write(&baseline.path, draft_b.to_yaml().unwrap()).unwrap();
    let external_b = Snapshot::read(&directory, device).unwrap();
    page.sync_baseline(&baseline, &external_b);
    assert_eq!(page.draft, draft_b);
    assert_eq!(page.saved.profile, baseline.profile);
    assert!(!page.dirty());
    assert!(page.differences[0].selections.is_empty());

    // 外部第二次改成 C：old=B new=C，草稿相对 saved A 仍脏，不得被跟随成 C。
    let mut profile_c = draft_b.clone();
    profile_c.layers[0]
        .binding_mut(crate::mapping::GamepadButton::West)
        .unwrap()
        .turbo = true;
    std::fs::write(&baseline.path, profile_c.to_yaml().unwrap()).unwrap();
    let external_c = Snapshot::read(&directory, device).unwrap();
    page.sync_baseline(&external_b, &external_c);
    assert_eq!(page.draft, draft_b);
    assert_eq!(page.saved.profile, baseline.profile);
    assert!(page.dirty());
    assert_eq!(
        page.differences[0].selections,
        [button_mapping::Selection::Button(
            crate::mapping::GamepadButton::West
        )]
        .into()
    );
    std::fs::remove_dir_all(directory).unwrap();
}
