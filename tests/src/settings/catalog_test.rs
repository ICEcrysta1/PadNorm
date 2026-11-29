#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;
use crate::mapping::GamepadButton;
use crate::mapping::Mapper;
use crate::mapping::gamepad::outputs::tests::DualSenseReport as DualSenseInputReport;
use crate::mapping::gamepad::outputs::tests::dualsense_input;
use crate::mapping::gamepad::outputs::tests::encode_dualsense as encode;
use crate::settings::profile::Layer;
use std::thread;

fn watch(
    directory: PathBuf,
    initial: Vec<LoadedProfile>,
    updates: Sender<Update>,
    should_stop: impl Fn() -> bool,
) {
    let settings = Settings::current_at(&directory.join("settings.yaml")).unwrap();
    let mut initial: std::collections::BTreeMap<_, _> = initial
        .into_iter()
        .map(|entry| (entry.device.id, entry))
        .collect();
    let profiles = crate::mapping::gamepad::device::models::DEVICES
        .iter()
        .map(|&device| match initial.remove(device.id) {
            Some(loaded) => ProfileWatch::seed(device, &settings, Ok(loaded)),
            None => ProfileWatch {
                device,
                current: None,
                error: None,
            },
        })
        .collect();
    let (observations, feed) = CatalogFeed::channel();
    CatalogWatch {
        directory,
        settings,
        profiles,
    }
    .run(updates, observations, feed.revision, should_stop);
}

fn ds(profile: &Profile) -> &Layer {
    &profile.layers[0]
}

fn apply(mapper: &mut Mapper, input: &DualSenseInputReport) -> DualSenseInputReport {
    encode(
        input,
        device().kind.output_buttons(),
        &mapper.apply(
            dualsense_input(
                input,
                &device().input_capabilities().buttons().collect::<Vec<_>>(),
            ),
            &[],
        ),
    )
}

fn device() -> &'static DeviceDefinition {
    crate::mapping::gamepad::device::models::find("dualsense_edge").unwrap()
}

