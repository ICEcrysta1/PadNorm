#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;

/// 冲突回归：草稿脏时外部修改不得覆盖草稿且必须报冲突；未脏则同步草稿。
#[test]
fn sync_baseline_keeps_dirty_drafts_and_reports_external_changes() {
    use padnorm::integrations::output::Event;
    use padnorm::integrations::output::Level;
    use padnorm::mapping::gamepad::models::DeviceKind;

    let (output, events) = padnorm::test_support::capture_output();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-conflict-{}-{unique}", std::process::id()));
    let device = padnorm::mapping::gamepad::models::find("dualsense_edge").unwrap();
    let settings =
        padnorm::test_support::load_settings_at(&directory.join("settings.yaml")).unwrap();
    padnorm::test_support::load_active_profile(&directory, &settings, device).unwrap();
    let baseline = Snapshot::read(&directory, device).unwrap();
    let mut page = Page::new(&baseline, output);
    assert!(!page.dirty());

    // 未脏：外部修改直接同步草稿，不报冲突。
    let mut external = baseline.profile.clone();
    external.output = Some(DeviceKind::DualSense5);
    external.layers[0]
        .binding_mut(padnorm::mapping::GamepadButton::South)
        .unwrap()
        .turbo = true;
    std::fs::write(&baseline.path, external.to_yaml().unwrap()).unwrap();
    let changed = Snapshot::read(&directory, device).unwrap();
    page.sync_baseline(&baseline, &changed);
    assert_eq!(page.draft, external);
    assert!(!page.dirty());
    assert!(!page.conflict);
    assert!(events.try_recv().is_err());

    // 草稿脏：外部修改不得覆盖草稿，且必须报冲突。
    drop(page.update(
        Message::OutputModel(Some(DeviceKind::Xbox360)),
        &changed,
        &Registry::default(),
    ));
    assert!(page.dirty());
    drop(page.update(
        Message::Select(Selection::Button(padnorm::mapping::GamepadButton::East)),
        &changed,
        &Registry::default(),
    ));
    drop(page.update(
        Message::Binding(
            padnorm::mapping::GamepadButton::East.into(),
            BindingEdit::Turbo(true),
        ),
        &changed,
        &Registry::default(),
    ));
    assert!(page.dirty());
    let draft = page.draft.clone();
    let mut further = external.clone();
    further.layers[0]
        .binding_mut(padnorm::mapping::GamepadButton::West)
        .unwrap()
        .turbo = true;
    std::fs::write(&baseline.path, further.to_yaml().unwrap()).unwrap();
    let conflict = Snapshot::read(&directory, device).unwrap();
    page.sync_baseline(&changed, &conflict);
    assert_eq!(page.draft, draft);
    assert!(page.dirty());
    assert!(page.conflict);
    let Event::Notification(notice) = events.try_recv().unwrap() else {
        panic!("需要收到配置冲突通知");
    };
    assert_eq!(notice.category, Category::Mapping);
    assert_eq!(notice.level, Level::Warning);
    assert_eq!(notice.message, message::profile_external_change());
    // 草稿原始基线不被外部刷新覆盖；保存以原始基线为 base 三方合并，
    // 草稿改过的字段（East）与外部改动（West）都保留，不再整份覆盖或拒绝。
    assert_eq!(page.saved.profile, changed.profile);
    let merged = page.saved.save(&directory, &page.draft).unwrap();
    assert_eq!(
        Snapshot::read(&directory, device).unwrap().profile.output,
        Some(DeviceKind::Xbox360)
    );
    let layer = &merged.profile.layers[0];
    assert!(
        layer
            .binding(padnorm::mapping::GamepadButton::South)
            .unwrap()
            .turbo
    );
    assert!(
        layer
            .binding(padnorm::mapping::GamepadButton::East)
            .unwrap()
            .turbo
    );
    assert!(
        layer
            .binding(padnorm::mapping::GamepadButton::West)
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
    padnorm::test_support::update_settings_at(&directory.join("settings.yaml"), |current| {
        *current = settings.clone();
        Ok(())
    })
    .unwrap();
    let index_only = Snapshot::read(&directory, device).unwrap();
    page.conflict = false;
    page.sync_baseline(&conflict, &index_only);
    assert_eq!(page.draft, draft);
    assert!(!page.conflict);
    assert!(events.try_recv().is_err());

    // 放弃草稿回到基线：内存权威，不再读盘。
    drop(page.update(Message::Discard, &index_only, &Registry::default()));
    assert_eq!(page.draft, index_only.profile);
    assert!(!page.dirty());
    drop(page.update(
        Message::OutputModel(None),
        &index_only,
        &Registry::default(),
    ));
    assert!(page.dirty());
    let follow_device = page.saved.save(&directory, &page.draft).unwrap();
    assert_eq!(follow_device.profile.output, None);
    assert_eq!(follow_device.profile.layers, index_only.profile.layers);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn binding_edit_uses_output_targets_and_keeps_inactive_targets_when_following_device() {
    use padnorm::mapping::GamepadButton;
    use padnorm::mapping::gamepad::models::DeviceKind;

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-output-edit-{}-{unique}",
        std::process::id()
    ));
    let device = padnorm::mapping::gamepad::models::find("xbox_360").unwrap();
    let settings =
        padnorm::test_support::load_settings_at(&directory.join("settings.yaml")).unwrap();
    padnorm::test_support::load_active_profile(&directory, &settings, device).unwrap();
    let baseline = Snapshot::read(&directory, device).unwrap();
    let mut page = Page::new(&baseline, Output::new(|_| {}));
    let registry = Registry::default();
    let south = GamepadButton::South;
    let paddle = GamepadButton::LeftPaddle;
    let bind = |source: GamepadButton, target: GamepadButton| {
        Message::Binding(source.into(), BindingEdit::Target(target.into()))
    };

    drop(page.update(bind(south, paddle), &baseline, &registry));
    assert_eq!(page.draft, baseline.profile);
    drop(page.update(
        Message::OutputModel(Some(DeviceKind::DualSenseEdge)),
        &baseline,
        &registry,
    ));
    drop(page.update(bind(south, paddle), &baseline, &registry));
    drop(page.update(bind(paddle, south), &baseline, &registry));
    assert_eq!(
        page.draft.layers[0].binding(south).unwrap().target,
        paddle.into()
    );
    assert!(page.draft.layers[0].binding(paddle).is_none());

    let saved = page.saved.save(&directory, &page.draft).unwrap();
    let mut page = Page::new(&saved, Output::new(|_| {}));
    drop(page.update(Message::OutputModel(None), &saved, &registry));
    drop(page.update(bind(south, GamepadButton::RightPaddle), &saved, &registry));
    assert_eq!(page.draft.layers, saved.profile.layers);
    page.saved.save(&directory, &page.draft).unwrap();
    assert_eq!(
        Snapshot::read(&directory, device).unwrap().profile,
        page.draft
    );
    std::fs::remove_dir_all(directory).unwrap();
}

