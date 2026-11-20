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

#[test]
fn add_and_import_keep_editor_and_snapshot_state_consistent() {
    use button_mapping::{Message, Page};
    let directory = std::env::temp_dir().join(format!(
        "padnorm-add-import-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let device = crate::mapping::gamepad::device::models::DEVICES[0];
    let settings = crate::settings::Settings::load_at(&directory.join("settings.yaml")).unwrap();
    crate::settings::catalog::load_active(&directory, &settings, device).unwrap();
    let snapshot = Snapshot::read(&directory, device).unwrap();
    let mut page = Page::new(directory.clone(), snapshot.clone());

    drop(page.update(Message::NewProfile));
    assert!(page.profile_edit.as_ref().unwrap().original.is_none());
    drop(page.update(Message::ImportProfile));
    assert!(!page.busy);
    drop(page.update(Message::CancelProfile));

    page.busy = true;
    page.error = Some("之前的错误".into());
    drop(page.update(Message::Imported(Ok(None))));
    assert!(!page.busy);
    assert_eq!(page.error.as_deref(), Some("之前的错误"));
    assert_eq!(page.saved.path, snapshot.path);
    page.busy = true;
    drop(page.update(Message::Imported(Err("导入失败".into()))));
    assert!(!page.busy);
    assert_eq!(page.error.as_deref(), Some("导入失败"));
    assert_eq!(page.saved.path, snapshot.path);

    let imported = snapshot.import(&directory, &snapshot.path).unwrap();
    page.busy = true;
    drop(page.update(Message::Imported(Ok(Some(Box::new(imported.clone()))))));
    assert!(!page.busy);
    assert_eq!(page.saved.path, imported.path);
    assert_eq!(page.draft, imported.profile);
    assert!(page.error.is_none());
    std::fs::remove_dir_all(directory).unwrap();
}