#[test]
fn startup_snapshot_and_watch_share_compatible_profile_loading() {
    let directory = std::env::temp_dir().join(format!(
        "padnorm-compatible-profile-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    let xbox = crate::mapping::gamepad::device::models::find("xbox_360").unwrap();
    let initial = load_active(&directory, &settings, xbox).unwrap();
    let path = initial.path.clone();
    let mut source = Profile::for_device(device());
    source.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let yaml = format!("future_field: true\n{}", source.to_yaml().unwrap());
    fs::write(&path, &yaml).unwrap();
    let loaded = load_active(&directory, &settings, xbox).unwrap().profile;
    assert_eq!(Snapshot::read(&directory, xbox).unwrap().profile, loaded);
    assert_eq!(
        loaded.layers[0]
            .binding(GamepadButton::South)
            .unwrap()
            .target,
        GamepadButton::East.into()
    );
    let mut watch = ProfileWatch::seed(xbox, &settings, Ok(initial));
    let refreshed = watch.read(&directory, &settings).unwrap().unwrap();
    assert_eq!(refreshed.profile, loaded);
    watch.current = Some(Arc::new(refreshed));
    assert!(watch.read(&directory, &settings).unwrap().is_none());
    fs::write(&path, "layers: [").unwrap();
    // 损坏配置由热加载用最后好版本（同路径上次原文）原子修复，保持当前有效配置不通知变更。
    assert!(watch.read(&directory, &settings).unwrap().is_none());
    assert_eq!(watch.current.as_ref().unwrap().profile, loaded);
    assert_eq!(fs::read_to_string(&path).unwrap(), yaml);
    fs::remove_dir_all(directory).unwrap();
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
    for model in crate::mapping::gamepad::device::models::DEVICES {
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
    for model in crate::mapping::gamepad::device::models::DEVICES {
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
    for model in crate::mapping::gamepad::device::models::DEVICES {
        load_active(&root, &settings, model).unwrap();
        let original = Snapshot::read(&root, model).unwrap();
        let created = original.create(&root, "原件").unwrap();
        let mut edited = created.profile.clone();
        edited.layers[0]
            .binding_mut(model.input_capabilities().buttons().next().unwrap())
            .unwrap()
            .turbo = true;
        let saved = created.save(&root, &edited).unwrap();
        let content = format!(
            "# 保留注释和映射\n{}",
            fs::read_to_string(&saved.path).unwrap()
        );
        fs::write(&saved.path, &content).unwrap();
        let saved = Snapshot::read(&root, model).unwrap();
        let copied = saved.copy(&root, "原件.yaml").unwrap();
        assert_eq!(copied.path, saved.path);
        let copy_name = copied.settings.devices[model.id]
            .profiles
            .last()
            .unwrap()
            .clone();
        let copy_path = root.join(model.id).join(&copy_name);
        assert_eq!(fs::read_to_string(&copy_path).unwrap(), content);
        let copied_twice = copied.copy(&root, "原件.yaml").unwrap();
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
            assert!(renamed.copy(&root, name).is_err());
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
        assert!(renamed.copy(&root, "ACTIVE.yaml").is_err());
        assert!(!root.join(model.id).join("过期操作.yaml").exists());
        let copied_default = reset.copy(&root, "default.yaml").unwrap();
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
    use std::os::windows::fs::OpenOptionsExt;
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
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(locked_path)
            .unwrap();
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

    settings.debug = true;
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
    assert!(active.settings.debug);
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
    let standard = crate::mapping::gamepad::device::models::find("dualsense_5").unwrap();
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
fn file_creation_reload_recovery_and_no_overwrite() {
    let _guard = crate::messages::serial_guard();
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    static STOP: AtomicBool = AtomicBool::new(false);
    struct StopOnDrop;
    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            STOP.store(true, Ordering::Relaxed);
        }
    }
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-mapping-{}-{unique}", std::process::id()));
    let settings_path = directory.join("settings.yaml");
    let mut settings = Settings::load_at(&settings_path).unwrap();
    // 与正式应用一致：启动为所有型号建立配置，避免监视对未建立文件报路径不存在。
    for model in crate::mapping::gamepad::device::models::DEVICES {
        load_active(&directory, &settings, model).unwrap();
    }
    let initial = load_active(&directory, &settings, device()).unwrap();
    let path = initial.path.clone();
    assert_eq!(path, directory.join("dualsense_edge/default.yaml"));
    assert_eq!(initial.profile, Profile::for_device(device()));
    let original = fs::read_to_string(&path).unwrap();
    load_active(&directory, &settings, device()).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    let other = crate::mapping::gamepad::device::models::find("dualsense_5").unwrap();
    let other_path = load_active(&directory, &settings, other).unwrap().path;
    // 启动时损坏的未连接型号没有初始配置，也必须在修复后参与热加载。
    fs::write(&other_path, "buttons: [").unwrap();
    STOP.store(false, Ordering::Relaxed);
    thread::scope(|scope| {
        let _stop = StopOnDrop;
        let (sender, receiver) = mpsc::channel();
        // 按型号过滤接收：损坏修复会引入其它型号的更新，不能假定首个更新即目标型号。
        let receive_device = |id: &'static str,
                              timeout: Duration|
         -> Result<DeviceProfile, mpsc::RecvTimeoutError> {
            let deadline = std::time::Instant::now() + timeout;
            loop {
                match receiver
                    .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))?
                {
                    Update::Profile(profile) if profile.device.id == id => return Ok(*profile),
                    Update::Profile(_) => continue,
                    Update::Persistence => continue,
                }
            }
        };
        let watched = directory.clone();
        scope.spawn(move || {
            watch(watched, vec![initial], sender, || {
                STOP.load(Ordering::Relaxed)
            })
        });
        // 一种型号的损坏配置不能阻止另一种型号继续更新。
        let mut changed = Profile::for_device(device());
        changed.layers[0]
            .binding_mut(GamepadButton::South)
            .unwrap()
            .target = GamepadButton::East.into();
        let yaml = serde_saphyr::to_string(&changed).unwrap();
        fs::write(&path, &yaml).unwrap();
        // 修复结果和外部写入都可能先到，两个型号的首个结果都要保留。
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut first_profiles = std::collections::BTreeMap::new();
        while !first_profiles.contains_key(device().id) || !first_profiles.contains_key(other.id) {
            if let Update::Profile(profile) = receiver
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .unwrap()
            {
                first_profiles.insert(profile.device.id, *profile);
            }
        }
        let applied = first_profiles.remove(device().id).unwrap();
        assert_eq!(applied.profile, changed);
        // 启动时损坏的未连接型号被修复为默认配置并参与热加载。
        let other_applied = first_profiles.remove(other.id).unwrap();
        assert_eq!(other_applied.profile, Profile::for_device(other));
        assert_ne!(fs::read_to_string(&other_path).unwrap(), "buttons: [");
        // 持久列表的新增和移除都必须通知设备线程，不能只观察全局开关。
        for remembered in [true, false] {
            Settings::save_controller_state_at(&settings_path, |state| {
                if remembered {
                    state
                        .mapped
                        .insert("offline-controller".into(), vec!["HID\\offline".into()]);
                } else {
                    state.mapped.remove("offline-controller");
                }
            })
            .unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            loop {
                if matches!(
                    receiver
                        .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                        .unwrap(),
                    Update::Persistence
                ) {
                    break;
                }
            }
        }
        let mut mapper = Mapper::new(
            applied.profile,
            device().input_capabilities(),
            Default::default(),
        );
        let mut bytes = [0; 64];
        bytes[0] = 1;
        bytes[8] = 0x28;
        let input = DualSenseInputReport::from_bytes(bytes).unwrap();
        assert_eq!(apply(&mut mapper, &input).as_bytes()[8], 0x48);
        // 损坏激活配置：用最后好版本（同路径上次原文）原子修复，映射保持有效，不报错。
        fs::write(&path, "buttons: [").unwrap();
        assert!(receive_device(device().id, Duration::from_millis(600)).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), yaml);
        assert_eq!(apply(&mut mapper, &input).as_bytes()[8], 0x48);
        // 损坏修复成功不报错：按本测试目录隔离，messages 无映射类报错。
        let batch = crate::messages::drain_matching(&directory.display().to_string());
        assert!(
            !batch
                .iter()
                .any(|item| item.category == crate::messages::Category::Mapping),
            "batch: {batch:?}"
        );
        // 仅改注释：解析内容不变，不通知 Profile 更新。
        fs::write(&path, format!("# 只改注释\n{yaml}")).unwrap();
        assert!(receive_device(device().id, Duration::from_millis(600)).is_err());

        // 激活同内容的另一文件不重置状态，随后只观察新文件。
        let alternate = directory.join("dualsense_edge/自定义.yaml");
        fs::write(&alternate, &yaml).unwrap();
        let catalog = settings.devices.get_mut(device().id).unwrap();
        catalog.profiles.push("自定义.yaml".into());
        catalog.active = "自定义.yaml".into();
        Settings::update_at(&settings_path, |current| {
            *current = settings.clone();
            Ok(())
        })
        .unwrap();
        assert!(receive_device(device().id, Duration::from_millis(600)).is_err());
        fs::write(&path, &original).unwrap();
        assert!(receive_device(device().id, Duration::from_millis(600)).is_err());

        // 切换目标缺失、无效或目录索引无效时均保留当前输出，不自动造直通配置。
        fs::remove_file(&alternate).unwrap();
        assert!(receive_device(device().id, Duration::from_millis(600)).is_err());
        assert!(!alternate.exists());
        assert!(load_active(&directory, &settings, device()).is_err());
        assert!(!alternate.exists());
        fs::write(&alternate, "buttons: [").unwrap();
        assert!(receive_device(device().id, Duration::from_millis(600)).is_err());
        assert_eq!(apply(&mut mapper, &input).as_bytes()[8], 0x48);
        fs::write(&settings_path, "devices: [").unwrap();
        fs::write(&alternate, &original).unwrap();
        // 外部损坏的全局设置由 reload_at 修复为最后好版本，不阻断仍有效的映射配置恢复。
        let restored = receive_device(device().id, Duration::from_secs(3)).unwrap();
        // 全局设置损坏修复成功不报错：按本测试目录隔离，messages 无设置类报错。
        assert!(
            !crate::messages::drain_matching(&directory.display().to_string())
                .iter()
                .any(|item| item.category == crate::messages::Category::Settings)
        );
        assert_eq!(restored.device.id, device().id);
        mapper.replace(restored.profile);
        assert_eq!(apply(&mut mapper, &input), input);

        // 改激活项会切换到已有配置；原文件恢复后仍可再次选回。
        fs::write(&path, &yaml).unwrap();
        settings.devices.get_mut(device().id).unwrap().active = "default.yaml".into();
        Settings::update_at(&settings_path, |current| {
            *current = settings.clone();
            Ok(())
        })
        .unwrap();
        mapper.replace(
            receive_device(device().id, Duration::from_secs(3))
                .unwrap()
                .profile,
        );
        assert_eq!(apply(&mut mapper, &input).as_bytes()[8], 0x48);
        let mut other_profile = Profile::for_device(other);
        other_profile.layers[0]
            .binding_mut(GamepadButton::West)
            .unwrap()
            .target = GamepadButton::East.into();
        fs::write(
            &other_path,
            serde_saphyr::to_string(&other_profile).unwrap(),
        )
        .unwrap();
        let other_update = receive_device(other.id, Duration::from_secs(3)).unwrap();
        assert_eq!(other_update.profile, other_profile);
        assert_eq!(apply(&mut mapper, &input).as_bytes()[8], 0x48);
    });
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
    crate::settings::file::create_if_missing(&alternate, &yaml).unwrap();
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
    crate::settings::file::create_if_missing(&xbox, "xbox: independent").unwrap();
    settings
        .devices
        .insert("dualsense_5".into(), Default::default());
    assert_eq!(
        load_active(&directory, &settings, device())
            .unwrap()
            .profile,
        custom
    );
    assert_eq!(fs::read_to_string(&xbox).unwrap(), "xbox: independent");
    assert!(!directory.join("dualsense_5").exists());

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
    let standard = crate::mapping::gamepad::device::models::find("dualsense_5").unwrap();
    let LoadedProfile {
        path: standard_path,
        profile: standard_profile,
        ..
    } = load_active(&directory, &settings, standard).unwrap();
    assert_eq!(standard_path, directory.join("dualsense_5/default.yaml"));
    assert_eq!(ds(&standard_profile).buttons.len(), 18);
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

/// 密集原子替换（临时文件 + rename）下热加载必须收敛到最终配置；
/// 停止时即使目录通知仍挂起，监视线程也须在兜底周期内干净退出。
#[test]
fn watch_converges_under_rapid_atomic_rewrites_and_stops_with_pending_notification() {
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    static STOP: AtomicBool = AtomicBool::new(false);
    // 守卫在 panic 展开时也置停止位：断言失败后监视线程随即退出，不会挂住测试进程。
    struct StopOnDrop;
    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            STOP.store(true, Ordering::Relaxed);
        }
    }
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-stress-{}-{unique}", std::process::id()));
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    let initial = load_active(&directory, &settings, device()).unwrap();
    let path = initial.path.clone();
    STOP.store(false, Ordering::Relaxed);
    let _stop = StopOnDrop;
    let (sender, receiver) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let watched = directory.clone();
    let handle = thread::spawn(move || {
        watch(watched, vec![initial], sender, || {
            STOP.load(Ordering::Relaxed)
        });
        let _ = done_tx.send(());
    });
    let targets = [
        GamepadButton::East,
        GamepadButton::West,
        GamepadButton::North,
        GamepadButton::South,
    ];
    for i in 0..24 {
        let mut profile = Profile::for_device(device());
        profile.layers[0]
            .binding_mut(GamepadButton::South)
            .unwrap()
            .target = targets[i % 4].into();
        save_file(&path, &profile.to_yaml().unwrap(), WriteMode::Overwrite).unwrap();
    }
    // 最终配置与循环中任何份都不同，确保必然触发一次更新。
    let mut final_profile = Profile::for_device(device());
    final_profile.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = crate::mapping::Target::Keyboard {
        keyboard: crate::mapping::keyboard::Key::N,
    };
    final_profile.layers[0]
        .binding_mut(GamepadButton::East)
        .unwrap()
        .target = crate::mapping::Target::Keyboard {
        keyboard: crate::mapping::keyboard::Key::Y,
    };
    save_file(
        &path,
        &final_profile.to_yaml().unwrap(),
        WriteMode::Overwrite,
    )
    .unwrap();
    // 尊重完整截止：单次等待用剩余时间，超时不提前退出，降低偶发失败概率。
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut converged = false;
    while std::time::Instant::now() < deadline {
        match receiver.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
            Ok(Update::Profile(profile)) if profile.profile == final_profile => {
                converged = true;
                break;
            }
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    assert!(converged, "密集原子替换后未收敛到最终配置");
    STOP.store(true, Ordering::Relaxed);
    // join 无超时；以监视线程返回后的完成信号界定 2s 等待，真正卡死时按失败而非挂起。
    assert!(
        done_rx.recv_timeout(Duration::from_secs(2)).is_ok(),
        "挂起的目录通知下监视线程未在 2s 内终止"
    );
    // 完成信号已到达，线程必然已返回，此处 join 即刻完成。
    handle.join().unwrap();
    fs::remove_dir_all(directory).unwrap();
}

/// Snapshot 指纹暴露比对所需的路径、原文与目录索引，供后台同步精确判断变化。
#[test]
fn fingerprint_tracks_path_text_and_device_catalog_for_background_sync() {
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
    let (path, text, catalog) = snapshot.fingerprint();
    assert_eq!(path, snapshot.path);
    assert_eq!(text, fs::read_to_string(&path).unwrap());
    assert_eq!(catalog, snapshot.settings.devices[device().id]);
    // 仅改注释：路径与索引不变，原文变化必须可比对。
    fs::write(&path, format!("# 外部注释\n{text}")).unwrap();
    let commented = Snapshot::read(&directory, device()).unwrap();
    let (comment_path, comment_text, comment_catalog) = commented.fingerprint();
    assert_eq!(comment_path, path);
    assert_ne!(comment_text, text);
    assert_eq!(comment_catalog, catalog);
    assert_eq!(commented.profile, snapshot.profile);
    // 激活另一文件：路径与索引同时变化。
    let created = commented.create(&directory, "副本").unwrap();
    let (created_path, _, created_catalog) = created.fingerprint();
    assert_ne!(created_path, path);
    assert_ne!(created_catalog, catalog);
    assert_eq!(created_catalog.active, "副本.yaml");
    fs::remove_dir_all(directory).unwrap();
}

/// 同一个监视器发布起始界面基线，并把实际变更同时交给设备与界面。
#[tokio::test]
async fn watch_directory_syncs_external_changes_and_stops_promptly() {
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    static STOP: AtomicBool = AtomicBool::new(false);
    // 守卫在 panic 展开时也置停止位，避免断言失败后挂住测试进程。
    struct StopOnDrop;
    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            STOP.store(true, Ordering::Relaxed);
        }
    }
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("padnorm-ui-sync-{}-{unique}", std::process::id()));
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    let path = directory.join(device().id).join("default.yaml");
    STOP.store(false, Ordering::Relaxed);
    let _stop = StopOnDrop;
    let (sender, receiver) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let (observations, mut feed) = CatalogFeed::channel();
    let revision = feed.revision.clone();
    let catalog = CatalogWatch::load(directory.clone(), settings, &observations, &revision);
    assert!(feed.updates.borrow().profiles.contains_key(device().id));
    let handle = thread::spawn(move || {
        catalog.run(sender, observations, revision, || {
            STOP.load(Ordering::Relaxed)
        });
        let _ = done_tx.send(());
    });
    let baseline = tokio::time::timeout(
        Duration::from_secs(3),
        feed.updates
            .wait_for(|view| view.profiles.contains_key(device().id)),
    )
    .await
    .unwrap()
    .unwrap()
    .profiles[device().id]
        .snapshot
        .clone();
    assert_eq!(baseline.profile, Profile::for_device(device()));
    // 仅读取过的启动基线，未重复推送给已有同一配置的设备线程。
    assert!(
        tokio::time::timeout(Duration::from_millis(600), feed.updates.changed())
            .await
            .is_err()
    );
    assert!(receiver.try_recv().is_err());
    let mut changed = Profile::for_device(device());
    changed.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    fs::write(&path, changed.to_yaml().unwrap()).unwrap();
    let synced = tokio::time::timeout(
        Duration::from_secs(3),
        feed.updates
            .wait_for(|view| view.profiles[device().id].snapshot.profile == changed),
    )
    .await
    .unwrap()
    .unwrap()
    .profiles[device().id]
        .snapshot
        .clone();
    assert_eq!(synced.path, path);
    assert!(matches!(
        receiver.recv_timeout(Duration::from_secs(2)).unwrap(),
        Update::Profile(applied) if applied.device.id == device().id && applied.profile == synced.profile
    ));
    STOP.store(true, Ordering::Relaxed);
    assert!(
        done_rx.recv_timeout(Duration::from_secs(2)).is_ok(),
        "挂起的目录通知下监视线程未在 2s 内终止"
    );
    handle.join().unwrap();
    fs::remove_dir_all(directory).unwrap();
}

