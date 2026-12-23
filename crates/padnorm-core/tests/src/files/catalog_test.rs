#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use padnorm_gamepad::models;
use padnorm_plugin_api::ConfigValue;

use super::*;
use crate::mapping::GamepadButton;
use crate::mapping::Target;
use crate::mapping::keyboard::Key;
use crate::plugins::PluginItemRef;

fn device() -> &'static DeviceDefinition {
    padnorm_gamepad::models::find("dualsense_edge").unwrap()
}

fn assert_only_catalog_changed(path: &Path, mut before: Settings, snapshot: &Snapshot) {
    before
        .devices
        .insert(snapshot.device.id.into(), snapshot.catalog.clone());
    assert_eq!(Settings::read_existing_at(path).unwrap(), before);
}

#[test]
fn editor_delete_keeps_active_profile_valid_and_rolls_back_failed_file_removal() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-delete-{}-{unique}", std::process::id()));
    let settings_path = directory.join("settings.yaml");
    let settings = Settings::load_at(&settings_path).unwrap();
    let model = device();
    load_active(&directory, &settings, model).unwrap();
    let original = Snapshot::read(&directory, model).unwrap();
    assert!(original.delete(&directory, "default.yaml").is_err());
    assert!(original.delete(&directory, "../越界.yaml").is_err());
    let active = original.create(&directory, "待删除").unwrap();
    let fallback = directory.join(model.id).join("default.yaml");
    let default_text = fs::read_to_string(&fallback).unwrap();
    fs::write(&fallback, "layers: [").unwrap();
    let settings_text = fs::read_to_string(&settings_path).unwrap();
    assert!(active.delete(&directory, "待删除.yaml").is_err());
    assert!(active.path.exists());
    assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
    fs::write(&fallback, &default_text).unwrap();
    let deleted = active.delete(&directory, "待删除.yaml").unwrap();
    assert!(!active.path.exists());
    assert_eq!(deleted.path, fallback);
    assert_eq!(deleted.catalog.profiles, ["default.yaml"]);
    assert_only_catalog_changed(&settings_path, settings, &deleted);
    assert!(active.delete(&directory, "default.yaml").is_err());

    let inactive = deleted
        .create(&directory, "非激活")
        .unwrap()
        .activate(&directory, "default.yaml")
        .unwrap();
    let path = directory.join(model.id).join("非激活.yaml");
    // 用同名目录模拟文件无法删除；失败时目录索引必须恢复原文。
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let settings_text = fs::read_to_string(&settings_path).unwrap();
    assert!(inactive.delete(&directory, "非激活.yaml").is_err());
    assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
    fs::remove_dir(&path).unwrap();
    fs::write(&path, "损坏配置也应能从非激活列表删除").unwrap();
    let deleted = inactive.delete(&directory, "非激活.yaml").unwrap();
    assert_eq!(deleted.path, fallback);
    assert!(!path.exists());
    assert_eq!(Snapshot::read(&directory, model).unwrap().path, fallback);
    Snapshot::read(&directory, device())
        .unwrap()
        .create(&directory, "唯一配置")
        .unwrap();
    fs::remove_file(&fallback).unwrap();
    let only = Snapshot::read(&directory, device()).unwrap();
    assert!(only.delete(&directory, "唯一配置.yaml").is_err());
    let second = only.create(&directory, "另一配置").unwrap();
    let restored = second.delete(&directory, "另一配置.yaml").unwrap();
    assert_eq!(restored.path, only.path);
    let added = restored.create(&directory, "default.YAML").unwrap();
    assert_eq!(added.catalog.profiles, ["default.YAML", "唯一配置.yaml"]);
    assert_eq!(
        added.activate(&directory, "唯一配置.yaml").unwrap().path,
        only.path
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn only_startup_restores_default_after_recreating_the_model_directory() {
    let directory = std::env::temp_dir().join(format!("padnorm-recreate-{}", std::process::id()));
    let settings_path = Settings::path_in(&directory);
    let mut settings = Settings::load_at(&settings_path).unwrap();
    let model = device();
    let original = load_startup(&directory, &mut settings, model).unwrap();
    fs::remove_dir_all(directory.join(model.id)).unwrap();
    let target = original.create(&directory, "目标").unwrap();
    assert_eq!(target.catalog.profiles, ["目标.yaml"]);
    assert!(!original.path.exists());

    let mut settings = Settings::load_at(&settings_path).unwrap();
    let restarted = load_startup(&directory, &mut settings, model).unwrap();
    assert_eq!(restarted.catalog.profiles, ["default.yaml", "目标.yaml"]);
    assert_eq!(restarted.path, target.path);
    assert_eq!(read_at(&original.path).unwrap().1, Profile::default());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn activating_an_empty_or_damaged_profile_repairs_only_the_target() {
    let root = std::env::temp_dir().join(format!("padnorm-activate-repair-{}", std::process::id()));
    let settings_path = Settings::path_in(&root);
    let mut settings = Settings::load_at(&settings_path).unwrap();
    let model = models::find("dualsense").unwrap();
    let original = load_startup(&root, &mut settings, model).unwrap();
    let mut edited = original.profile.clone();
    edited.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .turbo = true;
    let original = original.save(&root, &edited).unwrap();

    let path = original.path.with_file_name("222.yaml");
    fs::write(&path, "").unwrap();
    let activated = original.activate(&root, "222.yaml").unwrap();
    assert_eq!(activated.profile, Profile::default());
    assert_eq!(activated.profile_text, read_text(&path).unwrap());
    assert_eq!(
        Settings::read_existing_at(&settings_path).unwrap().devices[model.id].active,
        "222.yaml"
    );

    let original = activated.activate(&root, "default.yaml").unwrap();
    let mut target = Profile::default();
    target.layers[0]
        .binding_mut(GamepadButton::West)
        .unwrap()
        .turbo = true;
    target.layers[3]
        .binding_mut(GamepadButton::East)
        .unwrap()
        .toggle = true;
    let broken = target.to_yaml().unwrap().replacen(
        "kind: stick\n",
        "kind: stick\n        touch: null\n        press: null\n",
        1,
    );
    assert!(Profile::parse(&broken).is_err());
    fs::write(&path, &broken).unwrap();
    let activated = original.activate(&root, "222.yaml").unwrap();
    assert_eq!(activated.profile, target);
    assert_eq!(read_at(&path).unwrap().1, target);
    assert_eq!(read_at(&original.path).unwrap().1, edited);
    let backups = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "bac"))
        .map(|path| read_text(&path).unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(backups, [String::new(), broken].into());

    // 删除文件头和首层开头。保留的按键与后三层必须仍然属于各自原来的层。
    let mut expected = Profile::default();
    expected.layers[0]
        .binding_mut(GamepadButton::North)
        .unwrap()
        .turbo = true;
    expected.layers[3]
        .binding_mut(GamepadButton::West)
        .unwrap()
        .toggle = true;
    let yaml = expected.to_yaml().unwrap();
    let tail = &yaml[yaml.find("    north:").unwrap()..];
    let damaged =
        format!("touchpad_split:\n      toggle: false\n      pass_through_shift: false\n{tail}");
    fs::write(&original.path, &damaged).unwrap();
    let restored = activated.activate(&root, "default.yaml").unwrap();
    assert_eq!(restored.profile, expected);
    assert_eq!(read_text(&restored.path).unwrap(), yaml);
    assert_eq!(read_at(&path).unwrap().1, target);
    assert!(Profile::repair(tail.split_once("- buttons:").unwrap().1).is_err());

    // 完整删除第二层，剩下的三层仍是合法 YAML，但不能把最后一层的映射前移。
    let offsets: Vec<_> = yaml.match_indices("- buttons:\n").map(|(i, _)| i).collect();
    let mut missing = yaml.clone();
    missing.replace_range(offsets[1]..offsets[2], "");
    fs::write(&restored.path, &missing).unwrap();
    assert_eq!(restored.refresh(&root).unwrap().profile, expected);
    assert_eq!(read_text(&restored.path).unwrap(), yaml);
    fs::write(&path, &missing).unwrap();
    assert!(restored.activate(&root, "222.yaml").is_err());
    assert_eq!(read_text(&path).unwrap(), missing);
    assert_eq!(Snapshot::read(&root, model).unwrap().path, restored.path);
    assert_eq!(
        fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(
                |entry| entry.path().extension().is_some_and(|ext| ext == "bac")
                    && read_text(&entry.path()).unwrap() == missing
            )
            .count(),
        2
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn invalid_active_bytes_do_not_block_switch_create_or_import() {
    let root = std::env::temp_dir().join(format!("padnorm-invalid-active-{}", std::process::id()));
    let settings_path = Settings::path_in(&root);
    let settings = Settings::load_at(&settings_path).unwrap();
    let default = load_active(&root, &settings, device()).unwrap();
    let bad = [0xff, 0xfe, 0, 65];
    let active = default.create(&root, "B").unwrap();
    fs::write(&active.path, bad).unwrap();
    assert!(active.refresh(&root).is_err());
    assert!(active.delete(&root, "B.yaml").is_err());
    assert!(active.save(&root, &active.profile).is_err());
    let switched = active.activate(&root, "default.yaml").unwrap();
    assert_eq!(switched.path, default.path);
    assert_eq!(fs::read(&active.path).unwrap(), bad);
    assert!(active.activate(&root, "default.yaml").is_err());

    fs::write(&switched.path, bad).unwrap();
    let created = switched.create(&root, "C").unwrap();
    assert_eq!(fs::read(&switched.path).unwrap(), bad);
    let source = root.join("导入.yaml");
    fs::copy(&created.path, &source).unwrap();
    fs::write(&created.path, bad).unwrap();
    let imported = created.import(&root, &source).unwrap();
    assert_eq!(fs::read(&created.path).unwrap(), bad);
    assert_eq!(imported.catalog.active, "导入.yaml");
    assert_eq!(Snapshot::read(&root, device()).unwrap().path, imported.path);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn startup_replaces_only_the_unrecoverable_active_profile_after_backup() {
    let root = std::env::temp_dir().join(format!("padnorm-startup-reset-{}", std::process::id()));
    let settings_path = Settings::path_in(&root);
    let mut settings = Settings::load_at(&settings_path).unwrap();
    let original = load_startup(&root, &mut settings, device()).unwrap();
    let mut edited = original.profile.clone();
    edited.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .turbo = true;
    let original = original.save(&root, &edited).unwrap();
    let active = original.create(&root, "B").unwrap();
    settings = Settings::read_existing_at(&settings_path).unwrap();
    for bad in [
        b"\xff\xfe\x00".as_slice(),
        b"layers: [",
        b"layers: [{}, {}, {}]",
    ] {
        fs::write(&active.path, bad).unwrap();
        let restored = load_startup(&root, &mut settings, device()).unwrap();
        assert_eq!(restored.path, active.path);
        assert_eq!(restored.profile, Profile::default());
        assert_eq!(read_at(&active.path).unwrap().1, restored.profile);
        assert_eq!(read_text(&original.path).unwrap(), original.profile_text);
        assert!(
            fs::read_dir(active.path.parent().unwrap())
                .unwrap()
                .flatten()
                .any(
                    |entry| entry.path().extension().is_some_and(|ext| ext == "bac")
                        && fs::read(entry.path()).unwrap() == bad
                )
        );
    }
    assert_eq!(
        Settings::read_existing_at(&settings_path).unwrap().devices[device().id].active,
        "B.yaml"
    );
    let default = active.activate(&root, "default.yaml").unwrap();
    settings = Settings::read_existing_at(&settings_path).unwrap();
    fs::write(&default.path, [0xff]).unwrap();
    let restored = load_startup(&root, &mut settings, device()).unwrap();
    assert_eq!(restored.path, default.path);
    assert_eq!(restored.profile, Profile::default());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn editor_creates_profiles_without_overwriting_files_or_other_device_catalogs() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-create-{}-{unique}", std::process::id()));
    let settings_path = directory.join("settings.yaml");
    let settings = Settings::load_at(&settings_path).unwrap();
    let model = device();
    load_active(&directory, &settings, model).unwrap();
    let original = Snapshot::read(&directory, model).unwrap();
    let settings_text = fs::read_to_string(&settings_path).unwrap();
    for name in [
        "",
        "  ",
        "../越界",
        "CON",
        "default",
        "DEFAULT.YAML",
        ".yaml",
    ] {
        assert!(original.create(&directory, name).is_err(), "{name}");
        assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
    }
    let existing = directory.join(model.id).join("已有.yaml");
    fs::write(&existing, "保留未登记文件").unwrap();
    assert!(original.create(&directory, "已有").is_err());
    assert_eq!(fs::read_to_string(&existing).unwrap(), "保留未登记文件");
    assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
    let created = original.create(&directory, "  精准瞄准  ").unwrap();
    assert_eq!(created.catalog.active, "精准瞄准.yaml");
    assert_eq!(created.profile, Profile::default());
    assert_eq!(
        Snapshot::read(&directory, model).unwrap().path,
        created.path
    );
    assert_only_catalog_changed(&settings_path, settings, &created);
    // 旧快照不能新增或覆盖；重新读取后才能继续切换。
    assert!(original.create(&directory, "过期").is_err());
    assert!(!directory.join(model.id).join("过期.yaml").exists());
    let restored = created.activate(&directory, "default.yaml").unwrap();
    assert!(restored.create(&directory, "精准瞄准.YAML").is_err());
    assert_eq!(
        restored.catalog.profiles,
        ["default.yaml", "已有.yaml", "精准瞄准.yaml"]
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn moving_profiles_keeps_default_first_and_only_changes_catalog_order() {
    let directory =
        std::env::temp_dir().join(format!("padnorm-catalog-order-{}", std::process::id()));
    let settings_path = directory.join("settings.yaml");
    let model = device();
    let settings = Settings::load_at(&settings_path).unwrap();
    load_active(&directory, &settings, model).unwrap();
    Snapshot::read(&directory, model)
        .unwrap()
        .create(&directory, "A")
        .unwrap()
        .create(&directory, "B")
        .unwrap()
        .create(&directory, "C")
        .unwrap();
    let mut reordered = Settings::current_at(&settings_path).unwrap();
    let catalog = reordered.devices.get_mut(model.id).unwrap();
    catalog.profiles.rotate_left(1);
    catalog.profiles[3] = "DEFAULT.yaml".into();
    fs::write(&settings_path, serde_saphyr::to_string(&reordered).unwrap()).unwrap();
    let mut normalized = Settings::reload_at(&settings_path).unwrap();
    assert_eq!(
        normalized.devices[model.id].profiles,
        ["DEFAULT.yaml", "A.yaml", "B.yaml", "C.yaml"]
    );

    let snapshot = Snapshot::read(&directory, model).unwrap();
    normalized.devices.get_mut(model.id).unwrap().profiles[0] = "default.yaml".into();
    assert_eq!(snapshot.catalog, normalized.devices[model.id]);
    // 排序与映射文件内容无关，外部编辑后仍可提交目录顺序。
    let active_text = format!("{}\n# 外部编辑\n", read_text(&snapshot.path).unwrap());
    fs::write(&snapshot.path, &active_text).unwrap();
    let moved = snapshot
        .move_profile(&directory, "A.yaml", "C.yaml")
        .unwrap();
    let settings = Settings::parse(&read_text(&settings_path).unwrap()).unwrap();
    assert_eq!(
        settings.devices[model.id].profiles,
        ["default.yaml", "B.yaml", "C.yaml", "A.yaml"]
    );
    assert_eq!(settings.devices[model.id].active, "C.yaml");
    assert_eq!(moved.path, snapshot.path);
    assert_eq!(moved.profile, snapshot.profile);
    assert_eq!(read_text(&moved.path).unwrap(), active_text);
    let mut draft = snapshot.profile.clone();
    draft.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let saved = snapshot.save(&directory, &draft).unwrap();
    assert_eq!(saved.profile, draft);
    assert_eq!(saved.catalog, settings.devices[model.id]);
    assert!(
        snapshot
            .move_profile(&directory, "B.yaml", "C.yaml")
            .is_err()
    );
    assert_eq!(
        moved
            .move_profile(&directory, "A.yaml", "DEFAULT.yaml")
            .unwrap()
            .catalog,
        settings.devices[model.id]
    );
    let moved = moved.move_profile(&directory, "A.yaml", "B.yaml").unwrap();
    assert_eq!(moved.catalog, normalized.devices[model.id]);
    assert_eq!(
        Settings::read_existing_at(&settings_path).unwrap(),
        normalized
    );
    fs::write(moved.path.with_file_name("😭.yaml"), "未激活").unwrap();
    fs::remove_file(moved.path.with_file_name("B.yaml")).unwrap();
    let moved = moved.move_profile(&directory, "A.yaml", "C.yaml").unwrap();
    assert_eq!(
        moved.catalog.profiles,
        ["default.yaml", "C.yaml", "A.yaml", "😭.yaml"]
    );
    assert_eq!(
        Snapshot::read(&directory, model).unwrap().catalog,
        moved.catalog
    );

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn profile_menu_operations_preserve_content_active_selection_and_existing_files() {
    let suggested_copy_name = |stem: &str| format!("{stem}-copy");
    let root = std::env::temp_dir().join(format!(
        "padnorm-profile-menu-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let settings_path = root.join("settings.yaml");
    let settings = Settings::load_at(&settings_path).unwrap();
    let model = device();
    load_active(&root, &settings, model).unwrap();
    let original = Snapshot::read(&root, model).unwrap();
    let created = original.create(&root, "原件").unwrap();
    let mut edited = created.profile.clone();
    edited.layers[0]
        .binding_mut(GamepadButton::Misc6)
        .unwrap()
        .turbo = true;
    let saved = created.save(&root, &edited).unwrap();
    let content = format!(
        "# 保留注释和映射\n{}",
        fs::read_to_string(&saved.path).unwrap()
    );
    fs::write(&saved.path, &content).unwrap();
    let saved = Snapshot::read(&root, model).unwrap();
    let copied = saved.copy(&root, "原件.yaml", suggested_copy_name).unwrap();
    assert_eq!(copied.path, saved.path);
    let copy_name = copied.catalog.profiles.last().unwrap().clone();
    let copy_path = root.join(model.id).join(&copy_name);
    assert_eq!(fs::read_to_string(&copy_path).unwrap(), content);
    let copied_twice = copied
        .copy(&root, "原件.yaml", suggested_copy_name)
        .unwrap();
    assert_ne!(copied_twice.catalog.profiles.last().unwrap(), &copy_name);
    assert_eq!(fs::read_to_string(&copy_path).unwrap(), content);
    let renamed = copied_twice.rename(&root, &copy_name, "副本改名").unwrap();
    assert_eq!(renamed.path, saved.path);
    assert!(!copy_path.exists());
    let renamed_path = root.join(model.id).join("副本改名.yaml");
    assert_eq!(fs::read_to_string(&renamed_path).unwrap(), content);
    let renamed = renamed.rename(&root, "原件.yaml", "Active").unwrap();
    assert_eq!(renamed.path, root.join(model.id).join("Active.yaml"));
    assert!(!saved.path.exists());
    let renamed = renamed.rename(&root, "Active.yaml", "ACTIVE").unwrap();
    assert_eq!(renamed.catalog.active, "ACTIVE.yaml");
    assert_eq!(fs::read_to_string(&renamed.path).unwrap(), content);
    let existing = root.join(model.id).join("未登记.yaml");
    fs::write(&existing, "不能覆盖").unwrap();
    let settings_text = fs::read_to_string(&settings_path).unwrap();
    for name in ["", "../越界", "CON", "default", "副本改名", "未登记"] {
        assert!(
            renamed.rename(&root, "ACTIVE.yaml", name).is_err(),
            "{name}"
        );
        assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
        assert_eq!(fs::read_to_string(&renamed.path).unwrap(), content);
    }
    assert!(renamed.rename(&root, "default.yaml", "新默认").is_err());
    assert_eq!(fs::read_to_string(&existing).unwrap(), "不能覆盖");
    for name in ["../越界.yaml", "未登记.yaml"] {
        assert!(renamed.copy(&root, name, suggested_copy_name).is_err());
        assert!(renamed.reset(&root, name).is_err());
    }
    let reset = renamed.reset(&root, "副本改名.yaml").unwrap();
    assert_eq!(reset.profile, edited);
    assert_eq!(read_at(&renamed_path).unwrap().1, Profile::default());
    let reset = reset.reset(&root, "ACTIVE.yaml").unwrap();
    assert_eq!(reset.profile, Profile::default());
    assert!(renamed.rename(&root, "ACTIVE.yaml", "过期操作").is_err());
    assert!(
        renamed
            .copy(&root, "ACTIVE.yaml", suggested_copy_name)
            .is_err()
    );
    assert!(!root.join(model.id).join("过期操作.yaml").exists());
    let copied_default = reset
        .copy(&root, "default.yaml", suggested_copy_name)
        .unwrap();
    assert_eq!(copied_default.path, reset.path);
    assert_only_catalog_changed(&settings_path, settings, &copied_default);
    assert!(root.starts_with(std::env::temp_dir()));
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn rename_rolls_back_when_settings_cannot_be_published_or_source_cannot_be_removed() {
    use padnorm_platform::filesystem::test_support::protect_file;

    let root = std::env::temp_dir().join(format!(
        "padnorm-rename-rollback-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let settings_path = root.join("settings.yaml");
    let settings = Settings::load_at(&settings_path).unwrap();
    load_active(&root, &settings, device()).unwrap();
    let saved = Snapshot::read(&root, device())
        .unwrap()
        .create(&root, "原件")
        .unwrap();
    let baseline = fs::read_to_string(&settings_path).unwrap();
    let content = fs::read_to_string(&saved.path).unwrap();
    for locked_path in [&settings_path, &saved.path] {
        let lock = protect_file(locked_path).unwrap();
        assert!(saved.rename(&root, "原件.yaml", "改名").is_err());
        assert_eq!(fs::read_to_string(&settings_path).unwrap(), baseline);
        assert_eq!(Snapshot::read(&root, device()).unwrap().path, saved.path);
        assert_eq!(fs::read_to_string(&saved.path).unwrap(), content);
        assert!(!root.join(device().id).join("改名.yaml").exists());
        drop(lock);
    }
    assert!(root.starts_with(std::env::temp_dir()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn editor_save_and_switch_preserve_invalid_or_externally_changed_files() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-editor-{}-{unique}", std::process::id()));
    let settings_path = directory.join("settings.yaml");
    let mut settings = Settings::load_at(&settings_path).unwrap();
    load_active(&directory, &settings, device()).unwrap();
    let original = Snapshot::read(&directory, device()).unwrap();
    let mut edited = original.profile.clone();
    edited.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let saved = original.save(&directory, &edited).unwrap();
    assert_eq!(
        Snapshot::read(&directory, device()).unwrap().profile,
        edited
    );

    let mut invalid = edited.clone();
    invalid.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .inner_deadzone = invalid.layers[0]
        .axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick()
        .outer_deadzone;
    assert!(saved.save(&directory, &invalid).is_err());
    assert_eq!(fs::read_to_string(&saved.path).unwrap(), saved.profile_text);

    // 外部修改同一激活文件的不同字段：保存三方合并，草稿与外部改动都保留（草稿优先）。
    let mut external_profile = saved.profile.clone();
    external_profile.layers[0]
        .binding_mut(GamepadButton::North)
        .unwrap()
        .target = GamepadButton::West.into();
    let external = format!("# 外部编辑\n{}", external_profile.to_yaml().unwrap());
    fs::write(&saved.path, &external).unwrap();
    let mut draft = saved.profile.clone();
    draft.layers[0]
        .binding_mut(GamepadButton::West)
        .unwrap()
        .target = GamepadButton::North.into();
    let merged = saved.save(&directory, &draft).unwrap();
    let layer = &merged.profile.layers[0];
    assert_eq!(
        layer.binding(GamepadButton::South).unwrap().target,
        GamepadButton::East.into()
    );
    assert_eq!(
        layer.binding(GamepadButton::North).unwrap().target,
        GamepadButton::West.into()
    );
    assert_eq!(
        layer.binding(GamepadButton::West).unwrap().target,
        GamepadButton::North.into()
    );
    let merged_text = fs::read_to_string(&saved.path).unwrap();
    assert_eq!(merged_text, merged.profile_text);
    // 原子替换入口自身也必须拒绝过期原文，并清理未使用的临时文件。
    assert!(
        save_file(
            &saved.path,
            "新内容",
            WriteMode::IfUnchanged("过期内容".as_bytes())
        )
        .is_err()
    );
    assert_eq!(fs::read_to_string(&saved.path).unwrap(), merged_text);
    assert_eq!(
        fs::read_dir(saved.path.parent().unwrap()).unwrap().count(),
        1
    );

    settings.restore_mapping = false;
    settings
        .devices
        .get_mut(device().id)
        .unwrap()
        .profiles
        .push("自定义.yaml".into());
    Settings::update_at(&settings_path, |current| {
        *current = settings.clone();
        Ok(())
    })
    .unwrap();
    let current = Snapshot::read(&directory, device()).unwrap();
    let settings_text = fs::read_to_string(&settings_path).unwrap();
    assert!(current.activate(&directory, "未登记.yaml").is_err());
    assert!(current.activate(&directory, "自定义.yaml").is_err());
    let custom = directory.join(device().id).join("自定义.yaml");
    fs::write(&custom, "buttons: [").unwrap();
    assert!(current.activate(&directory, "自定义.yaml").is_err());
    assert_eq!(read_text(&custom).unwrap(), "buttons: [");
    assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);

    fs::write(
        &custom,
        serde_saphyr::to_string(&Profile::default()).unwrap(),
    )
    .unwrap();
    // 外部先切换激活项，刻意保持应用内缓存为旧值。
    let mut external = Settings::parse(&settings_text).unwrap();
    external.devices.get_mut(device().id).unwrap().active = "自定义.yaml".into();
    fs::write(&settings_path, serde_saphyr::to_string(&external).unwrap()).unwrap();
    assert_eq!(
        Settings::current_at(&settings_path).unwrap().devices[device().id].active,
        "default.yaml"
    );
    assert!(current.save(&directory, &Profile::default()).is_err());
    assert_eq!(fs::read_to_string(&saved.path).unwrap(), merged_text);
    fs::write(&settings_path, &settings_text).unwrap();

    let active = current.activate(&directory, "自定义.yaml").unwrap();
    assert_eq!(active.path, custom);
    assert!(
        !Settings::read_existing_at(&settings_path)
            .unwrap()
            .restore_mapping
    );
    assert_eq!(active.profile, Profile::default());
    assert_eq!(Snapshot::read(&directory, device()).unwrap().path, custom);
    // 切换之后旧编辑基线不能再保存旧活动文件（结构性冲突仍拒绝）。
    assert!(current.save(&directory, &Profile::default()).is_err());
    assert_eq!(fs::read_to_string(&saved.path).unwrap(), merged_text);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn profile_index_commit_and_rollback_reject_stale_catalogs() {
    let root = std::env::temp_dir().join(format!(
        "padnorm-profile-index-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = root.join("settings.yaml");
    let settings = Settings::load_at(&path).unwrap();
    load_active(&root, &settings, device()).unwrap();
    let baseline = Snapshot::read(&root, device()).unwrap();
    let mut first = baseline.check_current(&root).unwrap();
    let mut second = baseline.check_current(&root).unwrap();
    for (snapshot, name) in [(&mut first, "first.yaml"), (&mut second, "second.yaml")] {
        snapshot.catalog.profiles.push(name.into());
        snapshot.catalog.active = name.into();
        save_file(
            &root.join(device().id).join(name),
            &baseline.profile.to_yaml().unwrap(),
            WriteMode::CreateNew,
        )
        .unwrap();
    }
    // 两份快照均在提交前取得；第二次写入只能在写锁内发现基线已经变化。
    let applied = first.publish_active(&root).unwrap();
    let content = fs::read_to_string(&path).unwrap();
    assert!(second.publish_active(&root).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), content);
    assert_eq!(
        Settings::current_at(&path).unwrap().devices[device().id],
        applied.catalog
    );
    let previous = applied.catalog;
    let mut latest = previous.clone();
    latest.profiles.push("later.yaml".into());
    Settings::save_device_profiles_at(&path, device().id, &previous, &latest).unwrap();
    // 删除失败后的回滚同样不能覆盖已经成功提交的后续修改。
    let content = fs::read_to_string(&path).unwrap();
    assert!(
        Settings::save_device_profiles_at(&path, device().id, &previous, &baseline.catalog)
            .is_err()
    );
    assert_eq!(
        Settings::current_at(&path).unwrap().devices[device().id],
        latest
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), content);
    assert!(root.starts_with(std::env::temp_dir()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn editor_keeps_other_device_activation_when_saving_and_switching() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-editor-models-{}-{unique}",
        std::process::id()
    ));
    let settings_path = directory.join("settings.yaml");
    let mut settings = Settings::load_at(&settings_path).unwrap();
    let edge = device();
    let standard = padnorm_gamepad::models::find("dualsense").unwrap();
    for model in [edge, standard] {
        let profile = load_active(&directory, &settings, model).unwrap().profile;
        settings
            .devices
            .get_mut(model.id)
            .unwrap()
            .profiles
            .push("custom.yaml".into());
        fs::write(
            directory.join(model.id).join("custom.yaml"),
            serde_saphyr::to_string(&profile).unwrap(),
        )
        .unwrap();
    }
    Settings::update_at(&settings_path, |current| {
        *current = settings.clone();
        Ok(())
    })
    .unwrap();

    let original = Snapshot::read(&directory, edge).unwrap();
    let mut edited = original.profile.clone();
    edited.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let other = Snapshot::read(&directory, standard)
        .unwrap()
        .activate(&directory, "custom.yaml")
        .unwrap();
    let saved = original.save(&directory, &edited).unwrap();
    assert_eq!(
        Settings::read_existing_at(&settings_path).unwrap().devices[standard.id].active,
        "custom.yaml"
    );
    assert_eq!(Snapshot::read(&directory, edge).unwrap().profile, edited);
    assert_eq!(
        Snapshot::read(&directory, standard).unwrap().path,
        other.path
    );

    let other = other.activate(&directory, "default.yaml").unwrap();
    let activated = saved.activate(&directory, "custom.yaml").unwrap();
    let mut settings = Settings::read_existing_at(&settings_path).unwrap();
    assert_eq!(settings.devices[standard.id].active, "default.yaml");
    assert_eq!(activated.catalog.active, "custom.yaml");
    assert_eq!(
        Snapshot::read(&directory, standard).unwrap().path,
        other.path
    );
    // 排序中不存在的文件不会被带回，手动复制的文件可直接切换，保存不受影响。
    settings
        .devices
        .get_mut(edge.id)
        .unwrap()
        .profiles
        .push("another.yaml".into());
    fs::write(
        &settings_path,
        format!(
            "# 外部编辑\n{}",
            serde_saphyr::to_string(&settings).unwrap()
        ),
    )
    .unwrap();
    fs::copy(
        &activated.path,
        activated.path.with_file_name("手动复制.yaml"),
    )
    .unwrap();
    let saved = activated.save(&directory, &edited).unwrap();
    assert_eq!(
        saved.catalog.profiles,
        ["default.yaml", "custom.yaml", "手动复制.yaml"]
    );
    let switched = saved.activate(&directory, "手动复制.yaml").unwrap();
    let disk = Settings::parse(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(disk.devices[edge.id], switched.catalog);
    assert_eq!(disk.devices[standard.id], settings.devices[standard.id]);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn active_profiles_and_device_directories_stay_separate() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-catalog-{}-{unique}", std::process::id()));
    let mut settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    let mut custom = Profile::default();
    custom.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let yaml = format!(
        "# 自定义映射\n{}",
        serde_saphyr::to_string(&custom).unwrap()
    );
    let alternate = directory.join("dualsense_edge/custom.yaml");
    fs_kit::save_file(&alternate, &yaml, fs_kit::WriteMode::CreateNew).unwrap();
    let catalog = settings.devices.get_mut(device().id).unwrap();
    catalog.profiles.push("custom.yaml".into());
    catalog.active = "custom.yaml".into();
    assert_eq!(
        load_active(&directory, &settings, device())
            .unwrap()
            .profile,
        custom
    );
    assert!(directory.join("dualsense_edge/default.yaml").is_file());
    // 其他设备的同名配置保持独立，不由 Edge 后端解析或创建。
    settings
        .devices
        .insert("xbox_one_s".into(), Default::default());
    let xbox = directory.join("xbox_one_s/default.yaml");
    fs_kit::save_file(&xbox, "xbox: independent", fs_kit::WriteMode::CreateNew).unwrap();
    settings
        .devices
        .insert("dualsense".into(), Default::default());
    assert_eq!(
        load_active(&directory, &settings, device())
            .unwrap()
            .profile,
        custom
    );
    assert_eq!(fs::read_to_string(&xbox).unwrap(), "xbox: independent");
    assert!(!directory.join("dualsense").exists());

    settings.devices.get_mut(device().id).unwrap().active = "default.yaml".into();
    let Snapshot {
        path,
        profile: default,
        ..
    } = load_active(&directory, &settings, device()).unwrap();
    assert_eq!(path, directory.join("dualsense_edge/default.yaml"));
    assert_eq!(default, Profile::default());
    assert_eq!(fs::read_to_string(&alternate).unwrap(), yaml);
    fs::write(
        directory.join("settings.yaml"),
        serde_saphyr::to_string(&settings).unwrap(),
    )
    .unwrap();
    let standard = padnorm_gamepad::models::find("dualsense").unwrap();
    let Snapshot {
        path: standard_path,
        profile: standard_profile,
        ..
    } = load_active(&directory, &settings, standard).unwrap();
    assert_eq!(standard_path, directory.join("dualsense/default.yaml"));
    assert_eq!(standard_profile, Profile::default());
    let edge_before = fs::read_to_string(&path).unwrap();
    let snapshot = Snapshot::read(&directory, standard).unwrap();
    let mut standard_edited = snapshot.profile.clone();
    standard_edited.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::West.into();
    snapshot.save(&directory, &standard_edited).unwrap();
    assert_eq!(
        Snapshot::read(&directory, standard).unwrap().profile,
        standard_edited
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), edge_before);
    fs::remove_dir_all(directory).unwrap();
}

/// 手动编辑的外部 YAML 经保存 canonical 化与再次导入后仍保持等价。
#[test]
fn hand_edited_yaml_is_stable_through_save_and_reimport() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-hand-edit-{}-{unique}", std::process::id()));
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    load_active(&directory, &settings, device()).unwrap();
    let path = directory.join(device().id).join("default.yaml");
    let edited = r#"# 手动编辑
layers:
  - buttons:
      south: {target: {keyboard: n}, turbo: yes}
      east: {target: {plugin: {plugin: 019b6bae-8fc4-49c9-aef2-2e392d022e7e, id: 1e3}}}
    touchpads:
      first:
        left: {touch: {target: {keyboard: y}}}
        right: {}
  - {}
  - {}
  - {}
"#;
    fs::write(&path, edited).unwrap();
    let snapshot = Snapshot::read(&directory, device()).unwrap();
    let parsed = snapshot.profile.clone();
    let saved = snapshot.save(&directory, &parsed).unwrap();
    assert_eq!(saved.profile, parsed);
    assert_eq!(
        Snapshot::read(&directory, device()).unwrap().profile,
        parsed
    );
    let source = directory.join("external.yaml");
    fs::write(&source, edited).unwrap();
    let imported = saved.import(&directory, &source).unwrap();
    assert_eq!(imported.profile, parsed);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn snapshot_keeps_original_text_and_tracks_active_profile() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-fingerprint-{}-{unique}",
        std::process::id()
    ));
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    load_active(&directory, &settings, device()).unwrap();
    let snapshot = Snapshot::read(&directory, device()).unwrap();
    let path = &snapshot.path;
    let text = &snapshot.profile_text;
    let catalog = &snapshot.catalog;
    assert_eq!(*text, fs::read_to_string(path).unwrap());
    // 仅改注释：路径与索引不变，原文变化必须可比对。
    fs::write(path, format!("# 外部注释\n{text}")).unwrap();
    let commented = Snapshot::read(&directory, device()).unwrap();
    assert_eq!(&commented.path, path);
    assert_ne!(&commented.profile_text, text);
    assert_eq!(&commented.catalog, catalog);
    assert_eq!(commented.profile, snapshot.profile);
    // 激活另一文件：路径与索引同时变化。
    let created = commented.create(&directory, "副本").unwrap();
    assert_ne!(&created.path, path);
    let created_catalog = &created.catalog;
    assert_ne!(created_catalog, catalog);
    assert_eq!(created_catalog.active, "副本.yaml");
    fs::remove_dir_all(directory).unwrap();
}

/// 保存区分缺失与读取失败：缺失 CreateNew 安全重建；读取失败不得退化成无条件覆盖。
#[test]
fn save_recreates_missing_file_but_never_overwrites_on_read_failure() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-save-read-{}-{unique}", std::process::id()));
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    load_active(&directory, &settings, device()).unwrap();
    let snapshot = Snapshot::read(&directory, device()).unwrap();

    // 缺失：CreateNew 重建（不覆盖并发刚出现的文件）。
    fs::remove_file(&snapshot.path).unwrap();
    let saved = snapshot.save(&directory, &Profile::default()).unwrap();
    assert!(saved.path.exists());

    // 读取失败（路径被目录占据，非 NotFound）：报错而非覆盖，目录保持 intact。
    fs::remove_file(&saved.path).unwrap();
    fs::create_dir(&saved.path).unwrap();
    assert!(saved.save(&directory, &Profile::default()).is_err());
    assert!(saved.path.is_dir());
    fs::remove_dir(&saved.path).unwrap();
    fs::remove_dir_all(directory).unwrap();
}

/// 启动加载与 settings 一视同仁：部分损坏的 profile 抢救保留有效字段并修复落盘。
#[test]
fn startup_load_salvages_partially_corrupt_profile() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-startup-salvage-{}-{unique}",
        std::process::id()
    ));
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    load_active(&directory, &settings, device()).unwrap();
    let path = directory.join(device().id).join("default.yaml");
    let mut profile = Profile::default();
    profile.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let corrupt =
        profile
            .to_yaml()
            .unwrap()
            .replacen("inner_deadzone: 0.0", "inner_deadzone: 100.0", 1);
    fs::write(&path, &corrupt).unwrap();
    assert!(Profile::parse(&corrupt).is_err());

    // 启动抢救：South→East 保留，非法轴退默认，磁盘修复为合法配置。
    let loaded = load_active(&directory, &settings, device()).unwrap();
    assert_eq!(
        loaded.profile.layers[0]
            .binding(GamepadButton::South)
            .unwrap()
            .target,
        GamepadButton::East.into()
    );
    assert_eq!(
        loaded.profile.layers[0]
            .axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick()
            .inner_deadzone,
        0.0
    );
    assert!(Profile::parse(&fs::read_to_string(&path).unwrap()).is_ok());
    fs::remove_dir_all(directory).unwrap();
}

/// 保存遇磁盘损坏：先抢救可识别字段再与草稿三方合并，保留用户手改内容，而非草稿整份覆盖。
#[test]
fn save_salvages_corrupt_disk_and_merges_with_draft() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-save-salvage-{}-{unique}",
        std::process::id()
    ));
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    load_active(&directory, &settings, device()).unwrap();
    let snapshot = Snapshot::read(&directory, device()).unwrap();
    // 用户草稿：South→East。
    let mut draft = snapshot.profile.clone();
    draft.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    // 外部手改损坏文件：West→North 可识别 + 非法轴值使严格解析失败。
    let mut hand = snapshot.profile.clone();
    hand.layers[0]
        .binding_mut(GamepadButton::West)
        .unwrap()
        .target = GamepadButton::North.into();
    let corrupt =
        hand.to_yaml()
            .unwrap()
            .replacen("inner_deadzone: 0.0", "inner_deadzone: 100.0", 1);
    fs::write(&snapshot.path, &corrupt).unwrap();
    assert!(Profile::parse(&corrupt).is_err());

    // 保存：草稿 South→East 与手改 West→North 都保留，非法轴退默认。
    let saved = snapshot.save(&directory, &draft).unwrap();
    let backup = fs::read_dir(saved.path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "bac"))
        .unwrap();
    assert_eq!(fs::read_to_string(backup).unwrap(), corrupt);
    let layer = &saved.profile.layers[0];
    assert_eq!(
        layer.binding(GamepadButton::South).unwrap().target,
        GamepadButton::East.into()
    );
    assert_eq!(
        layer.binding(GamepadButton::West).unwrap().target,
        GamepadButton::North.into()
    );
    assert_eq!(
        layer
            .axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick()
            .inner_deadzone,
        0.0
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn import_preserves_sources_and_avoids_existing_files() {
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
    let model = device();
    let mut profile = Profile::default();
    let plugin: crate::plugins::ButtonTarget =
        serde_saphyr::from_str("{plugin: 019b6bae-8fc4-49c9-aef2-2e392d022e7e, id: n}").unwrap();
    for layer in &mut profile.layers {
        layer.binding_mut(GamepadButton::South).unwrap().target = GamepadButton::East.into();
        layer.binding_mut(GamepadButton::East).unwrap().target =
            Target::Keyboard { keyboard: Key::N };
        layer.binding_mut(GamepadButton::West).unwrap().target = Target::Plugin {
            plugin: plugin.clone(),
        };
        layer
            .binding_mut(GamepadButton::LeftPaddle1)
            .unwrap()
            .target = GamepadButton::North.into();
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
    fs::write(&source, &content).unwrap();
    load_active(&directory, &settings, model).unwrap();
    let original = Snapshot::read(&directory, model).unwrap();
    let original_text = fs::read_to_string(&original.path).unwrap();
    let imported = original.import(&directory, &source).unwrap();
    assert_eq!(imported.catalog.active, "default (2).yaml");
    assert_eq!(imported.profile, profile);
    let imported_text = fs::read_to_string(&imported.path).unwrap();
    assert!(!imported_text.contains("unknown: true"));
    assert_eq!(
        Snapshot::read(&directory, model).unwrap().profile,
        imported.profile
    );
    assert_eq!(fs::read_to_string(&source).unwrap(), content);
    assert_eq!(fs::read_to_string(&original.path).unwrap(), original_text);
    assert_only_catalog_changed(&Settings::path_in(&directory), settings, &imported);
    let occupied = directory.join(model.id).join("default (3).yaml");
    fs::write(&occupied, "未登记文件").unwrap();
    let active = imported.import(&directory, &source).unwrap();
    assert_eq!(active.catalog.active, "default (4).yaml");
    assert_eq!(fs::read_to_string(&occupied).unwrap(), "未登记文件");
    assert!(original.import(&directory, &source).is_err());
    let text = fs::read_to_string(&active.path).unwrap();
    let copy = active.import(&directory, &active.path).unwrap();
    assert_eq!(copy.catalog.active, "default (4) (2).yaml");
    assert_eq!(fs::read_to_string(&active.path).unwrap(), text);

    let occupied = directory.join(model.id).join("Ä.yaml");
    fs::write(&occupied, "保留原文").unwrap();
    let source = root.join("ä.yaml");
    fs::write(&source, &content).unwrap();
    let imported = copy.import(&directory, &source).unwrap();
    assert_eq!(imported.catalog.active, "ä (2).yaml");
    let copied = imported
        .copy(&directory, "ä (2).yaml", |_| "Ä".into())
        .unwrap();
    assert_eq!(copied.catalog.profiles.last().unwrap(), "Ä (3).yaml");
    let renamed = copied.rename(&directory, "ä (2).yaml", "Ä (2)").unwrap();
    assert_eq!(renamed.catalog.active, "Ä (2).yaml");
    assert!(renamed.rename(&directory, "Ä (2).yaml", "ä").is_err());
    assert_eq!(fs::read_to_string(&occupied).unwrap(), "保留原文");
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
        use padnorm_platform::filesystem::test_support::protect_file;

        fs::write(&source, Profile::default().to_yaml().unwrap()).unwrap();
        let lock = protect_file(&settings_path).unwrap();
        assert!(snapshot.import(&root, &source).is_err());
        assert!(!root.join(device.id).join("invalid.yaml").exists());
        assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
        assert_eq!(Snapshot::read(&root, device).unwrap().path, snapshot.path);
        drop(lock);
    }
    fs::remove_dir_all(root).unwrap();
}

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
    let source = device();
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
    let saved = snapshot.save(&directory, &edited).unwrap();
    let saved_text = fs::read_to_string(&saved.path).unwrap();
    assert!(!saved_text.contains("device:"));
    let settings_text = fs::read_to_string(&settings_path).unwrap();
    let output = root.join(format!("{}.yaml", source.id));
    let name = &saved.catalog.active;
    saved.export(&directory, name, &output).unwrap();
    let exported = fs::read_to_string(&output).unwrap();
    assert_eq!(exported, saved_text);
    assert_eq!(Profile::parse(&exported).unwrap(), saved.profile);
    assert_eq!(fs::read_to_string(&saved.path).unwrap(), saved_text);
    assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
    fs::write(&output, "已有文件").unwrap();
    saved.export(&directory, name, &output).unwrap();
    assert_eq!(fs::read_to_string(&output).unwrap(), exported);
    assert_eq!(fs::read_to_string(&saved.path).unwrap(), saved_text);

    let destination = models::find("xbox_360").unwrap();
    load_active(&directory, &settings, destination).unwrap();
    let current = Snapshot::read(&directory, destination).unwrap();
    let imported = current.import(&directory, &output).unwrap();
    assert_eq!(imported.profile, saved.profile);
    assert_eq!(
        imported.path.parent().unwrap(),
        directory.join(destination.id)
    );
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
fn export_preserves_profile_comments_and_line_endings_without_rewriting_source() {
    let root = std::env::temp_dir().join(format!(
        "padnorm-original-export-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let settings = Settings::load_at(&root.join("settings.yaml")).unwrap();
    let device = models::find("dualsense_edge").unwrap();
    let path = load_active(&root, &settings, device).unwrap().path;
    let original =
        format!("# 自定义注释\n{}", fs::read_to_string(&path).unwrap()).replace('\n', "\r\n");
    fs::write(&path, &original).unwrap();
    let snapshot = Snapshot::read(&root, device).unwrap();
    let destination = root.join("original.yaml");
    snapshot
        .export(&root, "default.yaml", &destination)
        .unwrap();
    let exported = fs::read_to_string(destination).unwrap();
    assert_eq!(exported, original);
    assert_eq!(Profile::parse(&exported).unwrap(), snapshot.profile);
    assert_eq!(fs::read_to_string(path).unwrap(), original);
    snapshot
        .export(&root, "default.yaml", &snapshot.path)
        .unwrap();
    assert_eq!(fs::read_to_string(&snapshot.path).unwrap(), original);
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
    assert_eq!(Profile::parse(&exported).unwrap(), edited);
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
    let device = models::find("dualsense").unwrap();
    load_active(&root, &settings, device).unwrap();
    let snapshot = Snapshot::read(&root, device).unwrap();
    let mut profile = snapshot.profile.clone();
    profile.touchpad_split.second = true;
    let plugin: crate::plugins::ButtonTarget =
        serde_saphyr::from_str("{plugin: 00000000-0000-4000-8000-000000000099, id: action}")
            .unwrap();
    for (index, layer) in profile.layers.iter_mut().enumerate() {
        let south = layer.binding_mut(GamepadButton::South).unwrap();
        south.target = GamepadButton::East.into();
        south.turbo = true;
        south.turbo_interval_ms = 100 + index as u32;
        layer.binding_mut(GamepadButton::Misc6).unwrap().target = Target::Plugin {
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
        layer.touchpads.first.left.touch = Some(ButtonBinding::identity(GamepadButton::North));
        layer.touchpads.second.right.touch = Some(ButtonBinding::identity(Target::Plugin {
            plugin: plugin.clone(),
        }));
        layer.touchpads.second.left.press = Some(ButtonBinding::identity(GamepadButton::East));
        layer.touchpads.first.whole.press =
            Some(ButtonBinding::identity(GamepadButton::LeftPaddle2));
        layer.plugin_config_mut().insert(
            crate::settings::profile::PluginSlot::Button(GamepadButton::Misc6.into()).key(),
            PluginOverride {
                target: PluginItemRef {
                    plugin: "00000000-0000-4000-8000-000000000099".into(),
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

    // 在 Xbox 上实际修改并保存，再导回 DualSense，保留所有未触碰的映射与插件配置。
    let xbox = models::find("xbox_360").unwrap();
    load_active(&root, &settings, xbox).unwrap();
    let xbox_import = Snapshot::read(&root, xbox)
        .unwrap()
        .import(&root, &source)
        .unwrap();
    assert_eq!(xbox_import.profile, profile);
    let mut edited = xbox_import.profile.clone();
    edited.layers[0]
        .binding_mut(GamepadButton::West)
        .unwrap()
        .target = GamepadButton::North.into();
    let xbox_saved = xbox_import.save(&root, &edited).unwrap();
    let returned = Snapshot::read(&root, device)
        .unwrap()
        .import(&root, &xbox_saved.path)
        .unwrap();
    profile.layers[0]
        .binding_mut(GamepadButton::West)
        .unwrap()
        .target = GamepadButton::North.into();
    assert_eq!(returned.profile, profile);
    assert_eq!(Snapshot::read(&root, device).unwrap().profile, profile);
    fs::remove_dir_all(root).unwrap();
}