/// 连续两次外部修改不得替换脏草稿：脏判断按草稿原始基线 saved，即便外部第一次
/// 修改恰好等于草稿内容，第二次修改也不能把草稿误判未脏而跟随走。
#[test]
fn consecutive_external_changes_preserve_dirty_draft() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-consecutive-{}-{unique}",
        std::process::id()
    ));
    let device = padnorm::mapping::gamepad::models::find("dualsense_edge").unwrap();
    let settings =
        padnorm::test_support::load_settings_at(&directory.join("settings.yaml")).unwrap();
    padnorm::test_support::load_active_profile(&directory, &settings, device).unwrap();
    let baseline = Snapshot::read(&directory, device).unwrap();
    let mut page = Page::new(&baseline, Output::new(|_| {}));

    // 用户草稿 B：South turbo（原始基线 saved 仍为 A）。
    let south = padnorm::mapping::GamepadButton::South;
    drop(page.update(
        Message::Binding(south.into(), BindingEdit::Turbo(true)),
        &baseline,
        &Registry::default(),
    ));
    let draft_b = page.draft.clone();
    assert!(page.dirty());
    assert_eq!(
        page.differences[0].selections,
        [Selection::Button(south)].into()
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
        .binding_mut(padnorm::mapping::GamepadButton::West)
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
        [Selection::Button(padnorm::mapping::GamepadButton::West)].into()
    );
    std::fs::remove_dir_all(directory).unwrap();
}
