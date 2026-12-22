//! 共享 Catalog 回归：基线加载/后台同步/配置操作语义。

#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use iced_controls::runtime::Task;
use padnorm_core::files::catalog::Snapshot;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::gamepad::models;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::settings::Settings;

use super::Action;
use super::Catalog;
use super::Message;
use crate::ui::test_helpers::default_snapshot;

fn setup() -> (PathBuf, &'static DeviceDefinition, Snapshot) {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-ui-catalog-{}-{unique}",
        std::process::id()
    ));
    let device = models::find("dualsense_edge").unwrap();
    let snapshot = default_snapshot(&directory, device);
    (directory, device, snapshot)
}

impl Catalog {
    pub(in crate::ui) fn new_test(directory: PathBuf) -> Self {
        Self::new(directory, Arc::default(), Output::new(|_| {}))
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        self.apply(message, false, |_, _| {})
    }

    /// 当前基线代际，供跨模块测试构造与监视线程同代际的 Synced。
    pub(in crate::ui) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    pub(in crate::ui) fn profile_edit_active(&self) -> bool {
        self.profile_edit.is_some()
    }
}

/// 模拟共享监视器送达已经解析的启动基线。
fn loaded(catalog: &mut Catalog, device: &'static DeviceDefinition, snapshot: Snapshot) {
    catalog.select(Some(device));
    drop(catalog.update(Message::Synced(
        catalog.revision(),
        std::time::Instant::now(),
        Arc::new(snapshot),
    )));
}

#[test]
fn display_receives_settings_and_profiles_published_before_draining() {
    use padnorm_core::integrations::output::Event;

    let (directory, device, snapshot) = setup();
    let snapshot = Arc::new(snapshot);
    let display = crate::ui::app::Display::new();
    display.output.emit(Event::SettingsChanged);
    display.output.emit(Event::Profile {
        revision: 0,
        started: std::time::Instant::now(),
        snapshot: snapshot.clone(),
    });
    let mut events = display.screen.drain().into_iter();
    assert!(matches!(events.next(), Some(Event::SettingsChanged)));
    assert!(
        matches!(events.next(), Some(Event::Profile { snapshot: loaded, .. }) if loaded.device.id == device.id && Arc::ptr_eq(&loaded, &snapshot))
    );
    assert!(events.next().is_none());

    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn selection_uses_baselines_published_per_device() {
    let palette = crate::ui::app::theme::Palette::default();
    let (directory, device, snapshot) = setup();
    let other = models::find("dualsense").unwrap();
    let mut catalog = Catalog::new_test(directory.clone());
    assert!(catalog.snapshot(device.id).is_none());
    assert_eq!(catalog.selected(), None);

    catalog.select(Some(device));
    assert_eq!(catalog.selected(), Some(device.id));
    assert!(catalog.snapshot(device.id).is_none());
    drop(catalog.profiles(palette, device.id, false));

    loaded(&mut catalog, device, snapshot.clone());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, snapshot.path);
    // 各型号基线独立保留，切换选中不丢基线。
    let other_snapshot = default_snapshot(&directory, other);
    loaded(&mut catalog, other, other_snapshot.clone());
    assert_eq!(catalog.selected(), Some(other.id));
    assert_eq!(catalog.snapshot(device.id).unwrap().path, snapshot.path);
    assert_eq!(
        catalog.snapshot(other.id).unwrap().path,
        other_snapshot.path
    );
    catalog.select(None);
    assert_eq!(catalog.selected(), None);
    std::fs::remove_dir_all(directory).unwrap();
}

