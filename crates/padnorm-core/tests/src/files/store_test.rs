#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;

use padnorm_gamepad::discovery::RememberedDevice;

use super::ControllerState;
use super::Settings;
use crate::settings::Language;

#[test]
fn remembered_mapping_survives_preferences_and_settings_recreation() {
    let root = std::env::temp_dir().join(format!(
        "padnorm-controller-state-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = root.join("settings.yaml");
    let settings = Settings::load_at(&path).unwrap();
    assert!(settings.restore_mapping);
    let state = ControllerState {
        mapped: BTreeMap::from([(
            "controller-path".into(),
            RememberedDevice {
                name: "DualSense Edge".into(),
                model: "dualsense_edge".into(),
                targets: vec!["HID\\test".into(), "BTHENUM\\test".into()],
            },
        )]),
        hidden_devices: vec!["HID\\test".into(), "BTHENUM\\test".into()],
        allowed_clients: vec!["application-path".into()],
        owns_activation: true,
    };
    Settings::save_controller_state_at(&path, |current| *current = state.clone()).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("\n  hidden_devices:\n"));
    assert!(saved.contains("\n  allowed_clients:\n"));
    assert!(saved.contains("\n  owns_activation: true\n"));
    let mut repositories = settings.repositories.clone();
    repositories
        .add("https://example.com/online_repo.yaml")
        .unwrap();
    Settings::save_preferences_at(
        &path,
        &settings.repositories,
        &repositories,
        crate::settings::PreferenceChanges {
            language: Some(Language::En),
            restore_mapping: Some(false),
        },
        &BTreeSet::new(),
        |_| Ok(()),
    )
    .unwrap();
    // 再次保存早于热加载时，用最后好版本重建整个核心设置文件。
    fs::remove_file(&path).unwrap();
    Settings::save_preferences_at(
        &path,
        &repositories,
        &repositories,
        crate::settings::PreferenceChanges::default(),
        &BTreeSet::new(),
        |_| Ok(()),
    )
    .unwrap();
    let saved = Settings::load_at(&path).unwrap();
    assert_eq!(saved.repositories, repositories);
    assert!(!saved.restore_mapping);
    assert_eq!(saved.controller_state, state);
    assert_eq!(saved.language, Language::En);
    assert_eq!(
        saved.controller_state.remembered_devices()["controller-path"],
        "DualSense Edge"
    );
    // 名称和取消意图只由对应写入者修改；晚到的隐藏所有权快照不能恢复已删除记录。
    Settings::save_controller_state_at(&path, |current| {
        current.mapped.insert(
            "new-controller".into(),
            RememberedDevice {
                name: "8BitDo Pro 2".into(),
                model: "xbox_one_s".into(),
                targets: vec!["HID\\new".into()],
            },
        );
    })
    .unwrap();
    let removed = BTreeSet::from([if cfg!(windows) {
        "CONTROLLER-PATH".into()
    } else {
        "controller-path".into()
    }]);
    let saved = Settings::save_preferences_at(
        &path,
        &saved.repositories,
        &saved.repositories,
        crate::settings::PreferenceChanges {
            language: Some(saved.language),
            restore_mapping: Some(true),
        },
        &removed,
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(
        saved.controller_state.remembered_devices(),
        BTreeMap::from([("new-controller".into(), "8BitDo Pro 2".into())])
    );
    let refreshed = Settings::save_controller_state_at(&path, |current| {
        current.hidden_devices.clone_from(&state.hidden_devices);
        current.allowed_clients = state.allowed_clients;
        current.owns_activation = state.owns_activation;
    })
    .unwrap();
    assert_eq!(refreshed.mapped, saved.controller_state.mapped);
    assert_eq!(refreshed.mapped["new-controller"].model, "xbox_one_s");
    assert_eq!(refreshed.hidden_devices, state.hidden_devices);
    assert!(root.starts_with(std::env::temp_dir()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn preferences_preserve_external_edits_and_validate_language() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-preferences-{}-{unique}",
        std::process::id()
    ));
    let path = directory.join("settings.yaml");
    let minimal = "devices:\n  dualsense: {}\n";
    assert_eq!(
        Settings::parse(minimal).unwrap().language,
        crate::settings::system_language()
    );
    for (locale, language) in [
        ("en", Language::En),
        ("ja", Language::Ja),
        ("ko", Language::Ko),
        ("fr", Language::Fr),
        ("de", Language::De),
        ("zh-hans", Language::ZhHans),
        ("zh-hant", Language::ZhHant),
    ] {
        assert_eq!(language.code(), locale);
        let settings = Settings::parse(&format!("{minimal}language: {locale}\n")).unwrap();
        assert_eq!(settings.language, language);
        assert_eq!(
            Settings::parse(&serde_saphyr::to_string(&settings).unwrap())
                .unwrap()
                .language,
            language
        );
    }
    assert!(Settings::parse(&format!("{minimal}language: unknown\n")).is_err());
    let loaded = Settings::load_at(&path).unwrap();
    let latest = minimal.replace(
        "dualsense: {}",
        "dualsense: {profiles: [default.yaml, custom.yaml], active: custom.yaml}",
    );
    let external = if loaded.language == Language::ZhHant {
        Language::Ja
    } else {
        Language::ZhHant
    };
    let mut checked = Vec::new();
    let saved = Settings::save_preferences_at(
        &path,
        &loaded.repositories,
        &loaded.repositories,
        crate::settings::PreferenceChanges {
            restore_mapping: Some(false),
            ..Default::default()
        },
        &BTreeSet::new(),
        |candidate| {
            checked.push(candidate.language);
            if checked.len() == 1 {
                fs::write(&path, format!("{latest}language: {}\n", external.code()))?;
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(checked, [loaded.language, external]);
    assert_eq!(saved.language, external);
    assert!(!saved.restore_mapping);
    Settings::save_preferences_at(
        &path,
        &saved.repositories,
        &saved.repositories,
        crate::settings::PreferenceChanges {
            language: Some(Language::De),
            restore_mapping: Some(saved.restore_mapping),
        },
        &BTreeSet::new(),
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(
        Settings::parse(&fs::read_to_string(&path).unwrap())
            .unwrap()
            .language,
        Language::De
    );
    let preferences = Settings::parse(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(preferences.devices, saved.devices);
    assert_eq!(preferences.repositories, saved.repositories);
    assert_eq!(saved.devices["dualsense"].active, "custom.yaml");
    assert_eq!(
        saved.devices["dualsense"].profiles,
        ["default.yaml", "custom.yaml"]
    );
    // 首次保存补齐缺失的设备，随后正常修改语言不重复备份。
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);
    fs::remove_dir_all(directory).unwrap();
}

/// 热加载以磁盘为准；损坏/缺失用最后好版本原子修复。
#[test]
fn reload_adopts_disk_and_repairs_corruption_from_last_good() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-reload-{}-{unique}", std::process::id()));
    let path = directory.join("settings.yaml");
    let loaded = Settings::load_at(&path).unwrap();

    // 外部合法修改：reload 采纳磁盘，内存缓存与磁盘一致。
    let mut external = loaded;
    external.language = Language::Ja;
    external.restore_mapping = false;
    fs::write(&path, serde_saphyr::to_string(&external).unwrap()).unwrap();
    let reloaded = Settings::reload_at(&path).unwrap();
    assert_eq!(reloaded.language, Language::Ja);
    assert!(!reloaded.restore_mapping);
    assert_eq!(Settings::current_at(&path).unwrap(), reloaded);
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);

    // 损坏：用最后好版本（内存缓存）原子修复物理文件，内存保持不变。
    fs::write(&path, "devices: [").unwrap();
    let repaired = Settings::reload_at(&path).unwrap();
    assert_eq!(repaired, reloaded);
    assert_eq!(
        Settings::parse(&fs::read_to_string(&path).unwrap()).unwrap(),
        reloaded
    );

    // 缺失：同样用最后好版本重建物理文件。
    fs::remove_file(&path).unwrap();
    let restored = Settings::reload_at(&path).unwrap();
    assert_eq!(restored, reloaded);
    assert!(path.exists());
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);

    // 完整性规则与启动一致：外部删除设备条目，热加载补齐而非视为合法残缺。
    let mut partial = reloaded;
    partial.devices.remove("dualsense");
    fs::write(&path, serde_saphyr::to_string(&partial).unwrap()).unwrap();
    let filled = Settings::reload_at(&path).unwrap();
    assert!(filled.devices.contains_key("dualsense"));
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 3);
    assert!(
        Settings::parse(&fs::read_to_string(&path).unwrap())
            .unwrap()
            .devices
            .contains_key("dualsense")
    );

    // 读取失败（路径被目录占据，模拟访问拒绝/共享冲突）：不得覆盖，保留内存权威。
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(Settings::reload_at(&path).is_err());
    assert_eq!(Settings::current_at(&path).unwrap(), filled);
    assert!(path.is_dir());
    fs::remove_dir(&path).unwrap();

    // 没有最后好版本且磁盘不可抢救时，和启动一样保留原文件。
    let fresh = directory.join("fresh/settings.yaml");
    fs::create_dir_all(fresh.parent().unwrap()).unwrap();
    fs::write(&fresh, "devices: [").unwrap();
    assert!(Settings::reload_at(&fresh).is_err());
    assert_eq!(fs::read_to_string(&fresh).unwrap(), "devices: [");
    fs::remove_dir_all(directory).unwrap();
}
