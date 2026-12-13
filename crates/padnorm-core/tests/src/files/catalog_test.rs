#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use padnorm_gamepad::models;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::ControlId;

use super::*;
use crate::mapping::GamepadButton;
use crate::mapping::Target;
use crate::mapping::keyboard::Key;

fn device() -> &'static DeviceDefinition {
    padnorm_gamepad::models::find("dualsense_edge").unwrap()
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
    for model in padnorm_gamepad::models::DEVICES {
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
        assert_eq!(
            deleted.settings.devices[model.id].profiles,
            ["default.yaml"]
        );
        for (id, catalog) in &original.settings.devices {
            if id != model.id {
                assert_eq!(&deleted.settings.devices[id], catalog);
            }
        }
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
    }
    let active = Snapshot::read(&directory, device())
        .unwrap()
        .create(&directory, "唯一配置")
        .unwrap();
    let mut settings = active.settings;
    settings
        .devices
        .get_mut(device().id)
        .unwrap()
        .profiles
        .retain(|name| name != "default.yaml");
    Settings::update_at(&settings_path, |current| {
        *current = settings.clone();
        Ok(())
    })
    .unwrap();
    let only = Snapshot::read(&directory, device()).unwrap();
    assert!(only.delete(&directory, "唯一配置.yaml").is_err());
    let second = only.create(&directory, "另一配置").unwrap();
    let restored = second.delete(&directory, "另一配置.yaml").unwrap();
    assert_eq!(restored.path, only.path);
    fs::remove_dir_all(directory).unwrap();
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
    for model in padnorm_gamepad::models::DEVICES {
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
        assert_eq!(created.settings.devices[model.id].active, "精准瞄准.yaml");
        assert_eq!(created.profile, Profile::for_device(model));
        assert_eq!(
            Snapshot::read(&directory, model).unwrap().path,
            created.path
        );
        for (id, catalog) in &original.settings.devices {
            if id != model.id {
                assert_eq!(&created.settings.devices[id], catalog);
            }
        }
        // 旧快照不能新增或覆盖；重新读取后才能继续切换。
        assert!(original.create(&directory, "过期").is_err());
        assert!(!directory.join(model.id).join("过期.yaml").exists());
        let restored = created.activate(&directory, "default.yaml").unwrap();
        assert!(restored.create(&directory, "精准瞄准.YAML").is_err());
        assert_eq!(restored.settings.devices[model.id].profiles.len(), 2);
    }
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
    let snapshot = Snapshot::read(&directory, model)
        .unwrap()
        .create(&directory, "A")
        .unwrap()
        .create(&directory, "B")
        .unwrap()
        .create(&directory, "C")
        .unwrap();
    let mut legacy = snapshot.settings;
    let catalog = legacy.devices.get_mut(model.id).unwrap();
    catalog.profiles.rotate_left(1);
    catalog.profiles[3] = "DEFAULT.yaml".into();
    fs::write(&settings_path, serde_saphyr::to_string(&legacy).unwrap()).unwrap();
    let normalized = Settings::reload_at(&settings_path).unwrap();
    assert_eq!(
        normalized.devices[model.id].profiles,
        ["DEFAULT.yaml", "A.yaml", "B.yaml", "C.yaml"]
    );

    let snapshot = Snapshot::read(&directory, model).unwrap();
    // 排序与映射文件内容无关，外部编辑后仍可提交目录顺序。
    let active_text = format!("{}\n# 外部编辑\n", read_text(&snapshot.path).unwrap());
    fs::write(&snapshot.path, &active_text).unwrap();
    let moved = snapshot
        .move_profile(&directory, "A.yaml", "C.yaml")
        .unwrap();
    let settings = Settings::parse(&read_text(&settings_path).unwrap()).unwrap();
    assert_eq!(
        settings.devices[model.id].profiles,
        ["DEFAULT.yaml", "B.yaml", "C.yaml", "A.yaml"]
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
    assert_eq!(saved.settings.devices[model.id], settings.devices[model.id]);
    assert!(
        snapshot
            .move_profile(&directory, "B.yaml", "C.yaml")
            .is_err()
    );
    assert_eq!(
        moved
            .move_profile(&directory, "A.yaml", "DEFAULT.yaml")
            .unwrap()
            .settings,
        settings
    );
    let moved = moved.move_profile(&directory, "A.yaml", "B.yaml").unwrap();
    assert_eq!(moved.settings, normalized);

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
    for model in padnorm_gamepad::models::DEVICES {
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
        let copy_name = copied.settings.devices[model.id]
            .profiles
            .last()
            .unwrap()
            .clone();
        let copy_path = root.join(model.id).join(&copy_name);
        assert_eq!(fs::read_to_string(&copy_path).unwrap(), content);
        let copied_twice = copied
            .copy(&root, "原件.yaml", suggested_copy_name)
            .unwrap();
        assert_ne!(
            copied_twice.settings.devices[model.id]
                .profiles
                .last()
                .unwrap(),
            &copy_name
        );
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
        assert_eq!(renamed.settings.devices[model.id].active, "ACTIVE.yaml");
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
        assert_eq!(
            read_at(&renamed_path, model).unwrap().1,
            Profile::for_device(model)
        );
        let reset = reset.reset(&root, "ACTIVE.yaml").unwrap();
        assert_eq!(reset.profile, Profile::for_device(model));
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
        for (id, catalog) in &reset.settings.devices {
            if id != model.id {
                assert_eq!(&copied_default.settings.devices[id], catalog);
            }
        }
    }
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
    assert!(save_file(&saved.path, "新内容", WriteMode::IfUnchanged("过期内容")).is_err());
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
    assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);

    fs::write(
        &custom,
        serde_saphyr::to_string(&Profile::for_device(device())).unwrap(),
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
    assert!(
        current
            .save(&directory, &Profile::for_device(device()))
            .is_err()
    );
    assert_eq!(fs::read_to_string(&saved.path).unwrap(), merged_text);
    fs::write(&settings_path, &settings_text).unwrap();

    let active = current.activate(&directory, "自定义.yaml").unwrap();
    assert_eq!(active.path, custom);
    assert!(!active.settings.restore_mapping);
    assert_eq!(active.profile, Profile::for_device(device()));
    assert_eq!(Snapshot::read(&directory, device()).unwrap().path, custom);
    // 切换之后旧编辑基线不能再保存旧活动文件（结构性冲突仍拒绝）。
    assert!(
        current
            .save(&directory, &Profile::for_device(device()))
            .is_err()
    );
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
    let expected = baseline.settings.devices[device().id].clone();
    let mut first = baseline.check_current(&root).unwrap();
    let mut second = first.clone();
    for (snapshot, name) in [(&mut first, "first.yaml"), (&mut second, "second.yaml")] {
        snapshot
            .settings
            .devices
            .get_mut(device().id)
            .unwrap()
            .profiles
            .push(name.into());
        save_file(
            &root.join(device().id).join(name),
            &baseline.profile.to_yaml().unwrap(),
            WriteMode::CreateNew,
        )
        .unwrap();
    }
    // 两份快照均在提交前取得；第二次写入只能在写锁内发现基线已经变化。
    let applied = first.set_active(&root, "first.yaml", &expected).unwrap();
    let content = fs::read_to_string(&path).unwrap();
    assert!(second.set_active(&root, "second.yaml", &expected).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), content);
    assert_eq!(
        Settings::current_at(&path).unwrap().devices[device().id],
        applied.settings.devices[device().id]
    );
    let previous = applied.settings.devices[device().id].clone();
    let mut latest = previous.clone();
    latest.profiles.push("later.yaml".into());
    Settings::save_device_profiles_at(&path, device().id, &previous, latest.clone()).unwrap();
    // 删除失败后的回滚同样不能覆盖已经成功提交的后续修改。
    let content = fs::read_to_string(&path).unwrap();
    assert!(Settings::save_device_profiles_at(&path, device().id, &previous, expected).is_err());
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
    assert_eq!(saved.settings.devices[standard.id].active, "custom.yaml");
    assert_eq!(Snapshot::read(&directory, edge).unwrap().profile, edited);
    assert_eq!(
        Snapshot::read(&directory, standard).unwrap().path,
        other.path
    );

    let other = other.activate(&directory, "default.yaml").unwrap();
    let activated = saved.activate(&directory, "custom.yaml").unwrap();
    assert_eq!(
        activated.settings.devices[standard.id].active,
        "default.yaml"
    );
    assert_eq!(activated.settings.devices[edge.id].active, "custom.yaml");
    assert_eq!(
        Snapshot::read(&directory, standard).unwrap().path,
        other.path
    );
    // 外部修改设备索引：统一为磁盘权威+冲突检测（与 profile 结构性冲突一致），
    // 激活被拒绝而非静默覆盖外部索引，外部添加的条目保留在磁盘。
    let mut settings = activated.settings.clone();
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
    assert!(activated.save(&directory, &edited).is_err());
    assert!(activated.activate(&directory, "default.yaml").is_err());
    let disk = Settings::parse(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert!(
        disk.devices[edge.id]
            .profiles
            .contains(&"another.yaml".to_owned())
    );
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
    let mut custom = Profile::for_device(device());
    custom.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let yaml = format!(
        "# 自定义映射\n{}",
        serde_saphyr::to_string(&custom).unwrap()
    );
    let alternate = directory.join("dualsense_edge/custom.yaml");
    ::files::save_file(&alternate, &yaml, ::files::WriteMode::CreateNew).unwrap();
    let catalog = settings.devices.get_mut(device().id).unwrap();
    catalog.profiles.push("custom.yaml".into());
    catalog.active = "custom.yaml".into();
    assert_eq!(
        load_active(&directory, &settings, device())
            .unwrap()
            .profile,
        custom
    );
    assert!(!directory.join("dualsense_edge/default.yaml").exists());
    // 其他设备的同名配置保持独立，不由 Edge 后端解析或创建。
    settings
        .devices
        .insert("xbox_one".into(), Default::default());
    let xbox = directory.join("xbox_one/default.yaml");
    ::files::save_file(&xbox, "xbox: independent", ::files::WriteMode::CreateNew).unwrap();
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
    let LoadedProfile {
        path,
        profile: default,
        ..
    } = load_active(&directory, &settings, device()).unwrap();
    assert_eq!(path, directory.join("dualsense_edge/default.yaml"));
    assert_eq!(default, Profile::for_device(device()));
    assert_eq!(fs::read_to_string(&alternate).unwrap(), yaml);
    fs::write(
        directory.join("settings.yaml"),
        serde_saphyr::to_string(&settings).unwrap(),
    )
    .unwrap();
    let standard = padnorm_gamepad::models::find("dualsense").unwrap();
    let LoadedProfile {
        path: standard_path,
        profile: standard_profile,
        ..
    } = load_active(&directory, &settings, standard).unwrap();
    assert_eq!(standard_path, directory.join("dualsense/default.yaml"));
    assert_eq!(standard_profile, Profile::for_device(standard));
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
      east: {target: {plugin: {plugin: 001, id: 1e3}}}
    touchpad:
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
    let catalog = &snapshot.settings.devices[device().id];
    assert_eq!(*text, fs::read_to_string(path).unwrap());
    // 仅改注释：路径与索引不变，原文变化必须可比对。
    fs::write(path, format!("# 外部注释\n{text}")).unwrap();
    let commented = Snapshot::read(&directory, device()).unwrap();
    assert_eq!(&commented.path, path);
    assert_ne!(&commented.profile_text, text);
    assert_eq!(&commented.settings.devices[device().id], catalog);
    assert_eq!(commented.profile, snapshot.profile);
    // 激活另一文件：路径与索引同时变化。
    let created = commented.create(&directory, "副本").unwrap();
    assert_ne!(&created.path, path);
    let created_catalog = &created.settings.devices[device().id];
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
    let saved = snapshot
        .save(&directory, &Profile::for_device(device()))
        .unwrap();
    assert!(saved.path.exists());

    // 读取失败（路径被目录占据，非 NotFound）：报错而非覆盖，目录保持 intact。
    fs::remove_file(&saved.path).unwrap();
    fs::create_dir(&saved.path).unwrap();
    assert!(
        saved
            .save(&directory, &Profile::for_device(device()))
            .is_err()
    );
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
    let mut profile = Profile::for_device(device());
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
    assert!(Profile::parse_for_device(&corrupt, device()).is_err());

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
    assert!(Profile::parse_for_device(&fs::read_to_string(&path).unwrap(), device()).is_ok());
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
    assert!(Profile::parse_for_device(&corrupt, device()).is_err());

    // 保存：草稿 South→East 与手改 West→North 都保留，非法轴退默认。
    let saved = snapshot.save(&directory, &draft).unwrap();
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
        assert_eq!(imported.profile.layers, profile.layers);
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
        use padnorm_platform::filesystem::test_support::protect_file;

        fs::write(&source, Profile::for_device(device).to_yaml().unwrap()).unwrap();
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
    let device = models::find("dualsense").unwrap();
    load_active(&root, &settings, device).unwrap();
    let snapshot = Snapshot::read(&root, device).unwrap();
    let mut profile = snapshot.profile.clone();
    profile.touchpad_split = true;
    let plugin: crate::plugins::ButtonTarget =
        serde_saphyr::from_str("{plugin: unavailable_plugin, id: action}").unwrap();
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
        layer.touchpad.left.touch = Some(ButtonBinding::identity(GamepadButton::North));
        layer.touchpad.whole.press = Some(ButtonBinding::identity(GamepadButton::LeftPaddle2));
        layer.plugin_config_mut().insert(
            crate::settings::profile::PluginSlot::Button(GamepadButton::Misc6.into()).key(),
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

    // 在 Xbox 上实际修改并保存，再导回 DualSense，保留所有未触碰的映射与插件配置。
    let xbox = models::find("xbox_360").unwrap();
    load_active(&root, &imported.settings, xbox).unwrap();
    let xbox_import = Snapshot::read(&root, xbox)
        .unwrap()
        .import(&root, &source)
        .unwrap();
    assert_eq!(xbox_import.profile.layers, profile.layers);
    assert!(xbox_import.profile.touchpad_split);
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
