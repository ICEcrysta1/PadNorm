//! 共享 Catalog 回归：基线加载/后台同步/配置操作语义。

use super::{Catalog, Message, profile_menu};
use crate::mapping::GamepadButton;
use crate::mapping::gamepad::device::models::{self, DeviceDefinition};
use crate::settings::Settings;
use crate::settings::catalog::{Snapshot, load_active};
use std::path::PathBuf;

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
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    load_active(&directory, &settings, device).unwrap();
    let snapshot = Snapshot::read(&directory, device).unwrap();
    (directory, device, snapshot)
}

/// 读当前基线代际（revision 为与监视线程共享的原子计数器）。
fn revision(catalog: &Catalog) -> u64 {
    catalog.revision.load(std::sync::atomic::Ordering::Relaxed)
}

/// 模拟启动加载：select 置选中，Select 消息发起加载，再投递 Loaded 结果。
/// 修订号取发起加载后的 catalog.revision（契约B的过期加载守卫）。
fn loaded(catalog: &mut Catalog, device: &'static DeviceDefinition, snapshot: Snapshot) {
    drop(catalog.select(Some(device)));
    drop(catalog.update(Message::Select(device.id)));
    drop(catalog.update(Message::Loaded(
        device.id,
        revision(catalog),
        Ok(Box::new(snapshot)),
    )));
}

/// 报错已迁至 messages 原生通道：取走队列并断言含指定文案的通知。
fn assert_error(message: &str) {
    let batch = crate::messages::drain();
    assert!(
        batch.iter().any(|item| item.message == message),
        "期望报错 {message}，实际 {batch:?}"
    );
}

#[tokio::test]
async fn subscription_publishes_settings_from_its_first_read() {
    use iced::{
        advanced::subscription::into_recipes,
        futures::{StreamExt, stream},
    };
    use std::time::Duration;

    let (directory, _, snapshot) = setup();
    let mut external = snapshot.settings;
    external.language = if external.language == crate::settings::Language::De {
        crate::settings::Language::En
    } else {
        crate::settings::Language::De
    };
    external.debug = !external.debug;
    std::fs::write(
        directory.join("settings.yaml"),
        serde_saphyr::to_string(&external).unwrap(),
    )
    .unwrap();
    let catalog = Catalog::new(directory.clone());
    let recipe = into_recipes(catalog.subscription()).pop().unwrap();
    let mut updates = recipe.stream(Box::pin(stream::empty()));
    let message = tokio::time::timeout(Duration::from_secs(3), updates.next())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(message, Message::SettingsChanged(settings) if *settings == external));

    drop(updates);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn select_and_loaded_publish_baselines_and_errors_per_device() {
    let _guard = crate::messages::serial_guard();
    let (directory, device, snapshot) = setup();
    let other = models::find("dualsense_5").unwrap();
    let mut catalog = Catalog::new(directory.clone());
    assert!(catalog.snapshot(device.id).is_none());
    assert_eq!(catalog.selected(), None);

    drop(catalog.select(Some(device)));
    assert_eq!(catalog.selected(), Some(device.id));
    drop(catalog.update(Message::Select(device.id)));
    assert!(catalog.loading.contains(device.id));
    // 加载失败经 messages 报错，不产出基线。
    drop(catalog.update(Message::Loaded(
        device.id,
        revision(&catalog),
        Err("配置损坏".into()),
    )));
    assert_error("配置损坏");
    assert!(catalog.snapshot(device.id).is_none());
    assert!(catalog.loading.is_empty());
    // 无快照时配置列表返回空元素（错误经原生弹窗，不再内联）。
    drop(catalog.profiles(device.id, false, false));

    loaded(&mut catalog, device, snapshot.clone());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, snapshot.path);
    // 各型号基线独立保留，切换选中不丢基线。
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    load_active(&directory, &settings, other).unwrap();
    let other_snapshot = Snapshot::read(&directory, other).unwrap();
    loaded(&mut catalog, other, other_snapshot.clone());
    assert_eq!(catalog.selected(), Some(other.id));
    assert_eq!(catalog.snapshot(device.id).unwrap().path, snapshot.path);
    assert_eq!(
        catalog.snapshot(other.id).unwrap().path,
        other_snapshot.path
    );
    drop(catalog.select(None));
    assert_eq!(catalog.selected(), None);
    std::fs::remove_dir_all(directory).unwrap();
}

