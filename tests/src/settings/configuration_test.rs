#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::DeviceProfiles;
use super::Language;
use super::Settings;
use super::WindowLayout;
use crate::settings::directory;
use std::fs;
use std::path::Path;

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
