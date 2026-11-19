use super::*;

#[test]
fn initial_loads_keep_pending_work_errors_and_results_with_their_device() {
    let temporary_root = std::env::temp_dir().canonicalize().unwrap();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = temporary_root.join(format!("padnorm-page-{}-{unique}", std::process::id()));
    let first = crate::mapping::gamepad::device::models::DEVICES[0];
    let second = crate::mapping::gamepad::device::models::DEVICES[1];
    let mut page = Workspace::new(directory.clone());
    // 目录尚不存在；选择设备只创建任务，不在界面线程读取文件。
    drop(page.select(Some(first)));
    drop(page.select(Some(first)));
    assert_eq!(page.loading.len(), 1);
    assert!(page.error.is_none());
    assert!(page.pages.is_empty());
    drop(page.select(Some(second)));
    assert_eq!(page.loading.len(), 2);

    let settings = crate::settings::Settings::load_at(&directory.join("settings.yaml")).unwrap();
    for device in [first, second] {
        crate::settings::catalog::load_active(&directory, &settings, device).unwrap();
    }
    drop(page.update(Message::Loaded(second.id, Err("配置损坏".into()))));
    let saved = Snapshot::read(&directory, first).unwrap();
    drop(page.update(Message::Loaded(first.id, Ok(Box::new(saved)))));
    assert_eq!(page.selected, Some(second.id));
    assert_eq!(page.error.as_deref(), Some("配置损坏"));
    assert!(page.pages.contains_key(first.id));
    assert!(page.loading.is_empty());

    drop(page.select(Some(first)));
    assert!(page.loading.is_empty());
    assert!(page.error.is_none());
    drop(page.select(Some(second)));
    assert!(page.loading.contains(second.id));
    let saved = Snapshot::read(&directory, second).unwrap();
    drop(page.update(Message::Loaded(second.id, Ok(Box::new(saved)))));
    assert!(page.pages.contains_key(second.id));
    assert!(page.loading.is_empty());
    assert!(page.error.is_none());

    let cleanup = directory.canonicalize().unwrap();
    assert!(cleanup.starts_with(&temporary_root) && cleanup != temporary_root);
    std::fs::remove_dir_all(cleanup).unwrap();
}