/// 跨页同步回归：不依赖映射页订阅，外部修改经 Synced 刷新 Catalog 基线，
/// 左侧配置列表直接由 Catalog 渲染。
#[test]
fn synced_refreshes_baseline_without_mapping_page() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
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
        device.id,
        revision(&catalog),
        std::time::Instant::now(),
        Box::new(refreshed),
    )));
    assert_eq!(catalog.snapshot(device.id).unwrap().profile, edited);
    // 全程无映射页参与，列表元素可直接构建。
    let _enabled = catalog.profiles(device.id, true, false);
    let _disabled = catalog.profiles(device.id, false, true);
    std::fs::remove_dir_all(directory).unwrap();
}

/// 配置操作语义回归：busy/profile_edit 守卫与写回基线语义与原映射页一致。
#[test]
fn profile_operations_keep_busy_guards_and_baseline_semantics() {
    let _guard = crate::messages::serial_guard();
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());

    // 新建：空名不触发写入；命名提交后置忙。
    drop(catalog.update(Message::NewProfile));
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
    drop(catalog.update(Message::Written(Ok(Box::new(created.clone())))));
    assert!(!catalog.busy());
    assert!(!catalog.profile_edit_active());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, created.path);

    // 激活：已是激活项不重复写入；切换后置忙，忙期间拒绝其他操作。
    drop(catalog.update(Message::Activate("精准瞄准.yaml".into())));
    assert!(!catalog.busy());
    drop(catalog.update(Message::Activate("default.yaml".into())));
    assert!(catalog.busy());
    drop(catalog.update(Message::ProfileAction(
        "精准瞄准.yaml".into(),
        profile_menu::Action::Copy,
    )));
    assert!(catalog.busy());
    let activated = created.activate(&directory, "default.yaml").unwrap();
    drop(catalog.update(Message::Written(Ok(Box::new(activated.clone())))));
    assert!(!catalog.busy());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, activated.path);

    // 未登记配置的操作被忽略；删除失败保留基线。
    drop(catalog.update(Message::ProfileAction(
        "未登记.yaml".into(),
        profile_menu::Action::Delete,
    )));
    assert!(!catalog.busy());
    drop(catalog.update(Message::ProfileAction(
        "精准瞄准.yaml".into(),
        profile_menu::Action::Delete,
    )));
    assert!(catalog.busy());
    drop(catalog.update(Message::Written(Err("删除失败".into()))));
    assert!(!catalog.busy());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, activated.path);

    // 导入：取消和失败不改变基线，成功写回基线。
    drop(catalog.update(Message::ImportProfile));
    assert!(catalog.busy());
    drop(catalog.update(Message::Imported(Ok(None))));
    assert!(!catalog.busy());
    drop(catalog.update(Message::ImportProfile));
    drop(catalog.update(Message::Imported(Err("导入失败".into()))));
    assert!(!catalog.busy());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, activated.path);
    let imported = activated.import(&directory, &activated.path).unwrap();
    drop(catalog.update(Message::ImportProfile));
    drop(catalog.update(Message::Imported(Ok(Some(Box::new(imported.clone()))))));
    assert!(!catalog.busy());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, imported.path);

    // 导出完成后释放操作状态并保留当前基线。
    drop(catalog.update(Message::ProfileAction(
        "精准瞄准.yaml".into(),
        profile_menu::Action::Export,
    )));
    assert!(catalog.busy());
    drop(catalog.update(Message::Exported));
    assert!(!catalog.busy());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, imported.path);
    std::fs::remove_dir_all(directory).unwrap();
}

