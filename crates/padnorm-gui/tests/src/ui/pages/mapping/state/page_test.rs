#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;
use crate::ui::test_helpers::capture_output;
use crate::ui::test_helpers::default_snapshot;

#[test]
fn undo_groups_drags_and_tracks_changes_across_layers_and_output() {
    use padnorm_core::mapping::StickConfig;
    use padnorm_core::mapping::gamepad::models;
    use padnorm_core::mapping::gamepad::models::OutputKind;

    let directory = std::env::temp_dir().join(format!("padnorm-history-{}", std::process::id()));
    let snapshot = default_snapshot(&directory, &models::DUALSENSE);
    let registry = Registry::default();
    let mut page = Page::new(&snapshot, Output::new(|_| {}));
    let send = |page: &mut Page, message| drop(page.update(message, &snapshot, &registry));
    send(&mut page, Message::Select(Selection::LeftStick));
    for value in [12.0, 14.0, 17.0] {
        send(
            &mut page,
            Message::StickNumber(StickConfig::INNER_DEADZONE, value),
        );
    }
    let first = page.draft.clone();
    assert_ne!(first, snapshot.profile);
    page.history.end_edit();
    send(
        &mut page,
        Message::StickNumber(StickConfig::INNER_DEADZONE, 22.0),
    );
    send(&mut page, Message::Undo);
    assert_eq!(page.draft, first);
    send(&mut page, Message::Layer(1));
    send(&mut page, Message::Undo);
    assert_eq!(page.layer, 1);
    assert_eq!(page.draft, snapshot.profile);
    assert!(!page.dirty());
    assert!(!page.history.can_undo());
    let copied = snapshot
        .copy(&directory, "default.yaml", |_| "副本".into())
        .unwrap();
    page.sync_baseline(&snapshot, &copied);
    assert!(page.history.can_redo());
    drop(page.update(Message::Redo, &copied, &registry));
    let removed = copied.delete(&directory, "副本.yaml").unwrap();
    page.sync_baseline(&copied, &removed);
    assert!(page.history.can_undo());
    assert_eq!(page.draft, first);
    assert!(page.dirty());
    assert!(page.layer_changes().is_empty());
    send(&mut page, Message::OutputModel(Some(OutputKind::Xbox360)));
    assert!(!page.history.can_redo());
    send(&mut page, Message::Undo);
    assert_eq!(page.draft, first);
    send(&mut page, Message::Layer(0));
    assert!(page.layer_changes().contains(&Selection::LeftStick));
    send(&mut page, Message::Discard);
    assert!(!page.history.can_redo() && !page.history.can_undo());
    assert!(!page.dirty());
    std::fs::remove_dir_all(directory).unwrap();
}

