#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;
use crate::settings::Settings;

fn settings_root() -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!(
        "padnorm-restore-settings-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    root
}

#[test]
fn delayed_restore_cannot_recreate_forgotten_devices() {
    let root = settings_root();
    let path = root.join("settings.yaml");
    let initial = Settings::load_at(&path).unwrap();
    let mut device = RememberedDevice {
        name: "DualSense".into(),
        model: "dualsense".into(),
        targets: vec!["old".into()],
    };
    let update = |enabled, removed: std::collections::BTreeSet<String>| {
        Settings::save_preferences_at(
            &path,
            &initial.repositories,
            &initial.repositories,
            crate::settings::PreferenceChanges {
                restore_mapping: Some(enabled),
                ..Default::default()
            },
            &removed,
            |_| Ok(()),
        )
        .unwrap()
    };
    save_mapping(&path, "pad", device.clone(), None)
        .unwrap()
        .unwrap();
    save_mapping(&path, "other", device.clone(), None)
        .unwrap()
        .unwrap();
    let restoring = |device| save_mapping(&path, "pad", device, Some("pad")).unwrap();
    device.targets = vec!["new".into()];
    assert_eq!(restoring(device.clone()).unwrap().mapped["pad"], device);
    let disabled = update(false, Default::default());
    device.targets = vec!["late".into()];
    assert!(restoring(device.clone()).is_none());
    assert_eq!(Settings::read_existing_at(&path).unwrap(), disabled);
    let removed = update(true, ["pad".to_owned()].into());
    assert!(!can_restore(&Settings::current_at(&path).unwrap(), "pad"));
    assert!(restoring(device.clone()).is_none());
    assert!(
        save_mapping(&path, "another-interface", device.clone(), Some("pad"))
            .unwrap()
            .is_none()
    );
    assert_eq!(Settings::read_existing_at(&path).unwrap(), removed);
    let manual = save_mapping(&path, "pad", device.clone(), None)
        .unwrap()
        .unwrap();
    assert_eq!(manual.mapped["pad"], device);
    assert_eq!(manual.mapped["other"].targets, ["old"]);
    assert!(root.starts_with(std::env::temp_dir()));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn lease_persistence_preserves_saved_intent_and_recovers_damaged_settings() {
    let root = settings_root();
    let path = root.join("settings.yaml");
    Settings::load_at(&path).unwrap();
    let instances = vec!["lease-device".into()];
    let save = |desired: Vec<String>, owned: &mut OwnedEntries| {
        owned.hidden_devices.clone_from(&desired);
        desired
    };
    let read = |mut desired: Vec<String>, owned: &mut OwnedEntries| {
        desired.retain(|id| owned.hidden_devices.contains(id));
        desired
    };
    Settings::save_controller_state_at(&path, |state| {
        state.mapped.insert(
            "controller".into(),
            RememberedDevice {
                name: "Xbox One S".into(),
                model: "xbox_one_s".into(),
                targets: instances.clone(),
            },
        );
    })
    .unwrap();
    assert!(
        restore_persistence(&path, Persistence::Read, &read)
            .unwrap()
            .is_empty()
    );
    std::fs::write(&path, "devices: [").unwrap();
    // 正常退出用主进程内存移交所有权，同时覆盖已经损坏的磁盘文件。
    let retained = restore_persistence(&path, Persistence::Save, &save).unwrap();
    assert_eq!(retained, instances);
    assert_eq!(
        Settings::current_at(&path)
            .unwrap()
            .controller_state
            .hidden_devices,
        instances
    );
    let content = std::fs::read_to_string(&path).unwrap();
    // 读到需要归一化的有效设置时，正常释放只使用内存结果，不能写回修正。
    let mut unnormalized = Settings::parse(&content).unwrap();
    unnormalized.devices.remove("dualsense");
    let unnormalized = serde_saphyr::to_string(&unnormalized).unwrap();
    std::fs::write(&path, &unnormalized).unwrap();
    assert_eq!(
        restore_persistence(&path, Persistence::Read, &read).unwrap(),
        retained
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), unnormalized);
    std::fs::write(&path, content).unwrap();
    let settings = Settings::current_at(&path).unwrap();
    Settings::save_preferences_at(
        &path,
        &settings.repositories,
        &settings.repositories,
        crate::settings::PreferenceChanges {
            language: Some(crate::settings::Language::Ja),
            restore_mapping: Some(true),
        },
        &Default::default(),
        |_| Ok(()),
    )
    .unwrap();
    let latest = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        restore_persistence(&path, Persistence::Read, &read).unwrap(),
        retained
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), latest);
    assert_eq!(
        Settings::parse(&latest).unwrap().language,
        crate::settings::Language::Ja
    );
    let other_instance = "other-device".to_owned();
    Settings::save_controller_state_at(&path, |state| {
        state.mapped.insert(
            "other-controller".into(),
            RememberedDevice {
                name: "Xbox 360".into(),
                model: "xbox_360".into(),
                targets: vec![other_instance.clone()],
            },
        );
        state.hidden_devices.push(other_instance);
    })
    .unwrap();
    assert_eq!(
        restore_persistence(&path, Persistence::ReadDevice("controller"), &read).unwrap(),
        retained
    );
    assert!(
        restore_persistence(&path, Persistence::ReadDevice("unknown"), &read)
            .unwrap()
            .is_empty()
    );
    // 监护进程没有主进程内存，解析失败由隔离层处理。
    std::fs::write(&path, "devices: [").unwrap();
    assert!(restore_persistence(&path, Persistence::Recover, &save).is_err());
    assert!(root.starts_with(std::env::temp_dir()));
    std::fs::remove_dir_all(root).unwrap();
}