/// 改名编辑回归：default 受保护；编辑占用时拒绝新建；提交走写回，取消即退出。
#[test]
fn rename_edit_keeps_default_protection_and_cancel_semantics() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());
    let created = snapshot.create(&directory, "精准瞄准").unwrap();
    drop(catalog.update(Message::Written(Ok(Box::new(created.clone())))));

    drop(catalog.update(Message::ProfileAction(
        "default.yaml".into(),
        profile_menu::Action::Rename,
    )));
    assert!(!catalog.profile_edit_active());
    drop(catalog.update(Message::ProfileAction(
        "精准瞄准.yaml".into(),
        profile_menu::Action::Rename,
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

    // 重新进入改名并提交：置忙后由 Written 写回基线并退出编辑。
    drop(catalog.update(Message::ProfileAction(
        "精准瞄准.yaml".into(),
        profile_menu::Action::Rename,
    )));
    drop(catalog.update(Message::ProfileName("副本改名".into())));
    drop(catalog.update(Message::SubmitProfileName));
    assert!(catalog.busy());
    let renamed = created
        .rename(&directory, "精准瞄准.yaml", "副本改名")
        .unwrap();
    drop(catalog.update(Message::Written(Ok(Box::new(renamed.clone())))));
    assert!(!catalog.busy());
    assert!(!catalog.profile_edit_active());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, renamed.path);
    std::fs::remove_dir_all(directory).unwrap();
}

/// 名称编辑归属发起设备；切换设备必须取消编辑，避免提交到错误设备或残留禁用态。
#[test]
fn switching_device_cancels_profile_name_edit() {
    let (directory, device, snapshot) = setup();
    let other = models::find("dualsense_5").unwrap();
    let mut catalog = Catalog::new(directory.clone());
    loaded(&mut catalog, device, snapshot);
    drop(catalog.update(Message::NewProfile));
    assert!(catalog.profile_edit_active());
    drop(catalog.select(Some(other)));
    assert!(!catalog.profile_edit_active());
    std::fs::remove_dir_all(directory).unwrap();
}

/// 配置操作在途（Catalog.busy）时映射编辑被禁、草稿保持干净，避免激活/导入被误判外部冲突。
#[test]
fn mapping_edits_blocked_while_catalog_busy() {
    use crate::ui::pages::button_mapping::{self, BindingEdit, workspace};
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());
    let mut workspace = workspace::Workspace::new();
    workspace.ensure_page(device.id, &snapshot, &directory);
    assert!(!workspace.dirty(device.id, &snapshot));

    let edit = workspace::Message::ButtonMapping(
        device.id,
        button_mapping::Message::Binding(BindingEdit::Turbo(true)),
    );
    // 置忙：编辑被禁，草稿不变。
    catalog.busy = true;
    drop(workspace.update(edit.clone(), &catalog));
    assert!(!workspace.dirty(device.id, &snapshot));
    // 解除忙：编辑生效。
    catalog.busy = false;
    drop(workspace.update(edit, &catalog));
    assert!(workspace.dirty(device.id, &snapshot));

    // 映射保存也占用同一生命周期，切换型号后仍守住配置操作与监视结果。
    let initial_revision = revision(&catalog);
    assert!(workspace.save(device.id, &mut catalog).units() > 0);
    assert!(catalog.busy());
    assert!(revision(&catalog) > initial_revision);
    drop(catalog.select(models::find("dualsense_5")));
    drop(catalog.update(Message::Synced(
        device.id,
        revision(&catalog),
        std::time::Instant::now(),
        Box::new(snapshot.clone()),
    )));
    assert!(catalog.pending.contains(device.id));
    drop(workspace.update(
        workspace::Message::ButtonMapping(
            device.id,
            button_mapping::Message::Saved(Err("模拟保存失败".into())),
        ),
        &catalog,
    ));
    assert!(
        catalog
            .update(Message::Written(Err("模拟保存失败".into())))
            .units()
            > 0
    );
    assert!(!catalog.busy());
    assert!(workspace.dirty(device.id, &snapshot));
    std::fs::remove_dir_all(directory).unwrap();
}