/// 冲突回归：草稿脏时外部修改不得覆盖草稿且必须报冲突；未脏则同步草稿。
#[test]
fn sync_baseline_keeps_dirty_drafts_and_reports_external_changes() {
    use padnorm_core::integrations::output::Event;
    use padnorm_core::integrations::output::Level;
    use padnorm_core::mapping::gamepad::models::OutputKind;

    let (output, events) = capture_output();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-conflict-{}-{unique}", std::process::id()));
    let device = padnorm_core::mapping::gamepad::models::find("dualsense_edge").unwrap();
    let baseline = default_snapshot(&directory, device);
    let mut page = Page::new(&baseline, output);
    assert!(!page.dirty());

    // 未脏：外部修改直接同步草稿，不报冲突。
    let mut external = baseline.profile.clone();
    external.output = Some(OutputKind::DualSense);
    external.layers[0]
        .binding_mut(padnorm_core::mapping::GamepadButton::South)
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
        Message::OutputModel(Some(OutputKind::Xbox360)),
        &changed,
        &Registry::default(),
    ));
    assert!(page.dirty());
    drop(page.update(
        Message::Select(Selection::Button(
            padnorm_core::mapping::GamepadButton::East,
        )),
        &changed,
        &Registry::default(),
    ));
    drop(page.update(
        Message::Binding(
            padnorm_core::mapping::GamepadButton::East.into(),
            BindingEdit::Turbo(true),
        ),
        &changed,
        &Registry::default(),
    ));
    assert!(page.dirty());
    let draft = page.draft.clone();
    let mut further = external.clone();
    further.layers[0]
        .binding_mut(padnorm_core::mapping::GamepadButton::West)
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

    // 仅目录变化不报冲突，也不改变三方合并基线。
    let index_only = conflict
        .copy(&directory, "default.yaml", |_| "副本".into())
        .unwrap();
    page.conflict = false;
    page.sync_baseline(&conflict, &index_only);
    assert_eq!(page.draft, draft);
    assert!(!page.conflict);
    assert!(events.try_recv().is_err());
    // 草稿原始基线不被外部刷新覆盖；保存以原始基线为 base 三方合并，
    // 草稿改过的字段（East）与外部改动（West）都保留，不再整份覆盖或拒绝。
    assert_eq!(page.saved.profile, changed.profile);
    let merged = page.saved.save(&directory, &page.draft).unwrap();
    assert_eq!(
        Snapshot::read(&directory, device).unwrap().profile.output,
        Some(OutputKind::Xbox360)
    );
    let layer = &merged.profile.layers[0];
    assert!(
        layer
            .binding(padnorm_core::mapping::GamepadButton::South)
            .unwrap()
            .turbo
    );
    assert!(
        layer
            .binding(padnorm_core::mapping::GamepadButton::East)
            .unwrap()
            .turbo
    );
    assert!(
        layer
            .binding(padnorm_core::mapping::GamepadButton::West)
            .unwrap()
            .turbo
    );
    // 恢复外部修改后的磁盘内容。
    std::fs::write(&baseline.path, further.to_yaml().unwrap()).unwrap();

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

    // 即使两个文件原来内容相同，切换激活项后也不能将旧草稿写进副本。
    let switched = follow_device.activate(&directory, "副本.yaml").unwrap();
    page.sync_baseline(&index_only, &switched);
    assert_eq!(page.saved.path, index_only.path);
    assert!(page.saved.save(&directory, &page.draft).is_err());
    assert_eq!(Snapshot::read(&directory, device).unwrap().profile, further);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn binding_edit_uses_output_targets_and_keeps_inactive_targets_when_following_device() {
    use padnorm_core::mapping::GamepadButton;
    use padnorm_core::mapping::TouchpadAction;
    use padnorm_core::mapping::TouchpadId;
    use padnorm_core::mapping::gamepad::models::OutputKind;
    use padnorm_core::mapping::gamepad::models::PLAYSTATION_TOUCHPADS;

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-output-edit-{}-{unique}",
        std::process::id()
    ));
    let device = padnorm_core::mapping::gamepad::models::find("xbox_360").unwrap();
    let baseline = default_snapshot(&directory, device);
    let mut page = Page::new(&baseline, Output::new(|_| {}));
    let registry = Registry::default();
    let south = GamepadButton::South;
    let paddle = GamepadButton::LeftPaddle1;
    let bind = |source: GamepadButton, target: GamepadButton| {
        Message::Binding(source.into(), BindingEdit::Target(target.into()))
    };

    // 扳机的按压映射切出插件时，不能连带清空同一选区内休眠的轴配置。
    let mut trigger = Page::new(&baseline, Output::new(|_| {}));
    let button = GamepadButton::LeftTrigger;
    let plugin = "{plugin: 019b6bae-8fc4-49c9-aef2-2e392d022e7e, id: fire}";
    drop(trigger.update(
        Message::Select(Selection::Button(button)),
        &baseline,
        &registry,
    ));
    let layer = &mut trigger.draft.layers[0];
    layer.binding_mut(button).unwrap().target = padnorm_core::mapping::Target::Plugin {
        plugin: serde_saphyr::from_str(plugin).unwrap(),
    };
    *layer.plugin_config_mut() = serde_saphyr::from_str(&format!(
        "button_left_trigger: {{target: {plugin}, values: {{enabled: true}}}}\nleft_trigger: {{target: {plugin}, values: {{enabled: true}}}}"
    )).unwrap();
    drop(trigger.update(bind(button, south), &baseline, &registry));
    let overrides = trigger.draft.layers[0].plugin_config();
    assert!(!overrides.contains_key("button_left_trigger"));
    assert!(overrides.contains_key("left_trigger"));

    drop(page.update(bind(south, paddle), &baseline, &registry));
    assert_eq!(page.draft, baseline.profile);
    drop(page.update(
        Message::OutputModel(Some(OutputKind::DualSenseEdge)),
        &baseline,
        &registry,
    ));
    drop(page.update(bind(south, paddle), &baseline, &registry));
    drop(page.update(bind(paddle, south), &baseline, &registry));
    assert_eq!(
        page.draft.layers[0].binding(south).unwrap().target,
        paddle.into()
    );
    assert_eq!(
        page.draft.layers[0].binding(paddle).unwrap().target,
        paddle.into()
    );

    let saved = page.saved.save(&directory, &page.draft).unwrap();
    let mut page = Page::new(&saved, Output::new(|_| {}));
    drop(page.update(Message::OutputModel(None), &saved, &registry));
    drop(page.update(bind(south, GamepadButton::RightPaddle1), &saved, &registry));
    assert_eq!(page.draft.layers, saved.profile.layers);
    page.saved.save(&directory, &page.draft).unwrap();
    assert_eq!(
        Snapshot::read(&directory, device).unwrap().profile,
        page.draft
    );
    // 同样默认输出 Xbox 360 的通用输入可单独绑定背键，切回 Xbox 时配置不变。
    let standard = &padnorm_core::mapping::gamepad::models::STANDARD_GAMEPAD;
    let generic = default_snapshot(&directory, standard);
    let mut generic_page = Page::new(&generic, Output::new(|_| {}));
    generic_page.set_capabilities(device.input_capabilities());
    drop(generic_page.update(bind(paddle, south), &generic, &registry));
    assert!(!generic_page.dirty());
    generic_page.set_capabilities(standard.input_capabilities());
    drop(generic_page.update(bind(paddle, south), &generic, &registry));
    let saved = generic.save(&directory, &generic_page.draft).unwrap();
    assert_eq!(
        saved.profile.layers[0].binding(paddle).unwrap().target,
        south.into()
    );
    assert_eq!(saved.profile.output_kind(standard), OutputKind::Xbox360);
    // SDL 实报的布局外按键允许作为来源，不会扩大当前输出协议的目标集合。
    let extra = GamepadButton::Misc6;
    let mut live = Page::new(&saved, Output::new(|_| {}));
    live.set_capabilities(InputCapabilities::new([south, extra], [], &[]));
    drop(live.update(Message::Select(Selection::Button(extra)), &saved, &registry));
    assert_eq!(live.selected, Selection::Button(extra));
    drop(live.update(bind(south, extra), &saved, &registry));
    assert!(!live.dirty());
    drop(live.update(bind(extra, south), &saved, &registry));
    assert!(live.layer_changes().contains(&live.selected));
    let edited = saved.save(&directory, &live.draft).unwrap();
    let reloaded = Snapshot::read(&directory, standard).unwrap();
    assert_eq!(
        reloaded.profile.layers[0].binding(extra).unwrap().target,
        south.into()
    );
    live.set_capabilities(standard.input_capabilities());
    assert_ne!(live.selected, Selection::Button(extra));
    drop(live.update(bind(extra, GamepadButton::East), &edited, &registry));
    assert_eq!(live.draft, reloaded.profile);
    live.set_capabilities(InputCapabilities::new([extra], [], &[]));
    drop(live.update(Message::ResetSelected, &edited, &registry));
    assert_eq!(live.draft, saved.profile);
    assert_eq!(
        Snapshot::read(&directory, device).unwrap().profile,
        page.draft
    );
    // 通用布局没有触摸板，SDL 上报触点后可以选整板和分区。
    let click = GamepadButton::Touchpad;
    live.set_capabilities(InputCapabilities::new(
        [south, click],
        [],
        PLAYSTATION_TOUCHPADS,
    ));
    let whole = Selection::Touchpad(TouchpadId::First.region(TouchpadSide::Whole));
    drop(live.update(Message::Select(whole), &saved, &registry));
    assert_eq!(live.selected, whole);
    drop(live.update(
        Message::TouchpadSplit(TouchpadId::First, true),
        &saved,
        &registry,
    ));
    let left = TouchpadId::First.region(TouchpadSide::Left);
    assert_eq!(live.selected, Selection::Touchpad(left));
    drop(live.update(Message::Undo, &saved, &registry));
    assert_eq!(live.selected, whole);
    drop(live.update(Message::Redo, &saved, &registry));
    assert_eq!(live.selected, Selection::Touchpad(left));
    for action in TouchpadAction::ALL {
        drop(live.update(
            Message::TouchpadEnabled(left, action, true),
            &saved,
            &registry,
        ));
        assert!(
            live.draft.layers[0]
                .binding(PressSource::Touchpad(left, action))
                .is_some()
        );
    }
    // 仅支持触点时，重置区域仍保留当前不可用的按压映射。
    live.set_capabilities(InputCapabilities::new(
        [south],
        [],
        &[padnorm_core::mapping::gamepad::models::TouchpadCapability {
            fingers: 2,
            press: None,
        }],
    ));
    drop(live.update(Message::ResetSelected, &saved, &registry));
    assert!(
        live.draft.layers[0]
            .binding(PressSource::Touchpad(left, TouchpadAction::Touch))
            .is_none()
    );
    assert!(
        live.draft.layers[0]
            .binding(PressSource::Touchpad(left, TouchpadAction::Press))
            .is_some()
    );
    live.set_capabilities(standard.input_capabilities());
    drop(live.update(
        Message::TouchpadSplit(TouchpadId::First, false),
        &saved,
        &registry,
    ));
    assert!(live.draft.touchpad_split.first);
    // 同一实体触摸板在不同输出协议下新建映射，不能选中该协议不存在的目标。
    let touchpad = default_snapshot(
        &directory,
        &padnorm_core::mapping::gamepad::models::DUALSENSE,
    );
    let mut click_only = Page::new(&touchpad, Output::new(|_| {}));
    click_only.set_capabilities(InputCapabilities::new([click], [], &[]));
    assert_eq!(click_only.selected, Selection::Button(click));
    drop(click_only.update(bind(click, south), &touchpad, &registry));
    assert_eq!(
        click_only.draft.layers[0].binding(click).unwrap().target,
        south.into()
    );
    click_only.set_capabilities(touchpad.device.input_capabilities());
    assert_ne!(click_only.selected, Selection::Button(click));
    for kind in OutputKind::ALL {
        let mut page = Page::new(&touchpad, Output::new(|_| {}));
        drop(page.update(Message::OutputModel(Some(kind)), &touchpad, &registry));
        let expected = match kind {
            OutputKind::Xbox360 | OutputKind::NintendoSwitch2Pro => south,
            _ => GamepadButton::Touchpad,
        };
        for action in TouchpadAction::ALL {
            let side = TouchpadId::First.region(TouchpadSide::Whole);
            drop(page.update(
                Message::TouchpadEnabled(side, action, true),
                &touchpad,
                &registry,
            ));
            let source = PressSource::Touchpad(side, action);
            assert_eq!(
                page.draft.layers[0].binding(source).unwrap().target,
                expected.into()
            );
        }
    }
    let steam = default_snapshot(
        &directory,
        &padnorm_core::mapping::gamepad::models::STEAM_CONTROLLER,
    );
    let mut page = Page::new(&steam, Output::new(|_| {}));
    let right = TouchpadId::Second;
    let region = right.region(TouchpadSide::Left);
    drop(page.update(
        Message::Select(Selection::Touchpad(right.region(TouchpadSide::Whole))),
        &steam,
        &registry,
    ));
    for id in [right, TouchpadId::First] {
        drop(page.update(Message::TouchpadSplit(id, true), &steam, &registry));
        assert_eq!(page.selected, Selection::Touchpad(region));
    }
    for layer in 0..4 {
        drop(page.update(Message::Layer(layer), &steam, &registry));
        drop(page.update(
            Message::TouchpadEnabled(region, TouchpadAction::Touch, true),
            &steam,
            &registry,
        ));
        let draft = &page.draft.layers[layer];
        assert!(
            draft
                .binding(PressSource::Touchpad(region, TouchpadAction::Touch))
                .is_some()
        );
        assert!(
            draft
                .binding(PressSource::Touchpad(
                    TouchpadId::First.region(TouchpadSide::Left),
                    TouchpadAction::Touch
                ))
                .is_none()
        );
    }
    assert!(page.dirty());
    drop(page.update(Message::Discard, &steam, &registry));
    assert_eq!(page.draft, steam.profile);
    assert!(!page.dirty());
    assert_eq!(
        page.selected,
        Selection::Touchpad(right.region(TouchpadSide::Whole))
    );
    std::fs::remove_dir_all(directory).unwrap();
}