/// refresh 要求退出时循环立即结束，不得延迟首轮刷新或退出。
#[test]
fn watch_directory_returns_when_refresh_declines() {
    use std::sync::mpsc;
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-watch-decline-{}-{unique}",
        std::process::id()
    ));
    Settings::load_at(&directory.join("settings.yaml")).unwrap();
    let (done_tx, done_rx) = mpsc::channel();
    let watched = directory.clone();
    let handle = thread::spawn(move || {
        watch_directory(&watched, || false, || WatchRefresh::Stop);
        let _ = done_tx.send(());
    });
    assert!(
        done_rx.recv_timeout(Duration::from_secs(2)).is_ok(),
        "refresh 拒绝后循环未立即返回"
    );
    handle.join().unwrap();
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn watch_directory_retries_without_another_notification() {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;

    let directory =
        std::env::temp_dir().join(format!("padnorm-watch-retry-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let stopped = Arc::new(AtomicBool::new(false));
    let watching = stopped.clone();
    let (sent, result) = mpsc::channel();
    let watched = directory.clone();
    let handle = thread::spawn(move || {
        let mut failed = false;
        watch_directory(
            &watched,
            || watching.load(Ordering::Relaxed),
            || {
                if failed {
                    sent.send(()).unwrap();
                    WatchRefresh::Stop
                } else {
                    failed = true;
                    WatchRefresh::Retry
                }
            },
        );
    });
    let retried = result.recv_timeout(Duration::from_secs(4));
    stopped.store(true, Ordering::Relaxed);
    handle.join().unwrap();
    fs::remove_dir_all(directory).unwrap();
    retried.expect("读取失败后未主动补读");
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

/// 契约护栏：映射管线监视必须把读错误投递到 messages。Catalog 监视对读错误刻意静默，
/// 完全依赖本监视上报；若本监视被移除或改静默，此测试变红，防止错误无声丢失。
#[test]
fn mapping_watch_reports_read_errors_to_messages() {
    let _guard = crate::messages::serial_guard();
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    static STOP: AtomicBool = AtomicBool::new(false);
    struct StopOnDrop;
    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            STOP.store(true, Ordering::Relaxed);
        }
    }
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-watch-report-{}-{unique}",
        std::process::id()
    ));
    let settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    // 与正式应用一致：启动为所有型号建立配置，避免路径不存在的误报。
    for model in crate::mapping::gamepad::device::models::DEVICES {
        load_active(&directory, &settings, model).unwrap();
    }
    let initial = load_active(&directory, &settings, device()).unwrap();
    let path = initial.path.clone();
    STOP.store(false, Ordering::Relaxed);
    thread::scope(|scope| {
        let _stop = StopOnDrop;
        let (sender, _receiver) = mpsc::channel();
        let watched = directory.clone();
        scope.spawn(move || {
            watch(watched, vec![initial], sender, || {
                STOP.load(Ordering::Relaxed)
            });
        });
        // 激活配置文件换成同名目录：读取必然失败，触发读错误上报。
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut reported = false;
        while std::time::Instant::now() < deadline {
            if crate::messages::drain_matching(&directory.display().to_string())
                .iter()
                .any(|item| item.category == crate::messages::Category::Mapping)
            {
                reported = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(reported, "映射监视未把读错误投递到 messages");
    });
    fs::remove_dir(&path).unwrap();
    fs::remove_dir_all(directory).unwrap();
}
