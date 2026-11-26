#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;
use crate::settings::Settings;

#[test]
fn lease_restoration_is_independent_of_settings_recovery() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = std::env::temp_dir().join(format!(
        "padnorm-restore-settings-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = root.join("settings.yaml");
    Settings::load_at(&path).unwrap();
    let before = Snapshot {
        whitelist: Vec::new(),
        blacklist: Vec::new(),
        active: false,
        inverse: false,
    };
    let plan = GuardianPlan {
        parent_pid: std::process::id(),
        stop_event: String::new(),
        armed_event: String::new(),
        refresh_event: String::new(),
        refreshed_event: String::new(),
        device_instance_id: "lease-device".into(),
        instance_ids: vec!["lease-device".into()],
        executable: "application".into(),
        before: before.clone(),
    };
    Settings::save_controller_state_at(&path, |state| {
        state
            .mapped
            .insert("controller".into(), plan.instance_ids.clone());
    })
    .unwrap();
    assert!(
        restore_persistence(&plan, &path, ReleaseReason::Requested)
            .unwrap()
            .is_empty()
    );
    std::fs::write(&path, "debug: [").unwrap();
    // 正常退出用主进程内存移交所有权，同时覆盖已经损坏的磁盘文件。
    let retained = preserve_mapping(&plan, &path).unwrap();
    assert_eq!(retained, plan.instance_ids);
    assert_eq!(
        Settings::current_at(&path).unwrap().controller_state.hidden,
        plan.instance_ids
    );
    assert!(Settings::parse(&std::fs::read_to_string(&path).unwrap()).is_ok());
    let content = std::fs::read_to_string(&path).unwrap();
    {
        // 禁止替换目标文件，正常释放仍须成功读取意图，不能尝试保存或修复文件。
        let _read_only = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        assert_eq!(
            restore_persistence(&plan, &path, ReleaseReason::Requested).unwrap(),
            retained
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
    }
    let settings = Settings::current_at(&path).unwrap();
    Settings::save_preferences_at(
        &path,
        &settings.repositories,
        &settings.repositories,
        crate::settings::PreferenceChanges {
            language: Some(crate::settings::Language::Ja),
            theme: Some(None),
            restore_mapping: Some(true),
        },
        &Default::default(),
        |_| Ok(()),
    )
    .unwrap();
    let latest = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        restore_persistence(&plan, &path, ReleaseReason::Requested).unwrap(),
        retained
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), latest);
    assert_eq!(
        Settings::parse(&latest).unwrap().language,
        crate::settings::Language::Ja
    );
    let current = Snapshot {
        whitelist: vec![plan.executable.clone()],
        blacklist: plan.instance_ids.clone(),
        active: true,
        inverse: false,
    };
    assert_eq!(
        restored_snapshot(&plan, current.clone(), &retained),
        current
    );
    // 崩溃后的独立监护没有主进程内存；解析失败仍按租约快照归还自己的修改。
    std::fs::write(&path, "debug: [").unwrap();
    let persistence = restore_persistence(&plan, &path, ReleaseReason::ParentExited);
    assert!(persistence.is_err());
    assert_eq!(
        restored_snapshot(&plan, current.clone(), &persistence.unwrap_or_default()),
        before
    );
    let mut changed = current;
    changed.blacklist.push("other-device".into());
    changed.whitelist.push("other-application".into());
    let restored = restored_snapshot(&plan, changed, &[]);
    assert_eq!(restored.blacklist, ["other-device"]);
    assert_eq!(restored.whitelist, ["other-application"]);
    assert!(restored.active);
    assert!(root.starts_with(std::env::temp_dir()));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "需要本机HidHide；仅登记不存在的测试实例，并自动撤销"]
fn persistent_hiding_retains_offline_devices_and_restores_owned_entries() {
    let _reservation = Handle::reserve().unwrap();
    let before = Driver::open().unwrap().snapshot().unwrap();
    let root = std::env::temp_dir().join(format!(
        "padnorm-hiding-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = root.join("settings.yaml");
    let mut settings = Settings::load_at(&path).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if let Ok(content) = std::fs::read_to_string(&self.0)
                && let Ok(settings) = Settings::parse(&content)
            {
                let _ = Settings::save_preferences_at(
                    &self.0,
                    &settings.repositories,
                    &settings.repositories,
                    crate::settings::PreferenceChanges {
                        language: Some(settings.language),
                        theme: Some(None),
                        restore_mapping: Some(false),
                    },
                    &Default::default(),
                    |_| Ok(()),
                );
                let _ = sync_persistent(&self.0, None);
            }
            if let Some(root) = self.0.parent()
                && root.starts_with(std::env::temp_dir())
            {
                let _ = std::fs::remove_dir_all(root);
            }
        }
    }
    let _cleanup = Cleanup(path.clone());
    let instances = vec![
        r"HID\VID_0000&PID_0000\PADNORM-PERSISTENCE-TEST".to_owned(),
        r"BTHENUM\PADNORM-PERSISTENCE-TEST".to_owned(),
    ];
    settings
        .controller_state
        .mapped
        .insert("test-controller".into(), instances.clone());
    Settings::save_controller_state_at(&path, |state| *state = settings.controller_state.clone())
        .unwrap();
    let applied = sync_persistent(&path, None).unwrap();
    assert_eq!(applied.controller_state.hidden, instances);
    let cloaked = Driver::open().unwrap().snapshot().unwrap();
    assert!(cloaked.active);
    assert!(instances.iter().all(|id| contains(&cloaked.blacklist, id)));
    assert_eq!(
        sync_persistent(&path, None).unwrap().controller_state,
        applied.controller_state
    );
    Settings::save_preferences_at(
        &path,
        &settings.repositories,
        &settings.repositories,
        crate::settings::PreferenceChanges {
            language: Some(settings.language),
            theme: Some(None),
            restore_mapping: Some(false),
        },
        &Default::default(),
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(
        sync_persistent(&path, Some("test-controller"))
            .unwrap()
            .controller_state
            .hidden,
        instances
    );
    let cleared = sync_persistent(&path, None).unwrap();
    assert!(cleared.controller_state.hidden.is_empty());
    assert!(
        cleared
            .controller_state
            .mapped
            .contains_key("test-controller")
    );
    assert_eq!(Driver::open().unwrap().snapshot().unwrap(), before);
    Settings::save_preferences_at(
        &path,
        &settings.repositories,
        &settings.repositories,
        crate::settings::PreferenceChanges {
            language: Some(settings.language),
            theme: Some(None),
            restore_mapping: Some(true),
        },
        &Default::default(),
        |_| Ok(()),
    )
    .unwrap();
    sync_persistent(&path, None).unwrap();
    remember_mapping(&path, "test-controller", None).unwrap();
    sync_persistent(&path, None).unwrap();
    assert_eq!(Driver::open().unwrap().snapshot().unwrap(), before);
}
