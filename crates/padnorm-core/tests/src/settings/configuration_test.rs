#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::fs;
use std::path::Path;

use super::DeviceProfiles;
use super::Language;
use super::Settings;
use super::system_language;
use crate::files::directory;
use crate::mapping::gamepad::models::DEVICES;

#[test]
fn remembered_paths_follow_platform_case_rules_without_losing_isolation_targets() {
    let mut settings = Settings::parse(
        r#"devices: {xbox_one_s: {}}
controller_state:
  mapped:
    HID-PAD: {name: One, model: xbox_one_s, targets: [A, B]}
    hid-pad: {name: Other, model: xbox_360, targets: [a, C]}
"#,
    )
    .unwrap();
    settings.normalize();
    assert!(!settings.normalize());
    let state = &mut settings.controller_state;
    if cfg!(windows) {
        assert_eq!(state.mapped.len(), 1);
        assert_eq!(state.mapped["HID-PAD"].targets, ["A", "B", "C"]);
    } else {
        assert_eq!(state.mapped["HID-PAD"].targets, ["A", "B"]);
        assert_eq!(state.mapped["hid-pad"].targets, ["a", "C"]);
    }
    let mut updated = state.mapped["HID-PAD"].clone();
    updated.name = "Reconnected".into();
    state.set_mapping("hid-pad", Some(updated));
    let key = if cfg!(windows) { "HID-PAD" } else { "hid-pad" };
    assert_eq!(state.mapped[key].name, "Reconnected");
    state.set_mapping("hid-pad", None);
    assert_eq!(state.mapped.is_empty(), cfg!(windows));
}

#[test]
fn startup_repairs_known_fields_and_rejects_unparseable_yaml() {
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
    assert_eq!(defaults.language, system_language());
    assert!(defaults.restore_mapping);
    assert_eq!(defaults.devices.len(), DEVICES.len());
    for device in DEVICES {
        assert_eq!(defaults.devices[device.id], DeviceProfiles::default());
    }
    let original = fs::read_to_string(&path).unwrap();
    assert_eq!(Settings::parse(&original).unwrap(), defaults);
    for gui_field in ["theme: default", "debug: true", "window: {}"] {
        assert!(Settings::parse(&format!("{original}\n{gui_field}\n")).is_err());
    }
    assert_eq!(
        Settings::load_at(&path).unwrap().language,
        defaults.language
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    let mut older = defaults;
    older.language = Language::ZhHant;
    older.restore_mapping = false;
    older.devices.remove("dualsense");
    older
        .devices
        .insert("retired_model".into(), DeviceProfiles::default());
    older
        .devices
        .get_mut("dualsense_edge")
        .unwrap()
        .profiles
        .push("custom.yaml".into());
    older.devices.get_mut("dualsense_edge").unwrap().active = "custom.yaml".into();
    fs::write(&path, serde_saphyr::to_string(&older).unwrap()).unwrap();
    let expanded = Settings::load_at(&path).unwrap();
    assert!(!expanded.devices.contains_key("retired_model"));
    assert!(!fs::read_to_string(&path).unwrap().contains("retired_model"));
    assert_eq!(expanded.language, Language::ZhHant);
    assert!(!expanded.restore_mapping);
    assert_eq!(expanded.devices["dualsense_edge"].active, "custom.yaml");
    assert_eq!(expanded.devices["dualsense"].active, "default.yaml");

    let missing_devices = "restore_mapping: false\n";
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
    fs::write(&path, "devices: [").unwrap();
    assert!(Settings::load_at(&path).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "devices: [");
    let repairable = r#"language: ja
debug: true
restore_mapping: false
unknown: discard
window:
  left_width: 333.5
  right_width: broken
  unknown: discard
controller_state:
  mapped: {offline: {name: DualSense Edge, model: dualsense_edge, targets: ['HID\offline']}}
  hidden_devices: ['HID\offline']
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
  dualsense: broken
  DUALSENSE: {profiles: [alias.yaml], active: alias.yaml}
  retired_model: {}
"#;
    fs::write(&path, repairable).unwrap();
    let repaired = Settings::load_at(&path).unwrap();
    assert_eq!(repaired.language, Language::Ja);
    assert!(!repaired.restore_mapping);
    assert_eq!(repaired.controller_state.hidden_devices, [r"HID\offline"]);
    assert_eq!(
        repaired.controller_state.mapped["offline"].name,
        "DualSense Edge"
    );
    assert_eq!(repaired.devices["dualsense_edge"].profiles, ["custom.yaml"]);
    assert_eq!(repaired.devices["dualsense_edge"].active, "custom.yaml");
    assert_eq!(repaired.devices["dualsense"], DeviceProfiles::default());
    assert!(!repaired.devices.contains_key("DUALSENSE"));
    assert!(!repaired.devices.contains_key("retired_model"));
    assert_eq!(repaired.repositories.list().len(), 2);
    assert!(!repaired.repositories.list()[1].enabled);
    let content = fs::read_to_string(&path).unwrap();
    assert!(!content.contains("unknown"));
    assert!(!content.contains("debug:"));
    assert!(!content.contains("window:"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn device_catalogs_select_profiles_in_separate_directories() {
    let settings = Settings::parse(
        r#"devices:
  dualsense_edge:
    profiles: [default.yaml, 自定义.yaml]
    active: 自定义.yaml
  dualsense: {}
  xbox_one_s: {}
"#,
    )
    .unwrap();
    assert_eq!(settings.devices.len(), 3);
    assert_eq!(settings.devices["dualsense_edge"].profiles.len(), 2);
    assert_eq!(settings.devices["xbox_one_s"].profiles, ["default.yaml"]);
    let root = Path::new("config");
    assert_eq!(
        settings.active_profile(root, "dualsense_edge").unwrap(),
        (
            &settings.devices["dualsense_edge"],
            root.join("dualsense_edge/自定义.yaml")
        )
    );
    assert_eq!(
        settings.active_profile(root, "dualsense").unwrap(),
        (
            &settings.devices["dualsense"],
            root.join("dualsense/default.yaml")
        )
    );
    assert!(settings.active_profile(root, "missing").is_err());
}

#[test]
fn catalogs_reject_invalid_paths_duplicates_and_missing_active_profiles() {
    let initial = Settings::defaults();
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