/// 跨页同步回归：不依赖映射页订阅，外部修改经 Synced 刷新 Catalog 基线，
/// 左侧配置列表直接由 Catalog 渲染。
#[test]
fn synced_refreshes_baseline_without_mapping_page() {
    let palette = crate::ui::app::theme::Palette::default();
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new_test(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());
    // 外部编辑器修改激活配置；后台 watch 经指纹比对后投递 Synced。
    let mut edited = snapshot.profile.clone();
    edited.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    std::fs::write(&snapshot.path, edited.to_yaml().unwrap()).unwrap();
    let refreshed = Snapshot::read(&directory, device).unwrap();
    drop(catalog.update(Message::Synced(
        catalog.revision(),
        std::time::Instant::now(),
        Arc::new(refreshed),
    )));
    assert_eq!(catalog.snapshot(device.id).unwrap().profile, edited);
    // 全程无映射页参与，列表元素可直接构建。
    let _enabled = catalog.profiles(palette, device.id, false);
    let _disabled = catalog.profiles(palette, device.id, true);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn failed_activation_refreshes_the_list_even_when_active_file_is_missing() {
    let (directory, device, default) = setup();
    let active = default
        .create(&directory, "B")
        .unwrap()
        .copy(&directory, "B.yaml", |_| "C".into())
        .unwrap();
    let mut catalog = Catalog::new_test(directory.clone());
    loaded(&mut catalog, device, active.clone());

    // 点击时 C 已被移走，监视通知还未到达。
    std::fs::remove_file(active.path.with_file_name("C.yaml")).unwrap();
    drop(catalog.update(Message::Activate("C.yaml".into())));
    assert!(catalog.busy());
    assert!(active.activate(&directory, "C.yaml").is_err());
    assert!(catalog.update(Message::Finished(None)).units() > 0);

    // 补读之前 B 和默认文件也被移走。保留内存映射，侧栏按空目录渲染。
    std::fs::remove_file(&active.path).unwrap();
    std::fs::remove_file(default.path).unwrap();
    loaded(&mut catalog, device, active.refresh(&directory).unwrap());
    let current = catalog.snapshot(device.id).unwrap();
    assert_eq!(current.catalog.active, "B.yaml");
    assert_eq!(current.profile, active.profile);
    assert!(current.catalog.profiles.is_empty());
    drop(catalog.profiles(crate::ui::app::theme::Palette::default(), device.id, false));
    drop(catalog.update(Message::Activate("C.yaml".into())));
    assert!(!catalog.busy());
    std::fs::remove_dir_all(directory).unwrap();
}

/// 配置操作语义回归：busy/profile_edit 守卫与写回基线语义与原映射页一致。
#[test]
fn profile_operations_keep_busy_guards_and_baseline_semantics() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new_test(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());

    // 折叠时也能通过加号新建，自动展开名称编辑器。
    drop(catalog.update(Message::ToggleProfiles));
    assert!(!catalog.profile_section.is_expanded());
    drop(catalog.update(Message::NewProfile));
    assert!(catalog.profile_section.is_expanded());
    assert!(catalog.profile_edit_active());
    drop(catalog.update(Message::ProfileName("   ".into())));
    drop(catalog.update(Message::SubmitProfileName));
    assert!(!catalog.busy());
    drop(catalog.update(Message::ProfileName("精准瞄准".into())));
    drop(catalog.update(Message::SubmitProfileName));
    assert!(catalog.busy());
    // 忙期间其他配置操作被忽略。
    drop(catalog.update(Message::Activate("default.yaml".into())));
    assert!(catalog.busy());
    let created = snapshot.create(&directory, "精准瞄准").unwrap();
    drop(catalog.update(Message::Finished(Some(Arc::new(created.clone())))));
    assert!(!catalog.busy());
    assert!(!catalog.profile_edit_active());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, created.path);

    // 激活：已是激活项不重复写入；切换后置忙，忙期间拒绝其他操作。
    drop(catalog.update(Message::Activate("精准瞄准.yaml".into())));
    assert!(!catalog.busy());
    drop(catalog.update(Message::Activate("default.yaml".into())));
    assert!(catalog.busy());
    assert!(catalog.locks_mapping());
    drop(catalog.update(Message::ProfileAction("精准瞄准.yaml".into(), Action::Copy)));
    assert!(catalog.busy());
    let activated = created.activate(&directory, "default.yaml").unwrap();
    drop(catalog.update(Message::Finished(Some(Arc::new(activated.clone())))));
    assert!(!catalog.busy());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, activated.path);

    // 未登记配置的操作被忽略；删除失败保留基线。
    drop(catalog.update(Message::ProfileAction("未登记.yaml".into(), Action::Delete)));
    assert!(!catalog.busy());
    drop(catalog.update(Message::ProfileAction(
        "精准瞄准.yaml".into(),
        Action::Delete,
    )));
    assert!(catalog.busy());
    drop(catalog.update(Message::Finished(None)));
    assert!(!catalog.busy());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, activated.path);

    // 导入：取消和失败不改变基线，成功写回基线。
    drop(catalog.update(Message::ImportProfile));
    assert!(catalog.busy());
    drop(catalog.update(Message::Finished(None)));
    assert!(!catalog.busy());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, activated.path);
    let imported = activated.import(&directory, &activated.path).unwrap();
    drop(catalog.update(Message::ImportProfile));
    drop(catalog.update(Message::Finished(Some(Arc::new(imported.clone())))));
    assert!(!catalog.busy());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, imported.path);

    // 导出完成后释放操作状态并保留当前基线。
    drop(catalog.update(Message::ProfileAction(
        "精准瞄准.yaml".into(),
        Action::Export,
    )));
    assert!(catalog.busy());
    drop(catalog.update(Message::Finished(None)));
    assert!(!catalog.busy());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, imported.path);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "需要 GPU 的配置拖动事件回归"]