/// Select 首载在途时 Synced 先送达更新基线，随后到达的旧 Loaded 不得覆盖较新快照。
#[test]
fn synced_baseline_not_overwritten_by_stale_loaded() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
    drop(catalog.select(Some(device)));
    drop(catalog.update(Message::Select(device.id)));
    assert!(catalog.loading.contains(device.id));

    // Synced 送达更新基线并取消在途首载。
    let mut newer = snapshot.clone();
    newer.profile.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .turbo = true;
    drop(catalog.update(Message::Synced(
        device.id,
        revision(&catalog),
        std::time::Instant::now(),
        Box::new(newer.clone()),
    )));
    assert!(!catalog.loading.contains(device.id));
    assert_eq!(catalog.snapshot(device.id).unwrap().profile, newer.profile);

    // 旧 Loaded（首载结果）到达：不得覆盖较新 Synced 基线。
    drop(catalog.update(Message::Loaded(
        device.id,
        revision(&catalog),
        Ok(Box::new(snapshot)),
    )));
    assert_eq!(catalog.snapshot(device.id).unwrap().profile, newer.profile);
    std::fs::remove_dir_all(directory).unwrap();
}

/// 首载失败经 messages 报错并安排低频重试，避免瞬时读失败永久卡在加载中。
#[test]
fn loaded_failure_reports_and_schedules_retry() {
    let _guard = crate::messages::serial_guard();
    let (directory, device, _snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
    drop(catalog.select(Some(device)));
    drop(catalog.update(Message::Select(device.id)));
    let task = catalog.update(Message::Loaded(
        device.id,
        revision(&catalog),
        Err("独占锁定".into()),
    ));
    assert_error("独占锁定");
    assert!(task.units() > 0);
    std::fs::remove_dir_all(directory).unwrap();
}

/// 首载失败重试指数退避封顶，持续损坏不再每秒空转；成功或切换设备重置。
#[test]
fn loaded_failure_retry_backs_off_and_resets() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
    drop(catalog.select(Some(device)));
    assert_eq!(catalog.retry_delay, std::time::Duration::from_secs(1));
    for expected in [2u64, 4, 8] {
        drop(catalog.update(Message::Select(device.id)));
        drop(catalog.update(Message::Loaded(
            device.id,
            revision(&catalog),
            Err("损坏".into()),
        )));
        assert_eq!(
            catalog.retry_delay,
            std::time::Duration::from_secs(expected)
        );
    }
    // 成功建立基线后重置退避。
    drop(catalog.update(Message::Synced(
        device.id,
        revision(&catalog),
        std::time::Instant::now(),
        Box::new(snapshot),
    )));
    assert_eq!(catalog.retry_delay, std::time::Duration::from_secs(1));
    std::fs::remove_dir_all(directory).unwrap();
}

/// P1：监视在写盘前读到的旧快照，晚于配置操作完成的 Written 送达时不得回退基线。
/// 代际在操作发起与完成各递增一次，读盘早于写盘的快照代际必然落后，须丢弃。
#[test]
fn stale_synced_after_written_does_not_revert_baseline() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());

    // 发起新建：置忙并递增代际；此刻监视读盘（仍是 default）拿到的代际即 read_rev。
    drop(catalog.update(Message::NewProfile));
    drop(catalog.update(Message::ProfileName("新建".into())));
    drop(catalog.update(Message::SubmitProfileName));
    assert!(catalog.busy());
    let read_rev = revision(&catalog);

    // 操作完成：Written 写回新基线并再次递增代际。
    let created = snapshot.create(&directory, "新建").unwrap();
    drop(catalog.update(Message::Written(Ok(Box::new(created.clone())))));
    assert_eq!(catalog.snapshot(device.id).unwrap().path, created.path);

    // 晚到的旧 Synced（default 基线、写盘前代际）不得把基线回退到 default。
    drop(catalog.update(Message::Synced(
        device.id,
        read_rev,
        std::time::Instant::now(),
        Box::new(snapshot.clone()),
    )));
    assert_eq!(catalog.snapshot(device.id).unwrap().path, created.path);
    std::fs::remove_dir_all(directory).unwrap();
}

