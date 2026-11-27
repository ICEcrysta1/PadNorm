#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;
use crate::mapping::GamepadButton;
use crate::mapping::gamepad::device::models;
use crate::settings::Settings;
use crate::settings::catalog::load_active;
use crate::settings::profile::Profile;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::ControlId;
use std::fs;

#[test]
fn export_roundtrips_across_devices_without_changing_existing_configuration() {
    let root = std::env::temp_dir().join(format!(
        "padnorm-export-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let directory = root.join("config");
    let settings_path = directory.join("settings.yaml");
    let settings = Settings::load_at(&settings_path).unwrap();
    for source in models::DEVICES {
        load_active(&directory, &settings, source).unwrap();
        let snapshot = Snapshot::read(&directory, source).unwrap();
        let mut edited = snapshot.profile.clone();
        edited.layers[0]
            .binding_mut(GamepadButton::South)
            .unwrap()
            .target = GamepadButton::East.into();
        edited.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick_mut()
            .inner_deadzone = 12.0;
        // 保存时不能把外来的身份标识写入当前设备的配置。
        edited.device = Some("future_device".into());
        let saved = snapshot.save(&directory, &edited).unwrap();
        assert_eq!(saved.profile.device.as_deref(), Some(source.id));
        let saved_text = fs::read_to_string(&saved.path).unwrap();
        assert!(saved_text.contains(&format!("device: {}\n", source.id)));
        let settings_text = fs::read_to_string(&settings_path).unwrap();
        let output = root.join(format!("{}.yaml", source.id));
        let name = &saved.settings.devices[source.id].active;
        saved.export(&directory, name, &output).unwrap();
        let exported = fs::read_to_string(&output).unwrap();
        assert_eq!(exported, saved_text);
        assert!(exported.contains(&format!("device: {}\n", source.id)));
        assert_eq!(
            Profile::parse_for_device(&exported, source).unwrap(),
            saved.profile
        );
        assert_eq!(fs::read_to_string(&saved.path).unwrap(), saved_text);
        assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
        fs::write(&output, "已有文件").unwrap();
        saved.export(&directory, name, &output).unwrap();
        assert_eq!(fs::read_to_string(&output).unwrap(), exported);
        assert_eq!(fs::read_to_string(&saved.path).unwrap(), saved_text);

        for destination in models::DEVICES {
            load_active(&directory, &settings, destination).unwrap();
            let current = Snapshot::read(&directory, destination).unwrap();
            let imported = current.import(&directory, &output).unwrap();
            assert_eq!(
                imported.profile,
                Profile::parse_for_device(&exported, destination).unwrap()
            );
            assert_eq!(imported.profile.device.as_deref(), Some(destination.id));
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn export_rejects_stale_snapshot_without_creating_file() {
    let root = std::env::temp_dir().join(format!(
        "padnorm-stale-export-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let settings = Settings::load_at(&root.join("settings.yaml")).unwrap();
    let device = models::find("dualsense_edge").unwrap();
    load_active(&root, &settings, device).unwrap();
    let snapshot = Snapshot::read(&root, device).unwrap();
    let original = fs::read_to_string(&snapshot.path).unwrap();
    let changed = format!("# 外部修改\n{original}");
    fs::write(&snapshot.path, &changed).unwrap();
    let destination = root.join("export.yaml");
    assert!(
        snapshot
            .export(&root, "default.yaml", &destination)
            .is_err()
    );
    assert!(!destination.exists());
    fs::write(&destination, "已有文件").unwrap();
    assert!(
        snapshot
            .export(&root, "default.yaml", &destination)
            .is_err()
    );
    assert_eq!(fs::read_to_string(&destination).unwrap(), "已有文件");
    assert_eq!(fs::read_to_string(&snapshot.path).unwrap(), changed);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn export_preserves_legacy_profile_bytes_without_rewriting_source() {
    let root = std::env::temp_dir().join(format!(
        "padnorm-legacy-export-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let settings = Settings::load_at(&root.join("settings.yaml")).unwrap();
    let device = models::find("dualsense_edge").unwrap();
    let path = load_active(&root, &settings, device).unwrap().path;
    let legacy = format!("# 自定义注释\n{}", fs::read_to_string(&path).unwrap())
        .replace("device: dualsense_edge\n", "")
        .replace('\n', "\r\n");
    fs::write(&path, &legacy).unwrap();
    let snapshot = Snapshot::read(&root, device).unwrap();
    let destination = root.join("legacy.yaml");
    snapshot
        .export(&root, "default.yaml", &destination)
        .unwrap();
    let exported = fs::read_to_string(destination).unwrap();
    assert_eq!(exported, legacy);
    assert_eq!(
        Profile::parse_for_device(&exported, device).unwrap(),
        snapshot.profile
    );
    assert_eq!(fs::read_to_string(path).unwrap(), legacy);
    snapshot
        .export(&root, "default.yaml", &snapshot.path)
        .unwrap();
    assert_eq!(fs::read_to_string(&snapshot.path).unwrap(), legacy);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn export_uses_selected_profile_without_switching_active() {
    let root = std::env::temp_dir().join(format!(
        "padnorm-selected-export-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let settings = Settings::load_at(&root.join("settings.yaml")).unwrap();
    let device = models::find("dualsense_edge").unwrap();
    load_active(&root, &settings, device).unwrap();
    let original = Snapshot::read(&root, device).unwrap();
    let created = original.create(&root, "其他配置").unwrap();
    let mut edited = created.profile.clone();
    edited.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let saved = created.save(&root, &edited).unwrap();
    let active = saved.activate(&root, "default.yaml").unwrap();
    let settings_text = fs::read_to_string(root.join("settings.yaml")).unwrap();
    let destination = root.join("export.yaml");
    active.export(&root, "其他配置.yaml", &destination).unwrap();
    let exported = fs::read_to_string(&destination).unwrap();
    assert_eq!(
        Profile::parse_for_device(&exported, device).unwrap(),
        edited
    );
    assert_eq!(
        fs::read_to_string(root.join("settings.yaml")).unwrap(),
        settings_text
    );
    assert_eq!(Snapshot::read(&root, device).unwrap().path, active.path);
    assert!(
        active
            .export(&root, "../其他配置.yaml", &root.join("invalid.yaml"))
            .is_err()
    );
    assert!(!root.join("invalid.yaml").exists());
    fs::write(root.join(device.id).join("其他配置.yaml"), "layers: [").unwrap();
    assert!(
        active
            .export(&root, "其他配置.yaml", &root.join("invalid.yaml"))
            .is_err()
    );
    assert!(!root.join("invalid.yaml").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn all_layers_and_mappings_share_save_read_export_import_codec() {
    use crate::mapping::gamepad::ButtonBinding;
    use crate::settings::profile::PluginOverride;
    let root = std::env::temp_dir().join(format!(
        "padnorm-mapping-roundtrip-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let settings = Settings::load_at(&root.join("settings.yaml")).unwrap();
    let device = models::find("dualsense_edge").unwrap();
    load_active(&root, &settings, device).unwrap();
    let snapshot = Snapshot::read(&root, device).unwrap();
    let mut profile = snapshot.profile.clone();
    let plugin: crate::plugins::ButtonTarget =
        serde_saphyr::from_str("{plugin: unavailable_plugin, id: action}").unwrap();
    for (index, layer) in profile.layers.iter_mut().enumerate() {
        let south = layer.binding_mut(GamepadButton::South).unwrap();
        south.target = GamepadButton::East.into();
        south.turbo = true;
        south.turbo_interval_ms = 100 + index as u32;
        layer.binding_mut(GamepadButton::East).unwrap().target = crate::mapping::Target::Plugin {
            plugin: plugin.clone(),
        };
        layer
            .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick_mut()
            .inner_deadzone = 10.0 + index as f64;
        layer
            .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger_mut()
            .quick_trigger = true;
        layer.touchpad_mut().unwrap().left.touch =
            Some(ButtonBinding::identity(GamepadButton::North));
        layer.plugin_config_mut().insert(
            crate::settings::profile::PluginSlot::Button(GamepadButton::East.into()).key(),
            PluginOverride {
                target: ControlId {
                    plugin: "unavailable_plugin".into(),
                    id: "action".into(),
                },
                values: [("speed".into(), ConfigValue::Slider(42.0 + index as f32))].into(),
            },
        );
    }
    let saved = snapshot.save(&root, &profile).unwrap();
    assert_eq!(Snapshot::read(&root, device).unwrap().profile, profile);
    let source = root.join("export.yaml");
    saved.export(&root, "default.yaml", &source).unwrap();
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        fs::read_to_string(&saved.path).unwrap()
    );
    let imported = saved.import(&root, &source).unwrap();
    assert_eq!(imported.profile, profile);
    assert_eq!(Snapshot::read(&root, device).unwrap().profile, profile);
    assert_eq!(
        fs::read_to_string(&imported.path).unwrap(),
        fs::read_to_string(&source).unwrap()
    );
    fs::remove_dir_all(root).unwrap();
}