/// 外部先写入与草稿相同的 B 再写 C，编辑时机不能影响合并结果。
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
    let device = padnorm_core::mapping::gamepad::models::find("dualsense_edge").unwrap();
    let baseline = default_snapshot(&directory, device);
    let mut page = Page::new(&baseline, Output::new(|_| {}));

    // 用户草稿 B：South turbo（原始基线 saved 仍为 A）。
    let south = padnorm_core::mapping::GamepadButton::South;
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

    // 外部第一次改成 B，立即接纳相同内容作为合并基线，保留编辑历史。
    std::fs::write(&baseline.path, draft_b.to_yaml().unwrap()).unwrap();
    let external_b = Snapshot::read(&directory, device).unwrap();
    page.sync_baseline(&baseline, &external_b);
    assert_eq!(page.draft, draft_b);
    assert_eq!(page.saved.profile, draft_b);
    assert!(page.history.can_undo());
    assert!(!page.dirty());
    assert!(page.differences[0].selections.is_empty());

    // 从 B 继续编辑，用户把连发改回 A 的值。保存时还要保留随后写入的其他按键。
    let mut edited = page.clone();
    drop(edited.update(
        Message::Binding(south.into(), BindingEdit::Turbo(false)),
        &external_b,
        &Registry::default(),
    ));
    assert!(edited.dirty());
    assert!(!edited.conflict);
    assert!(edited.history.can_undo());

    // 外部第二次改成 C，保留 B 和撤销历史。
    let mut profile_c = draft_b.clone();
    let west = padnorm_core::mapping::GamepadButton::West;
    profile_c.layers[0].binding_mut(west).unwrap().turbo = true;
    std::fs::write(&baseline.path, profile_c.to_yaml().unwrap()).unwrap();
    let external_c = Snapshot::read(&directory, device).unwrap();
    page.sync_baseline(&external_b, &external_c);
    assert_eq!(page.draft, draft_b);
    assert_eq!(page.saved.profile, draft_b);
    assert!(page.dirty());
    assert_eq!(
        page.differences[0].selections,
        [Selection::Button(west)].into()
    );
    let registry = Registry::default();
    drop(page.update(Message::Undo, &external_c, &registry));
    assert_eq!(page.draft, baseline.profile);
    drop(page.update(Message::Redo, &external_c, &registry));
    assert_eq!(page.draft, draft_b);
    drop(page.update(
        Message::Binding(south.into(), BindingEdit::Turbo(false)),
        &external_c,
        &registry,
    ));
    assert_eq!(page.draft, edited.draft);
    assert_eq!(page.saved.profile, edited.saved.profile);
    page.saved.save(&directory, &page.draft).unwrap();
    let saved = Snapshot::read(&directory, device).unwrap();
    assert!(!saved.profile.layers[0].binding(south).unwrap().turbo);
    assert!(saved.profile.layers[0].binding(west).unwrap().turbo);
    std::fs::remove_dir_all(directory).unwrap();
}
