#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;
use crate::mapping::GamepadButton;
use crate::mapping::Target;
use crate::mapping::gamepad::device::models;
use crate::mapping::keyboard::Key;
use crate::settings::Settings;
use crate::settings::catalog::load_active;
use crate::settings::profile::Profile;
use std::fs;

#[test]
fn imports_for_each_device_without_overwriting_files() {
    let root = std::env::temp_dir().join(format!(
        "padnorm-import-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let directory = root.join("config");
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    fs::create_dir_all(&root).unwrap();
    let source = root.join("default.yaml");
    let edge = models::find("dualsense_edge").unwrap();
    let mut profile = Profile::for_device(edge);
    let plugin: crate::plugins::ButtonTarget =
        serde_saphyr::from_str("{plugin: example, id: n}").unwrap();
    for layer in &mut profile.layers {
        layer.binding_mut(GamepadButton::South).unwrap().target = GamepadButton::East.into();
        layer.binding_mut(GamepadButton::East).unwrap().target =
            Target::Keyboard { keyboard: Key::N };
        layer.binding_mut(GamepadButton::West).unwrap().target = Target::Plugin {
            plugin: plugin.clone(),
        };
        layer.binding_mut(GamepadButton::LeftPaddle).unwrap().target = GamepadButton::North.into();
        layer
            .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick_mut()
            .inner_deadzone = 12.0;
    }
    let content = format!("unknown: true\n{}", profile.to_yaml().unwrap())
        .replace("keyboard: 'n'", "keyboard: n")
        .replace("keyboard: \"n\"", "keyboard: n")
        .replace("id: 'n'", "id: n")
        .replace("id: \"n\"", "id: n");
    assert!(content.contains("keyboard: n"));
    assert!(content.contains("id: n"));
    assert!(content.contains("device: dualsense_edge\n"));
    fs::write(&source, &content).unwrap();
    for model in models::DEVICES {
        load_active(&directory, &settings, model).unwrap();
        let original = Snapshot::read(&directory, model).unwrap();
        let original_text = fs::read_to_string(&original.path).unwrap();
        let imported = original.import(&directory, &source).unwrap();
        assert_eq!(
            imported.settings.devices[model.id].active,
            "default (2).yaml"
        );
        assert_eq!(
            imported.profile,
            Profile::parse_for_device(&content, model).unwrap()
        );
        let imported_text = fs::read_to_string(&imported.path).unwrap();
        assert!(imported_text.contains(&format!("device: {}\n", model.id)));
        assert!(!imported_text.contains("unknown: true"));
        assert_eq!(
            imported.profile.layers[0]
                .binding(GamepadButton::South)
                .unwrap()
                .target,
            GamepadButton::East.into()
        );
        assert_eq!(
            imported.profile.layers[0]
                .axis(crate::mapping::gamepad::Axis::LeftStick)
                .stick()
                .inner_deadzone,
            12.0
        );
        assert_eq!(
            imported.profile.layers[0]
                .binding(GamepadButton::West)
                .unwrap()
                .target,
            Target::Plugin {
                plugin: plugin.clone()
            }
        );
        assert_eq!(
            imported.profile.layers[0]
                .binding(GamepadButton::East)
                .unwrap()
                .target,
            Target::Keyboard { keyboard: Key::N }
        );
        assert_eq!(
            Snapshot::read(&directory, model).unwrap().profile,
            imported.profile
        );
        assert_eq!(fs::read_to_string(&source).unwrap(), content);
        assert_eq!(fs::read_to_string(&original.path).unwrap(), original_text);
        for (id, catalog) in &original.settings.devices {
            if id != model.id {
                assert_eq!(&imported.settings.devices[id], catalog);
            }
        }
        let occupied = directory.join(model.id).join("default (3).yaml");
        fs::write(&occupied, "未登记文件").unwrap();
        let repeated = imported.import(&directory, &source).unwrap();
        assert_eq!(
            repeated.settings.devices[model.id].active,
            "default (4).yaml"
        );
        assert_eq!(fs::read_to_string(&occupied).unwrap(), "未登记文件");
        assert!(original.import(&directory, &source).is_err());
    }
    let active = Snapshot::read(&directory, edge).unwrap();
    let future = content.replace("device: dualsense_edge\n", "device: future_device\n");
    fs::write(&source, &future).unwrap();
    let imported_future = active.import(&directory, &source).unwrap();
    assert_eq!(
        imported_future.profile,
        Profile::parse_for_device(&content, edge).unwrap()
    );
    assert!(
        fs::read_to_string(&imported_future.path)
            .unwrap()
            .contains("device: dualsense_edge\n")
    );
    let legacy = content.replace("device: dualsense_edge\n", "");
    fs::write(&source, &legacy).unwrap();
    let imported_legacy = imported_future.import(&directory, &source).unwrap();
    assert_eq!(imported_legacy.profile, imported_future.profile);
    assert!(
        fs::read_to_string(&imported_legacy.path)
            .unwrap()
            .contains("device: dualsense_edge\n")
    );
    let active = imported_legacy;
    let text = fs::read_to_string(&active.path).unwrap();
    let copy = active.import(&directory, &active.path).unwrap();
    assert_eq!(
        copy.settings.devices[edge.id].active,
        "default (6) (2).yaml"
    );
    assert_eq!(fs::read_to_string(&active.path).unwrap(), text);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn invalid_import_and_failed_publish_leave_existing_files_unchanged() {
    let root = std::env::temp_dir().join(format!(
        "padnorm-invalid-import-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let settings_path = root.join("settings.yaml");
    let settings = Settings::load_at(&settings_path).unwrap();
    let device = models::find("dualsense_edge").unwrap();
    load_active(&root, &settings, device).unwrap();
    let snapshot = Snapshot::read(&root, device).unwrap();
    let settings_text = fs::read_to_string(&settings_path).unwrap();
    let active_text = fs::read_to_string(&snapshot.path).unwrap();
    let source = root.join("invalid.yaml");
    for content in [
        "layers: [",
        "layers: [{}, {}, {}, {}]\nlayers: [{}, {}, {}, {}]",
    ] {
        fs::write(&source, content).unwrap();
        assert!(snapshot.import(&root, &source).is_err());
        assert_eq!(fs::read_to_string(&source).unwrap(), content);
        assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
        assert_eq!(fs::read_to_string(&snapshot.path).unwrap(), active_text);
        assert!(!root.join(device.id).join("invalid.yaml").exists());
    }
    assert!(snapshot.import(&root, &root.join("missing.yaml")).is_err());
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        fs::write(&source, Profile::for_device(device).to_yaml().unwrap()).unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&settings_path)
            .unwrap();
        assert!(snapshot.import(&root, &source).is_err());
        assert!(!root.join(device.id).join("invalid.yaml").exists());
        assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
        assert_eq!(Snapshot::read(&root, device).unwrap().path, snapshot.path);
        drop(lock);
    }
    fs::remove_dir_all(root).unwrap();
}