fn profile_drag_previews_order_before_release_and_keeps_it_while_saving() {
    use iced_controls::interaction::Event;
    use iced_controls::interaction::Shell;
    use iced_controls::interaction::clipboard;
    use iced_controls::interaction::mouse;
    use iced_controls::layout::Point;
    use iced_controls::layout::Rectangle;
    use iced_controls::layout::Size;
    use iced_controls::render::Renderer;
    use iced_controls::render::layout;
    use iced_controls::render::renderer::Headless;
    use iced_controls::render::widget;
    use iced_controls::render::widget::Tree;

    let (directory, device, snapshot) = setup();
    let snapshot = snapshot
        .create(&directory, "A")
        .unwrap()
        .create(&directory, "B")
        .unwrap();
    let mut catalog = Catalog::new_test(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());
    let palette = crate::ui::app::theme::Palette::default();
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let renderer = runtime
        .block_on(<Renderer as Headless>::new(
            crate::ui::app::theme::Palette::default().font(),
            crate::ui::app::theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let size = Size::new(240.0, 320.0);
    let limits = layout::Limits::new(Size::ZERO, size);
    let viewport = Rectangle::with_size(size);
    let mut view = catalog.profiles(palette, device.id, false);
    let mut tree = Tree::new(&view);
    let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let entry = |node: &layout::Node, index| {
        let body = layout::Layout::new(node).child(1).child(0);
        let row = body.child(0).child(index);
        let menu = row.child(0).child(1).bounds();
        assert_eq!(row.bounds().height, 32.0);
        assert_eq!(menu.size(), Size::new(24.0, 24.0));
        assert_eq!(menu.center_y(), row.bounds().center_y());
        assert_eq!(menu.center_x(), size.width - 16.0);
        row.bounds().center()
    };
    let default = entry(&node, 0);
    let first = entry(&node, 1);
    let second = entry(&node, 2);
    #[derive(Default)]
    struct ProfilePositions([f32; 2]);

    impl widget::Operation for ProfilePositions {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
            operate(self);
        }

        fn text(&mut self, _: Option<&widget::Id>, bounds: Rectangle, text: &str) {
            match text {
                "A" => self.0[0] = bounds.center_y(),
                "B" => self.0[1] = bounds.center_y(),
                _ => {}
            }
        }
    }
    let mut send = |event, point| {
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        view.as_widget_mut().update(
            &mut tree,
            &event,
            layout::Layout::new(&node),
            mouse::Cursor::Available(point),
            &renderer,
            &mut clipboard::Null,
            &mut shell,
            &viewport,
        );
        assert!(!shell.is_layout_invalid());
        let mut positions = ProfilePositions::default();
        view.as_widget_mut().operate(
            &mut tree,
            layout::Layout::new(&node),
            &renderer,
            &mut positions,
        );
        (messages, positions.0)
    };
    let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let release = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
    let moved = |position| Event::Mouse(mouse::Event::CursorMoved { position });
    assert!(send(press.clone(), first).0.is_empty());
    assert!(
        matches!(send(release.clone(), first).0.as_slice(), [Message::Activate(name)] if name == "A.yaml")
    );
    for (source, target, destination) in [
        (default, second, second),
        (first, Point::new(first.x + 8.0, first.y), first),
        // 按下配置名称后移到右侧菜单再松开，不能顺带激活配置。
        (first, first, Point::new(size.width - 16.0, first.y)),
    ] {
        assert!(send(press.clone(), source).0.is_empty());
        assert!(send(moved(target), target).0.is_empty());
        assert!(send(release.clone(), destination).0.is_empty());
    }
    assert!(send(press, second).0.is_empty());
    assert!(send(moved(default), default).0.is_empty());
    std::thread::sleep(std::time::Duration::from_millis(180));
    let (messages, positions) = send(
        Event::Window(iced_controls::runtime::window::Event::RedrawRequested(
            std::time::Instant::now(),
        )),
        default,
    );
    assert!(messages.is_empty());
    assert!(positions[1] < positions[0]);
    let settings_path = directory.join("settings.yaml");
    let before: Settings =
        serde_saphyr::from_str(&fs_kit::read_text(&settings_path).unwrap()).unwrap();
    assert_eq!(
        before.devices[device.id].profiles,
        ["default.yaml", "A.yaml", "B.yaml"]
    );

    let (messages, positions) = send(release, default);
    assert!(positions[1] < positions[0]);
    let [message @ Message::MoveProfile(id, source, target)] = messages.as_slice() else {
        panic!("松手应提交配置排序：{messages:?}");
    };
    assert_eq!(
        (*id, source.as_str(), target.as_str()),
        (device.id, "B.yaml", "A.yaml")
    );
    drop(view);

    drop(catalog.update(message.clone()));
    assert!(catalog.busy());
    let mut saving = catalog.profiles(palette, device.id, false);
    tree.diff(&saving);
    let pending = saving.as_widget_mut().layout(&mut tree, &renderer, &limits);
    assert_eq!(entry(&pending, 2), first);
    drop(saving);
    let saved = snapshot.move_profile(&directory, source, target).unwrap();
    drop(catalog.update(Message::Finished(Some(Arc::new(saved)))));
    let mut view = catalog.profiles(palette, device.id, false);
    tree.diff(&view);
    let end = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    assert_eq!(entry(&end, 0), default);
    assert_eq!(entry(&end, 1), first);
    std::fs::remove_dir_all(directory).unwrap();
}

/// 改名编辑回归：default 受保护；编辑占用时拒绝新建；提交走写回，取消即退出。
#[test]
fn rename_edit_keeps_default_protection_and_cancel_semantics() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new_test(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());
    let created = snapshot.create(&directory, "精准瞄准").unwrap();
    drop(catalog.update(Message::Finished(Some(Arc::new(created.clone())))));

    drop(catalog.update(Message::ProfileAction(
        "default.yaml".into(),
        Action::Rename,
    )));
    assert!(!catalog.profile_edit_active());
    drop(catalog.update(Message::ProfileAction(
        "精准瞄准.yaml".into(),
        Action::Rename,
    )));
    assert!(catalog.profile_edit_active());
    assert_eq!(
        catalog.profile_edit.as_ref().unwrap().original.as_deref(),
        Some("精准瞄准.yaml")
    );
    // 编辑占用时新建被忽略，不会顶掉改名编辑。
    drop(catalog.update(Message::NewProfile));
    assert_eq!(
        catalog.profile_edit.as_ref().unwrap().original.as_deref(),
        Some("精准瞄准.yaml")
    );
    drop(catalog.update(Message::CancelProfile));
    assert!(!catalog.profile_edit_active());

    // 重新进入改名并提交：置忙后由 Finished 写回基线并退出编辑。
    drop(catalog.update(Message::ProfileAction(
        "精准瞄准.yaml".into(),
        Action::Rename,
    )));
    drop(catalog.update(Message::ProfileName("副本改名".into())));
    drop(catalog.update(Message::SubmitProfileName));
    assert!(catalog.busy());
    let renamed = created
        .rename(&directory, "精准瞄准.yaml", "副本改名")
        .unwrap();
    drop(catalog.update(Message::Finished(Some(Arc::new(renamed.clone())))));
    assert!(!catalog.busy());
    assert!(!catalog.profile_edit_active());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, renamed.path);
    std::fs::remove_dir_all(directory).unwrap();
}

