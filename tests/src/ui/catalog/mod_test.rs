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

/// 模拟启动加载：select 置选中，Select 消息发起加载，再投递 Loaded 结果。
/// 修订号取发起加载后的 catalog.revision（契约B的过期加载守卫）。
fn loaded(catalog: &mut Catalog, device: &'static DeviceDefinition, snapshot: Snapshot) {
    drop(catalog.select(Some(device)));
    drop(catalog.update(Message::Select(device.id)));
    drop(catalog.update(Message::Loaded(
        device.id,
        catalog.revision,
        Ok(Box::new(snapshot)),
    )));
}

#[test]
fn select_and_loaded_publish_baselines_and_errors_per_device() {
    let (directory, device, snapshot) = setup();
    let other = models::find("dualsense_5").unwrap();
    let mut catalog = Catalog::new(directory.clone());
    assert!(catalog.snapshot(device.id).is_none());
    assert_eq!(catalog.selected(), None);

    drop(catalog.select(Some(device)));
    assert_eq!(catalog.selected(), Some(device.id));
    drop(catalog.update(Message::Select(device.id)));
    assert!(catalog.loading.contains(device.id));
    // 加载失败只展示错误，不产出基线。
    drop(catalog.update(Message::Loaded(
        device.id,
        catalog.revision,
        Err("配置损坏".into()),
    )));
    assert_eq!(catalog.error.as_deref(), Some("配置损坏"));
    assert!(catalog.snapshot(device.id).is_none());
    assert!(catalog.loading.is_empty());
    // 无快照时配置列表仍须渲染加载错误（而非隐藏错误返回空元素）。
    drop(catalog.profiles(device.id, false, false));

    loaded(&mut catalog, device, snapshot.clone());
    assert!(catalog.error.is_none());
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
    drop(catalog.update(Message::Synced(device.id, Box::new(refreshed))));
    assert_eq!(catalog.snapshot(device.id).unwrap().profile, edited);
    // 全程无映射页参与，列表元素可直接构建。
    let _enabled = catalog.profiles(device.id, true, false);
    let _disabled = catalog.profiles(device.id, false, true);
    std::fs::remove_dir_all(directory).unwrap();
}

/// 配置操作语义回归：busy/profile_edit 守卫与写回基线语义与原映射页一致。
#[test]
fn profile_operations_keep_busy_guards_and_baseline_semantics() {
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
    assert!(catalog.error.is_none());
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

    // 未登记配置的操作被忽略；删除失败保留基线并报错误。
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
    assert_eq!(catalog.error.as_deref(), Some("删除失败"));
    assert_eq!(catalog.snapshot(device.id).unwrap().path, activated.path);

    // 导入：取消不清错误；失败报错误；成功写回基线并清错误。
    drop(catalog.update(Message::ImportProfile));
    assert!(catalog.busy());
    drop(catalog.update(Message::Imported(Ok(None))));
    assert!(!catalog.busy());
    assert_eq!(catalog.error.as_deref(), Some("删除失败"));
    drop(catalog.update(Message::ImportProfile));
    drop(catalog.update(Message::Imported(Err("导入失败".into()))));
    assert!(!catalog.busy());
    assert_eq!(catalog.error.as_deref(), Some("导入失败"));
    let imported = activated.import(&directory, &activated.path).unwrap();
    drop(catalog.update(Message::ImportProfile));
    drop(catalog.update(Message::Imported(Ok(Some(Box::new(imported.clone()))))));
    assert!(!catalog.busy());
    assert!(catalog.error.is_none());
    assert_eq!(catalog.snapshot(device.id).unwrap().path, imported.path);

    // 导出：失败报错误，成功与取消均按原语义处理。
    drop(catalog.update(Message::Exported(Err("导出失败".into()))));
    assert_eq!(catalog.error.as_deref(), Some("导出失败"));
    drop(catalog.update(Message::Exported(Ok(Some(())))));
    assert!(catalog.error.is_none());
    drop(catalog.update(Message::Exported(Ok(None))));
    assert!(catalog.error.is_none());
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
    drop(catalog.update(Message::Synced(device.id, Box::new(newer.clone()))));
    assert!(!catalog.loading.contains(device.id));
    assert_eq!(catalog.snapshot(device.id).unwrap().profile, newer.profile);

    // 旧 Loaded（首载结果）到达：不得覆盖较新 Synced 基线。
    drop(catalog.update(Message::Loaded(
        device.id,
        catalog.revision,
        Ok(Box::new(snapshot)),
    )));
    assert_eq!(catalog.snapshot(device.id).unwrap().profile, newer.profile);
    std::fs::remove_dir_all(directory).unwrap();
}

/// Synced 仅首载恢复清错：已有基线时的操作错误（如回滚失败）不被外部事件清掉。
#[test]
fn synced_preserves_operation_error_but_clears_first_load_error() {
    let (directory, device, snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
    loaded(&mut catalog, device, snapshot.clone());
    // 操作错误（已有基线）：Synced 不得清掉。
    catalog.error = Some("改名回滚失败".into());
    drop(catalog.update(Message::Synced(device.id, Box::new(snapshot.clone()))));
    assert_eq!(catalog.error.as_deref(), Some("改名回滚失败"));

    // 首载错误（新设备无快照）：Synced 恢复时清错。
    let other = models::find("dualsense_5").unwrap();
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    load_active(&directory, &settings, other).unwrap();
    let other_snapshot = Snapshot::read(&directory, other).unwrap();
    drop(catalog.select(Some(other)));
    catalog.error = Some("加载失败".into());
    assert!(catalog.snapshot(other.id).is_none());
    drop(catalog.update(Message::Synced(other.id, Box::new(other_snapshot))));
    assert!(catalog.error.is_none());
    std::fs::remove_dir_all(directory).unwrap();
}

/// 首载失败设置错误并安排低频重试，避免瞬时读失败永久卡在加载中。
#[test]
fn loaded_failure_sets_error_and_schedules_retry() {
    let (directory, device, _snapshot) = setup();
    let mut catalog = Catalog::new(directory.clone());
    drop(catalog.select(Some(device)));
    drop(catalog.update(Message::Select(device.id)));
    let task = catalog.update(Message::Loaded(
        device.id,
        catalog.revision,
        Err("独占锁定".into()),
    ));
    assert_eq!(catalog.error.as_deref(), Some("独占锁定"));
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
            catalog.revision,
            Err("损坏".into()),
        )));
        assert_eq!(
            catalog.retry_delay,
            std::time::Duration::from_secs(expected)
        );
    }
    // 成功建立基线后重置退避。
    drop(catalog.update(Message::Synced(device.id, Box::new(snapshot))));
    assert_eq!(catalog.retry_delay, std::time::Duration::from_secs(1));
    std::fs::remove_dir_all(directory).unwrap();
}