/// P2#1：busy 期间 Synced 不应用（基线以即将到达的 Written 为权威），但记入 pending
/// 而非永久丢弃；操作完成后清空 pending 并调度重读补同步（监视已推进指纹不会重发）。
#[test]
fn synced_during_busy_is_deferred_then_resynced() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());
    let created = snapshot.create(&directory, "副本").unwrap();
    drop(catalog.update(Message::Written(Ok(Box::new(created.clone())))));

    // 激活回 default：置忙。忙期间代际不落后的 Synced 不应用，但记入 pending。
    drop(catalog.update(Message::Activate("default.yaml".into())));
    assert!(catalog.busy());
    drop(catalog.update(Message::Synced(
        device.id,
        revision(&catalog),
        std::time::Instant::now(),
        Box::new(snapshot.clone()),
    )));
    assert_eq!(catalog.snapshot(device.id).unwrap().path, created.path);
    assert!(catalog.pending.contains(device.id));

    // Written 完成后基线更新为激活结果，pending 清空且调度了重读补同步。
    let activated = created.activate(&directory, "default.yaml").unwrap();
    let task = catalog.update(Message::Written(Ok(Box::new(activated.clone()))));
    assert_eq!(catalog.snapshot(device.id).unwrap().path, activated.path);
    assert!(catalog.pending.is_empty());
    assert!(task.units() > 0);
    std::fs::remove_dir_all(directory).unwrap();
}

/// busy（如导入/导出文件对话框）期间的外部修改不得永久丢失：操作完成后重读磁盘，
/// 外部修改以当前代际送达并进入基线。
#[test]
fn external_change_during_busy_applied_after_resync() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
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
        device.id,
        revision(&catalog),
        std::time::Instant::now(),
        Box::new(refreshed.clone()),
    )));
    assert_eq!(
        catalog.snapshot(device.id).unwrap().profile,
        snapshot.profile
    );
    assert!(catalog.pending.contains(device.id));

    // 操作完成：Written 写回其结果并调度重读；重读结果以当前代际送达，外部修改落地。
    drop(catalog.update(Message::Written(Ok(Box::new(created.clone())))));
    drop(catalog.update(Message::Synced(
        device.id,
        revision(&catalog),
        std::time::Instant::now(),
        Box::new(refreshed),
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
    let mut catalog = Catalog::new(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());
    let created = snapshot.create(&directory, "副本").unwrap();
    drop(catalog.update(Message::Written(Ok(Box::new(created.clone())))));

    // op1 激活置忙，busy 期间外部 Synced 记入 pending；完成后 flush 取空 pending
    // 并调度重读，记下该重读结果将携带的代际。
    drop(catalog.update(Message::Activate("default.yaml".into())));
    drop(catalog.update(Message::Synced(
        device.id,
        revision(&catalog),
        std::time::Instant::now(),
        Box::new(snapshot.clone()),
    )));
    assert!(catalog.pending.contains(device.id));
    let activated = created.activate(&directory, "default.yaml").unwrap();
    drop(catalog.update(Message::Written(Ok(Box::new(activated.clone())))));
    let resync_rev = revision(&catalog);
    assert!(catalog.pending.is_empty());

    // 重读在途时 op2 发起并完成，代际推进到重读代际之后（模拟手速快于异步重读）。
    drop(catalog.update(Message::Activate("副本.yaml".into())));
    let reactivated = activated.activate(&directory, "副本.yaml").unwrap();
    drop(catalog.update(Message::Written(Ok(Box::new(reactivated.clone())))));
    assert!(revision(&catalog) > resync_rev);
    assert!(!catalog.busy());

    // 迟到的重读结果（代际落后、非 busy）：须重新调度补同步而非静默丢弃。
    let task = catalog.update(Message::Synced(
        device.id,
        resync_rev,
        std::time::Instant::now(),
        Box::new(snapshot.clone()),
    ));
    assert!(task.units() > 0);
    std::fs::remove_dir_all(directory).unwrap();
}