/// 名称编辑归属发起设备；切换设备必须取消编辑，避免提交到错误设备或残留禁用态。
#[test]
fn switching_device_cancels_profile_name_edit() {
    let (directory, device, snapshot) = setup();
    let other = models::find("dualsense").unwrap();
    let mut catalog = Catalog::new_test(directory.clone());
    loaded(&mut catalog, device, snapshot);
    drop(catalog.update(Message::NewProfile));
    assert!(catalog.profile_edit_active());
    catalog.select(Some(other));
    assert!(!catalog.profile_edit_active());
    std::fs::remove_dir_all(directory).unwrap();
}

/// 配置操作在途（Catalog.busy）时映射编辑被禁、草稿保持干净，避免激活/导入被误判外部冲突。
#[test]
fn exclusive_operations_lock_edits_but_reordering_only_blocks_saves() {
    use crate::ui::pages::mapping;
    use crate::ui::pages::mapping::BindingEdit;
    use crate::ui::pages::mapping::workspace;
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new_test(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());
    let mut workspace = workspace::Workspace::new(Output::new(|_| {}));
    workspace.select(Some((device, device.input_capabilities())), &mut catalog);
    assert!(!workspace.dirty(device.id));

    let edit = workspace::Message::ForDevice(
        device.id,
        mapping::Message::Binding(
            padnorm_core::mapping::GamepadButton::South.into(),
            BindingEdit::Turbo(true),
        ),
    );
    // 置忙：编辑被禁，草稿不变。
    let registry = padnorm_core::plugins::Registry::default();
    catalog.operation = crate::ui::app::task::Operation::Running(super::OperationKind::Exclusive);
    drop(workspace.update(edit.clone(), &mut catalog, &registry));
    assert!(!workspace.dirty(device.id));
    // 排序只占用写入槽位，映射界面可以继续编辑草稿。
    catalog.operation =
        crate::ui::app::task::Operation::Running(super::OperationKind::Reorder(device.id));
    assert!(!catalog.locks_mapping());
    drop(workspace.update(edit, &mut catalog, &registry));
    assert!(workspace.dirty(device.id));
    let save = workspace::Message::Save(device.id);
    let blocked = workspace.update(save.clone(), &mut catalog, &registry);
    assert_eq!(blocked.units(), 0);
    catalog.operation.finish();

    // 映射保存也占用同一生命周期，切换型号后仍守住配置操作与监视结果。
    let initial_revision = catalog.revision();
    assert!(workspace.update(save, &mut catalog, &registry).units() > 0);
    assert!(catalog.busy());
    assert!(catalog.revision() > initial_revision);
    catalog.select(models::find("dualsense"));
    drop(catalog.update(Message::Synced(
        catalog.revision(),
        std::time::Instant::now(),
        Arc::new(snapshot),
    )));
    assert!(catalog.pending.contains(device.id));
    let completion = workspace.update(
        workspace::Message::Catalog(Message::Finished(None)),
        &mut catalog,
        &registry,
    );
    assert!(completion.units() > 0);
    assert!(!catalog.busy());
    assert!(workspace.dirty(device.id));
    std::fs::remove_dir_all(directory).unwrap();
}

