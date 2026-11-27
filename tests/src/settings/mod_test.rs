#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;
use crate::settings::file::create_if_missing;
use std::fs;

#[test]
fn remembered_mapping_survives_preferences_and_window_saves() {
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
            vec!["HID\\test".into(), "BTHENUM\\test".into()],
        )]),
        device_names: BTreeMap::from([("controller-path".into(), "DualSense Edge".into())]),
        hidden: vec!["HID\\test".into(), "BTHENUM\\test".into()],
        applications: vec!["application-path".into()],
        activated: true,
    };
    Settings::save_controller_state_at(&path, |current| *current = state.clone()).unwrap();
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
            theme: Some(None),
            restore_mapping: Some(false),
        },
        &BTreeSet::new(),
        |_| Ok(()),
    )
    .unwrap();
    // 退出布局保存先于热加载补救时，也会用最后好版本恢复整个文件。
    fs::remove_file(&path).unwrap();
    let window = WindowLayout {
        right_width: settings.window.right_width + 40.0,
        ..settings.window
    };
    Settings::save_window_at(&path, window).unwrap();
    let saved = Settings::load_at(&path).unwrap();
    assert_eq!(saved.window, window);
    assert_eq!(saved.repositories, repositories);
    assert!(!saved.restore_mapping);
    assert_eq!(saved.controller_state, state);
    assert_eq!(saved.language, Language::En);
    assert_eq!(saved.theme, None);
    assert_eq!(
        saved.controller_state.remembered_devices()["controller-path"],
        "DualSense Edge"
    );
    // 名称和取消意图只由对应写入者修改；晚到的隐藏所有权快照不能恢复已删除记录。
    Settings::save_controller_state_at(&path, |current| {
        current
            .mapped
            .insert("new-controller".into(), vec!["HID\\new".into()]);
        current
            .device_names
            .insert("new-controller".into(), "Xbox 360".into());
    })
    .unwrap();
    let removed = BTreeSet::from(["controller-path".into()]);
    let saved = Settings::save_preferences_at(
        &path,
        &saved.repositories,
        &saved.repositories,
        crate::settings::PreferenceChanges {
            language: Some(saved.language),
            theme: Some(saved.theme.clone()),
            restore_mapping: Some(true),
        },
        &removed,
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(saved.theme, None);
    assert_eq!(
        saved.controller_state.remembered_devices(),
        BTreeMap::from([("new-controller".into(), "Xbox 360".into())])
    );
    let refreshed =
        Settings::save_controller_state_at(&path, |current| current.update_hiding(&state)).unwrap();
    assert_eq!(refreshed.mapped, saved.controller_state.mapped);
    assert_eq!(refreshed.device_names, saved.controller_state.device_names);
    assert_eq!(refreshed.hidden, state.hidden);
    assert!(root.starts_with(std::env::temp_dir()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn window_layout_uses_memory_and_overwrites_external_edits() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-window-{}-{unique}", std::process::id()));
    let path = directory.join("settings.yaml");
    let legacy = "debug: false\ndevices:\n  dualsense_5: {}\n";
    assert_eq!(
        Settings::parse(legacy).unwrap().language,
        Language::default()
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
        let settings = Settings::parse(&format!("{legacy}language: {locale}\n")).unwrap();
        assert_eq!(settings.language, language);
        assert_eq!(
            Settings::parse(&serde_saphyr::to_string(&settings).unwrap())
                .unwrap()
                .language,
            language
        );
    }
    assert!(Settings::parse(&format!("{legacy}language: unknown\n")).is_err());
    assert_eq!(
        Settings::parse(legacy).unwrap().window,
        WindowLayout::default()
    );
    let latest = legacy.replace("debug: false", "debug: true").replace(
        "dualsense_5: {}",
        "dualsense_5: {profiles: [default.yaml, custom.yaml], active: custom.yaml}",
    );
    let latest = format!("{latest}language: zh-hant\n");
    create_if_missing(&path, &latest).unwrap();
    let window = WindowLayout {
        left_width: 280.5,
        main_width: 1050.25,
        right_width: 460.0,
        height: 840.75,
    };
    Settings::save_window_at(&path, window).unwrap();
    let content = fs::read_to_string(&path).unwrap();
    let saved = Settings::parse(&content).unwrap();
    assert_eq!(saved.window, window);
    assert_eq!(saved.language, Language::ZhHant);
    assert!(content.contains("language: zh-hant"));
    Settings::save_preferences_at(
        &path,
        &saved.repositories,
        &saved.repositories,
        crate::settings::PreferenceChanges {
            language: Some(Language::De),
            theme: Some(None),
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
    assert_eq!(preferences.window, saved.window);
    assert_eq!(preferences.debug, saved.debug);
    assert_eq!(preferences.devices, saved.devices);
    assert_eq!(preferences.repositories, saved.repositories);
    assert!(saved.debug);
    assert_eq!(saved.devices["dualsense_5"].active, "custom.yaml");
    assert_eq!(
        saved.devices["dualsense_5"].profiles,
        ["default.yaml", "custom.yaml"]
    );
    assert_eq!(
        Settings::parse(&serde_saphyr::to_string(&saved).unwrap())
            .unwrap()
            .window,
        window
    );
    for (field, minimum) in [
        ("left_width", MIN_LEFT_WIDTH),
        ("main_width", MIN_MAIN_WIDTH),
        ("right_width", MIN_RIGHT_WIDTH),
    ] {
        for too_small in [-1.0, 0.0, minimum - 1.0] {
            let mut edited = saved.clone();
            let (width, expected) = match field {
                "left_width" => (
                    &mut edited.window.left_width,
                    WindowLayout {
                        left_width: minimum,
                        ..window
                    },
                ),
                "main_width" => (
                    &mut edited.window.main_width,
                    WindowLayout {
                        main_width: minimum,
                        ..window
                    },
                ),
                _ => (
                    &mut edited.window.right_width,
                    WindowLayout {
                        right_width: minimum,
                        ..window
                    },
                ),
            };
            *width = too_small;
            fs::write(&path, serde_saphyr::to_string(&edited).unwrap()).unwrap();
            let corrected = Settings::load_at(&path).unwrap();
            assert_eq!(corrected.window, expected);
            assert!(corrected.debug);
            assert_eq!(
                corrected.devices["dualsense_5"],
                saved.devices["dualsense_5"]
            );
            let rewritten = fs::read_to_string(&path).unwrap();
            assert_eq!(Settings::parse(&rewritten).unwrap().window, expected);
            assert_eq!(Settings::load_at(&path).unwrap().window, expected);
            assert_eq!(fs::read_to_string(&path).unwrap(), rewritten);
            Settings::save_window_at(&path, edited.window).unwrap();
            assert_eq!(
                Settings::parse(&fs::read_to_string(&path).unwrap())
                    .unwrap()
                    .window,
                expected
            );
        }
    }
    fs::write(&path, &content).unwrap();
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(
            Settings::save_window_at(
                &path,
                WindowLayout {
                    left_width: invalid,
                    ..window
                },
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
        let invalid_file = serde_saphyr::to_string(&Settings {
            window: WindowLayout {
                main_width: invalid,
                ..window
            },
            ..saved.clone()
        })
        .unwrap();
        fs::write(&path, &invalid_file).unwrap();
        assert!(Settings::load_at(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), invalid_file);
        fs::write(&path, &content).unwrap();
    }
    fs::write(&path, "debug: [").unwrap();
    Settings::save_window_at(&path, window).unwrap();
    let saved = Settings::parse(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.window, window);
    assert_eq!(saved.devices["dualsense_5"].active, "custom.yaml");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn startup_repairs_known_fields_and_rejects_unparseable_yaml() {
    #[cfg(windows)]
    for (language, expected) in [
        (0x0804, Language::ZhHans),
        (0x1004, Language::ZhHans),
        (0x0004, Language::ZhHans),
        (0x7804, Language::ZhHans),
        (0x0404, Language::ZhHant),
        (0x0c04, Language::ZhHant),
        (0x1404, Language::ZhHant),
        (0x7c04, Language::ZhHant),
        (0x0409, Language::En),
        (0x0809, Language::En),
        (0x040a, Language::En),
        (0x040c, Language::Fr),
        (0x080c, Language::Fr),
        (0x0c0c, Language::Fr),
        (0x000c, Language::Fr),
        (0x0407, Language::De),
        (0x0807, Language::De),
        (0x0c07, Language::De),
        (0x0007, Language::De),
        (0x0411, Language::Ja),
        (0x0011, Language::Ja),
        (0x0412, Language::Ko),
        (0x0012, Language::Ko),
        (0, Language::En),
    ] {
        assert_eq!(Language::from_windows_ui_language(language), expected);
    }
    let executable = std::env::current_exe().unwrap();
    assert_eq!(
        directory().unwrap(),
        executable.parent().unwrap().join("config")
    );
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-settings-{}-{unique}", std::process::id()));
    let path = directory.join("config/settings.yaml");
    let defaults = Settings::load_at(&path).unwrap();
    assert_eq!(defaults.language, Language::default());
    assert!(!defaults.debug);
    assert_eq!(defaults.devices["dualsense_edge"].active, "default.yaml");
    let original = fs::read_to_string(&path).unwrap();
    assert_eq!(
        original
            .lines()
            .filter(|line| line.starts_with("language:"))
            .count(),
        1
    );
    assert!(original.lines().any(|line| line == "theme: default"));
    assert!(Settings::parse(&original.replace("theme: default", "theme: Default")).is_err());
    assert_eq!(
        Settings::load_at(&path).unwrap().language,
        defaults.language
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    fs::write(&path, original.replace("debug: false", "debug: true")).unwrap();
    assert!(Settings::load_at(&path).unwrap().debug);
    let mut older = defaults;
    older.language = Language::ZhHant;
    older.debug = true;
    older.devices.remove("dualsense_5");
    older
        .devices
        .get_mut("dualsense_edge")
        .unwrap()
        .profiles
        .push("custom.yaml".into());
    older.devices.get_mut("dualsense_edge").unwrap().active = "custom.yaml".into();
    fs::write(&path, serde_saphyr::to_string(&older).unwrap()).unwrap();
    let expanded = Settings::load_at(&path).unwrap();
    assert_eq!(expanded.language, Language::ZhHant);
    assert!(expanded.debug);
    assert_eq!(expanded.devices["dualsense_edge"].active, "custom.yaml");
    assert_eq!(expanded.devices["dualsense_5"].active, "default.yaml");

    let missing_devices = "debug: true\n";
    for invalid in [
        missing_devices.into(),
        format!("{missing_devices}devices: {{}}\n"),
        format!("{original}highlight_radius: 100.0\n"),
        format!("{original}weight_diameter_scale: 3.0\n"),
    ] {
        fs::write(&path, &invalid).unwrap();
        let repaired = Settings::load_at(&path).unwrap();
        assert_eq!(repaired.devices["dualsense_edge"].active, "default.yaml");
        let content = fs::read_to_string(&path).unwrap();
        assert!(Settings::parse(&content).is_ok());
        assert!(!content.contains("highlight_radius"));
        assert!(!content.contains("weight_diameter_scale"));
    }
    fs::write(&path, "debug: [").unwrap();
    assert!(Settings::load_at(&path).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "debug: [");
    let repairable = r#"language: ja
debug: true
restore_mapping: false
unknown: discard
window:
  left_width: 333.5
  right_width: broken
  unknown: discard
controller_state:
  mapped: {offline: ['HID\offline']}
  device_names: {offline: DualSense Edge}
  hidden: ['HID\offline']
  unknown: discard
repositories:
  third_party:
    - {url: 'https://example.com/online_repo.yaml', enabled: false, unknown: discard}
    - {url: 'file:///invalid.yaml', enabled: true}
devices:
  dualsense_edge:
    profiles: [custom.yaml, '../escape.yaml', CUSTOM.yaml]
    active: missing.yaml
    unknown: discard
  dualsense_5: broken
"#;
    fs::write(&path, repairable).unwrap();
    let repaired = Settings::load_at(&path).unwrap();
    assert_eq!(repaired.language, Language::Ja);
    assert!(repaired.debug);
    assert!(!repaired.restore_mapping);
    assert_eq!(repaired.window.left_width, 333.5);
    assert_eq!(
        repaired.window.right_width,
        WindowLayout::default().right_width
    );
    assert_eq!(repaired.controller_state.hidden, [r"HID\offline"]);
    assert_eq!(
        repaired.controller_state.device_names["offline"],
        "DualSense Edge"
    );
    assert_eq!(repaired.devices["dualsense_edge"].profiles, ["custom.yaml"]);
    assert_eq!(repaired.devices["dualsense_edge"].active, "custom.yaml");
    assert_eq!(repaired.devices["dualsense_5"], DeviceProfiles::default());
    assert_eq!(repaired.repositories.list().len(), 2);
    assert!(!repaired.repositories.list()[1].enabled);
    assert!(!fs::read_to_string(&path).unwrap().contains("unknown"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn device_catalogs_select_profiles_in_separate_directories() {
    let settings = Settings::parse(
        r#"debug: false
devices:
  dualsense_edge:
    profiles: [default.yaml, 自定义.yaml]
    active: 自定义.yaml
  dualsense_5: {}
  xbox_one: {}
"#,
    )
    .unwrap();
    assert_eq!(settings.devices.len(), 3);
    assert_eq!(settings.devices["dualsense_edge"].profiles.len(), 2);
    assert_eq!(settings.devices["xbox_one"].profiles, ["default.yaml"]);
    let root = Path::new("config");
    assert_eq!(
        settings
            .active_profile_path(root, "dualsense_edge")
            .unwrap(),
        root.join("dualsense_edge/自定义.yaml")
    );
    assert_eq!(
        settings.active_profile_path(root, "dualsense_5").unwrap(),
        root.join("dualsense_5/default.yaml")
    );
    assert!(settings.active_profile_path(root, "missing").is_err());
}

#[test]
fn catalogs_reject_invalid_paths_duplicates_and_missing_active_profiles() {
    let initial = Settings::parse(include_str!("../../../config/settings.yaml")).unwrap();
    for names in [
        vec![],
        vec!["default.yaml", "DEFAULT.yaml"],
        vec!["../default.yaml"],
        vec!["nested/default.yaml"],
        vec!["nested\\default.yaml"],
        vec!["C:\\default.yaml"],
        vec!["con.yaml"],
        vec!["default?.yaml"],
        vec!["default.yaml "],
        vec!["default.json"],
        vec![".yaml"],
        vec!["other.yaml"],
    ] {
        let mut settings = initial.clone();
        settings.devices.get_mut("dualsense_edge").unwrap().profiles =
            names.into_iter().map(String::from).collect();
        assert!(Settings::parse(&serde_saphyr::to_string(&settings).unwrap()).is_err());
    }
    for device in ["../edge", "", "AUX", "edge.", "DUALSENSE_EDGE"] {
        let mut settings = initial.clone();
        settings
            .devices
            .insert(device.into(), DeviceProfiles::default());
        assert!(Settings::parse(&serde_saphyr::to_string(&settings).unwrap()).is_err());
    }
}

/// 热加载以磁盘为准（含 window）；损坏/缺失用最后好版本原子修复。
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

    // 外部合法修改（含 window 与语言）：reload 采纳磁盘，内存缓存==磁盘。
    let mut external = loaded;
    external.language = Language::Ja;
    external.debug = true;
    external.window.left_width = 350.0;
    fs::write(&path, serde_saphyr::to_string(&external).unwrap()).unwrap();
    let reloaded = Settings::reload_at(&path).unwrap();
    assert_eq!(reloaded.language, Language::Ja);
    assert!(reloaded.debug);
    assert_eq!(reloaded.window.left_width, 350.0);
    assert_eq!(Settings::current_at(&path).unwrap(), reloaded);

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

    // 完整性规则与启动一致：外部删除设备条目，热加载补齐而非视为合法残缺。
    let mut partial = reloaded;
    partial.devices.remove("dualsense_5");
    fs::write(&path, serde_saphyr::to_string(&partial).unwrap()).unwrap();
    let filled = Settings::reload_at(&path).unwrap();
    assert!(filled.devices.contains_key("dualsense_5"));
    assert!(
        Settings::parse(&fs::read_to_string(&path).unwrap())
            .unwrap()
            .devices
            .contains_key("dualsense_5")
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
    fs::write(&fresh, "debug: [").unwrap();
    assert!(Settings::reload_at(&fresh).is_err());
    assert_eq!(fs::read_to_string(&fresh).unwrap(), "debug: [");
    fs::remove_dir_all(directory).unwrap();
}