/// Select 首载在途时 Synced 先送达更新基线，随后到达的旧 Loaded 不得覆盖较新快照。
/// P1：监视在写盘前读到的旧快照，晚于配置操作完成的 Finished 送达时不得回退基线。
/// 代际在操作发起与完成各递增一次，读盘早于写盘的快照代际必然落后，须丢弃。
#[test]
fn stale_synced_after_written_does_not_revert_baseline() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new_test(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());

    // 发起新建：置忙并递增代际；此刻监视读盘（仍是 default）拿到的代际即 read_rev。
    drop(catalog.update(Message::NewProfile));
    drop(catalog.update(Message::ProfileName("新建".into())));
    drop(catalog.update(Message::SubmitProfileName));
    assert!(catalog.busy());
    let read_rev = catalog.revision();

    // 操作完成：Finished 写回新基线并再次递增代际。
    let created = snapshot.create(&directory, "新建").unwrap();
    drop(catalog.update(Message::Finished(Some(Arc::new(created.clone())))));
    assert_eq!(catalog.snapshot(device.id).unwrap().path, created.path);

    // 晚到的旧 Synced（default 基线、写盘前代际）不得把基线回退到 default。
    drop(catalog.update(Message::Synced(
        read_rev,
        std::time::Instant::now(),
        Arc::new(snapshot),
    )));
    assert_eq!(catalog.snapshot(device.id).unwrap().path, created.path);
    std::fs::remove_dir_all(directory).unwrap();
}

/// busy（如导入/导出文件对话框）期间的外部修改不得永久丢失：操作完成后重读磁盘，
/// 外部修改以当前代际送达并进入基线。
#[test]
fn external_change_during_busy_applied_after_resync() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new_test(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());

    // 发起新建置忙，模拟文件对话框的长 busy 窗口；先算好操作结果（此刻磁盘未变）。
    drop(catalog.update(Message::NewProfile));
    drop(catalog.update(Message::ProfileName("新建".into())));
    drop(catalog.update(Message::SubmitProfileName));
    assert!(catalog.busy());
    let created = snapshot.create(&directory, "新建").unwrap();

    // busy 期间外部编辑器改了激活配置：Synced 到达但不应用，记入 pending。
    let mut external = created.profile.clone();
    external.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .turbo = true;
    std::fs::write(&created.path, external.to_yaml().unwrap()).unwrap();
    let refreshed = Snapshot::read(&directory, device).unwrap();
    drop(catalog.update(Message::Synced(
        catalog.revision(),
        std::time::Instant::now(),
        Arc::new(refreshed.clone()),
    )));
    assert_eq!(
        catalog.snapshot(device.id).unwrap().profile,
        snapshot.profile
    );
    assert!(catalog.pending.contains(device.id));

    // 操作完成：Finished 写回其结果并调度重读；重读结果以当前代际送达，外部修改落地。
    let task = catalog.update(Message::Finished(Some(Arc::new(created))));
    assert!(catalog.pending.is_empty());
    assert!(task.units() > 0);
    drop(catalog.update(Message::Synced(
        catalog.revision(),
        std::time::Instant::now(),
        Arc::new(refreshed),
    )));
    assert_eq!(catalog.snapshot(device.id).unwrap().profile, external);
    std::fs::remove_dir_all(directory).unwrap();
}

/// P1：flush_pending 的重读在途时新操作已发起并完成（代际推进），迟到的重读结果
/// 代际落后且非 busy——不得静默丢弃（pending 已取空、监视指纹已推进不再重发），
/// 须重新调度补同步，否则外部修改无自愈地丢失。
#[test]
fn stale_resync_overtaken_by_completed_operation_reschedules() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new_test(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());
    let created = snapshot.create(&directory, "副本").unwrap();
    drop(catalog.update(Message::Finished(Some(Arc::new(created.clone())))));

    // op1 激活置忙，busy 期间外部 Synced 记入 pending；完成后 flush 取空 pending
    // 并调度重读，记下该重读结果将携带的代际。
    drop(catalog.update(Message::Activate("default.yaml".into())));
    drop(catalog.update(Message::Synced(
        catalog.revision(),
        std::time::Instant::now(),
        Arc::new(snapshot.clone()),
    )));
    assert!(catalog.pending.contains(device.id));
    let activated = created.activate(&directory, "default.yaml").unwrap();
    drop(catalog.update(Message::Finished(Some(Arc::new(activated.clone())))));
    let resync_rev = catalog.revision();
    assert!(catalog.pending.is_empty());

    // 重读在途时 op2 发起并完成，代际推进到重读代际之后（模拟手速快于异步重读）。
    drop(catalog.update(Message::Activate("副本.yaml".into())));
    let reactivated = activated.activate(&directory, "副本.yaml").unwrap();
    drop(catalog.update(Message::Finished(Some(Arc::new(reactivated)))));
    assert!(catalog.revision() > resync_rev);
    assert!(!catalog.busy());

    // 迟到的重读结果（代际落后、非 busy）：须重新调度补同步而非静默丢弃。
    let task = catalog.update(Message::Synced(
        resync_rev,
        std::time::Instant::now(),
        Arc::new(snapshot),
    ));
    assert!(task.units() > 0);
    std::fs::remove_dir_all(directory).unwrap();
}
