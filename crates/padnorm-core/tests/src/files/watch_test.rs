#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::fs;
use std::thread;
use std::time::Duration;

use fs_kit::WriteMode;
use fs_kit::read_text;
use fs_kit::save_file;
use padnorm_gamepad::inputs::RawInput;
use padnorm_plugin_api::ButtonState;

use super::*;
use crate::files::catalog::load_active;
use crate::mapping::GamepadButton;
use crate::mapping::Mapper;
use crate::settings::profile::Profile;

fn watch(
    directory: PathBuf,
    initial: Vec<Snapshot>,
    updates: Sender<Update>,
    output: Output,
    should_stop: impl Fn() -> bool,
) {
    let settings = Settings::current_at(&directory.join("settings.yaml")).unwrap();
    let mut initial: std::collections::BTreeMap<_, _> = initial
        .into_iter()
        .map(|entry| (entry.device.id, entry))
        .collect();
    let profiles = padnorm_gamepad::models::DEVICES
        .iter()
        .map(|&device| match initial.remove(device.id) {
            Some(loaded) => ProfileWatch::seed(device, Ok(loaded), &output),
            None => ProfileWatch {
                device,
                current: None,
                error: None,
            },
        })
        .collect();
    let offline = directory.join("offline");
    CatalogWatch {
        directory,
        settings,
        profiles,
    }
    .run(
        updates,
        &output,
        &AtomicU64::new(0),
        &offline,
        || Ok(()),
        should_stop,
    );
}

fn device() -> &'static DeviceDefinition {
    padnorm_gamepad::models::find("dualsense_edge").unwrap()
}

fn backup_path(path: &Path, original: &str) -> PathBuf {
    use std::hash::DefaultHasher;
    use std::hash::Hasher;

    let mut hash = DefaultHasher::new();
    hash.write(original.as_bytes());
    path.with_added_extension(format!("{:016x}.bac", hash.finish()))
}

#[test]
fn startup_snapshot_and_watch_share_profile_loading() {
    let directory = std::env::temp_dir().join(format!(
        "padnorm-profile-watch-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
    let xbox = padnorm_gamepad::models::find("xbox_360").unwrap();
    let initial = load_active(&directory, &settings, xbox).unwrap();
    let path = initial.path.clone();
    let mut source = Profile::default();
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
    let mut watch = ProfileWatch::seed(xbox, Ok(initial), &Output::discard());
    let refreshed = watch.read(&directory, &settings).unwrap().unwrap();
    assert_eq!(refreshed.profile, loaded);
    watch.current = Some(Arc::new(refreshed));
    assert!(watch.read(&directory, &settings).unwrap().is_none());
    fs::write(&path, "buttons: [").unwrap();
    assert!(watch.read(&directory, &settings).unwrap().is_none());
    assert_eq!(fs::read_to_string(&path).unwrap(), yaml);
    fs::write(&path, "layers: [").unwrap();
    // 损坏配置由热加载用最后好版本（同路径上次原文）原子修复，保持当前有效配置不通知变更。
    assert!(watch.read(&directory, &settings).unwrap().is_none());
    assert_eq!(watch.current.as_ref().unwrap().profile, loaded);
    assert_eq!(fs::read_to_string(&path).unwrap(), yaml);

    // 外部切换激活项时，只能用目标文件自己的内容修复。
    let catalog = settings.devices.get_mut(xbox.id).unwrap();
    catalog.active = "另一个.yaml".into();
    catalog.profiles.push(catalog.active.clone());
    let other = path.with_file_name(&catalog.active);
    fs::write(&other, "layers: [").unwrap();
    assert!(watch.read(&directory, &settings).is_err());
    assert_eq!(fs::read_to_string(&other).unwrap(), "layers: [");
    assert_eq!(
        read_text(&backup_path(&other, "layers: [")).unwrap(),
        "layers: ["
    );
    let previous = watch.current.take();
    assert!(watch.read(&directory, &settings).is_err());
    assert_eq!(read_text(&other).unwrap(), "layers: [");
    watch.current = previous;
    let mut target = Profile::default();
    target.layers[0]
        .binding_mut(GamepadButton::West)
        .unwrap()
        .target = GamepadButton::North.into();
    let broken = format!("output: unknown\n{}", target.to_yaml().unwrap());
    fs::write(&other, &broken).unwrap();
    // 同名备份内容不同，不得覆盖备份或继续修复。
    let backup = backup_path(&other, &broken);
    fs::write(&backup, "保留").unwrap();
    assert!(watch.read(&directory, &settings).is_err());
    assert_eq!(read_text(&other).unwrap(), broken);
    assert_eq!(read_text(&backup).unwrap(), "保留");
    fs::remove_file(&backup).unwrap();
    let next = watch.read(&directory, &settings).unwrap().unwrap();
    assert_eq!(next.path, other);
    assert_eq!(next.profile, target);
    assert_eq!(
        fs::read_to_string(&other).unwrap(),
        target.to_yaml().unwrap()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), yaml);
    assert_eq!(read_text(&backup).unwrap(), broken);
    for original in ["buttons: [", "layers: ["] {
        assert_eq!(read_text(&backup_path(&path, original)).unwrap(), original);
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn file_creation_reload_recovery_and_no_overwrite() {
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
    for model in padnorm_gamepad::models::DEVICES {
        load_active(&directory, &settings, model).unwrap();
    }
    let initial = load_active(&directory, &settings, device()).unwrap();
    let path = initial.path.clone();
    assert_eq!(path, directory.join("dualsense_edge/default.yaml"));
    assert_eq!(initial.profile, Profile::default());
    let original = fs::read_to_string(&path).unwrap();
    load_active(&directory, &settings, device()).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    let other = padnorm_gamepad::models::find("dualsense").unwrap();
    let other_path = load_active(&directory, &settings, other).unwrap().path;
    // 未连接型号没有初始快照，应从损坏文件自身抢救可用字段。
    let mut recovered = Profile::default();
    recovered.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .turbo = true;
    let broken = format!("output: unknown\n{}", recovered.to_yaml().unwrap());
    fs::write(&other_path, &broken).unwrap();
    STOP.store(false, Ordering::Relaxed);
    thread::scope(|scope| {
        let _stop = StopOnDrop;
        let (sender, receiver) = mpsc::channel();
        let (output, events) = Output::capture();
        // 按型号过滤接收：损坏修复会引入其它型号的更新，不能假定首个更新即目标型号。
        let receive_device = |id: &'static str,
                              timeout: Duration|
         -> Result<Arc<Snapshot>, mpsc::RecvTimeoutError> {
            let deadline = std::time::Instant::now() + timeout;
            loop {
                match receiver
                    .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))?
                {
                    Update::Profile(profile) if profile.device.id == id => return Ok(profile),
                    Update::Profile(_) => continue,
                    Update::Persistence => continue,
                }
            }
        };
        let watched = directory.clone();
        scope.spawn(move || {
            watch(watched, vec![initial], sender, output, || {
                STOP.load(Ordering::Relaxed)
            })
        });
        // 一种型号的损坏配置不能阻止另一种型号继续更新。
        let mut changed = Profile::default();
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
                first_profiles.insert(profile.device.id, profile);
            }
        }
        let applied = first_profiles.remove(device().id).unwrap();
        assert_eq!(applied.profile, changed);
        let other_applied = first_profiles.remove(other.id).unwrap();
        assert_eq!(other_applied.profile, recovered);
        assert_eq!(
            read_text(&other_path).unwrap(),
            recovered.to_yaml().unwrap()
        );
        assert_eq!(
            read_text(&backup_path(&other_path, &broken)).unwrap(),
            broken
        );
        // 记忆列表的新增和移除必须同时通知设备线程和设置页。
        for remembered in [true, false] {
            Settings::save_controller_state_at(&settings_path, |state| {
                if remembered {
                    state.mapped.insert(
                        "offline-controller".into(),
                        padnorm_gamepad::discovery::RememberedDevice {
                            name: device().name.into(),
                            model: device().id.into(),
                            targets: vec!["HID\\offline".into()],
                        },
                    );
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
            while !matches!(
                events
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .unwrap(),
                Event::SettingsChanged
            ) {}
        }
        let mut mapper = Mapper::new(
            applied.profile.clone(),
            device().input_capabilities(),
            Default::default(),
        );
        let mut input = RawInput::default();
        let pressed = ButtonState {
            pressed: true,
            value: 255,
        };
        input.set_control(GamepadButton::South, pressed);
        let check = |mapper: &mut Mapper, target| {
            let output = mapper.apply(input, &[]);
            for button in GamepadButton::ALL {
                assert_eq!(
                    output.button(button),
                    if button == target {
                        pressed
                    } else {
                        ButtonState::default()
                    }
                );
            }
        };
        check(&mut mapper, GamepadButton::East);
        // 损坏激活配置：用最后好版本（同路径上次原文）原子修复，映射保持有效，不报错。
        fs::write(&path, "buttons: [").unwrap();
        assert!(receive_device(device().id, Duration::from_millis(600)).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), yaml);
        check(&mut mapper, GamepadButton::East);
        // 损坏修复成功时不投递映射报错。
        let batch = events.try_iter().collect::<Vec<_>>();
        assert!(
            !batch
                .iter()
                .any(|event| matches!(event, Event::Notification(notice) if notice.category == Category::Mapping)),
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
        check(&mut mapper, GamepadButton::East);
        fs::write(&settings_path, "devices: [").unwrap();
        fs::write(&alternate, &original).unwrap();
        // 外部损坏的全局设置由 reload_at 修复为最后好版本，不阻断仍有效的映射配置恢复。
        let restored = receive_device(device().id, Duration::from_secs(3)).unwrap();
        // 全局设置损坏修复成功时不投递设置报错。
        assert!(
            !events.try_iter().any(|event| matches!(event, Event::Notification(notice) if notice.category == Category::Settings))
        );
        assert_eq!(restored.device.id, device().id);
        mapper.replace(restored.profile.clone());
        check(&mut mapper, GamepadButton::South);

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
                .profile
                .clone(),
        );
        check(&mut mapper, GamepadButton::East);
        let mut other_profile = Profile::default();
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
        check(&mut mapper, GamepadButton::East);
    });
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
        watch(watched, vec![initial], sender, Output::discard(), || {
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
        let mut profile = Profile::default();
        profile.layers[0]
            .binding_mut(GamepadButton::South)
            .unwrap()
            .target = targets[i % 4].into();
        save_file(&path, &profile.to_yaml().unwrap(), WriteMode::Overwrite).unwrap();
    }
    // 最终配置与循环中任何份都不同，确保必然触发一次更新。
    let mut final_profile = Profile::default();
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

#[test]
fn startup_recovers_only_the_missing_active_profile() {
    let directory = std::env::temp_dir().join(format!("padnorm-fallback-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let path = Settings::path_in(&directory);
    let model = device();
    let other = padnorm_gamepad::models::find("xbox_360").unwrap();
    let mut settings = Settings::update_at(&path, |settings| {
        let catalog = settings.devices.get_mut(model.id).unwrap();
        catalog.profiles = vec![
            "Default.YAML".into(),
            "丢失.yaml".into(),
            "备用.yaml".into(),
        ];
        catalog.active = "丢失.yaml".into();
        let catalog = settings.devices.get_mut(other.id).unwrap();
        catalog.profiles = vec!["旧配置.yaml".into()];
        catalog.active = "旧配置.yaml".into();
        Ok(())
    })
    .unwrap();
    let original = fs::read_to_string(&path).unwrap();
    let default = directory.join(model.id).join("Default.YAML");
    let missing = default.with_file_name("丢失.yaml");
    // 读取失败不能当成缺失，默认配置无法解析时也不能先切换索引。
    fs::create_dir_all(&missing).unwrap();
    assert!(load_startup(&directory, &mut settings, model).is_err());
    assert!(default.with_file_name("default.yaml").is_file());
    fs::remove_file(default.with_file_name("default.yaml")).unwrap();
    fs::remove_dir(&missing).unwrap();
    fs::write(&default, "layers: [").unwrap();
    assert!(load_startup(&directory, &mut settings, model).is_err());
    assert_eq!(read_text(&path).unwrap(), original);
    assert_eq!(read_text(&default).unwrap(), "layers: [");
    assert_eq!(
        read_text(&backup_path(&default, "layers: [")).unwrap(),
        "layers: ["
    );

    let mut custom = Profile::default();
    custom.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .turbo = true;
    fs::write(&default, custom.to_yaml().unwrap()).unwrap();
    fs::write(default.with_file_name("备用.yaml"), "尚未激活").unwrap();
    fs::write(default.with_file_name("新配置.yaml"), "尚未激活").unwrap();
    let (output, events) = Output::capture();
    let watch = CatalogWatch::load(directory.clone(), settings, &output, &AtomicU64::new(0));
    let profiles = watch.initial_profiles();
    let restored = &profiles[model.id];
    assert_eq!(restored.path, default);
    assert_eq!(restored.profile, custom);
    assert_eq!(restored.catalog.active, "Default.YAML");
    assert_eq!(
        restored.catalog.profiles,
        ["Default.YAML", "备用.yaml", "新配置.yaml"]
    );
    assert!(!missing.exists());
    assert!(events.try_iter().any(|event| matches!(event,
        Event::Profile { snapshot, .. } if Arc::ptr_eq(&snapshot, restored)
    )));
    assert_eq!(profiles[other.id].catalog, Default::default());
    assert!(profiles[other.id].path.is_file());
    assert_eq!(Settings::read_existing_at(&path).unwrap(), watch.settings);
    assert_eq!(
        Snapshot::read(&directory, model).unwrap().catalog,
        restored.catalog
    );
    assert!(fs::read_dir(&directory).unwrap().any(|entry| {
        let path = entry.unwrap().path();
        path.extension().is_some_and(|ext| ext == "bac") && read_text(&path).unwrap() == original
    }));
    restored.create(&directory, "丢失").unwrap();
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn watch_discovers_profile_changes_and_keeps_missing_active_mapping() {
    use std::sync::mpsc;

    let directory = std::env::temp_dir().join(format!("padnorm-discovery-{}", std::process::id()));
    let settings_path = Settings::path_in(&directory);
    let settings = Settings::load_at(&settings_path).unwrap();
    let mut initial = Vec::new();
    for model in padnorm_gamepad::models::DEVICES {
        let snapshot = load_active(&directory, &settings, model).unwrap();
        initial.push(if model.id == device().id {
            snapshot.create(&directory, "B").unwrap()
        } else {
            snapshot
        });
    }

    let (sender, receiver) = mpsc::channel();
    let (output, events) = Output::capture();
    let (stop, stopped) = mpsc::channel::<()>();
    let (done, finished) = mpsc::channel();
    let watched = directory.clone();
    let worker = thread::spawn(move || {
        watch(watched, initial, sender, output, || {
            matches!(stopped.try_recv(), Err(mpsc::TryRecvError::Disconnected))
        });
        let _ = done.send(());
    });
    let active = directory.join(device().id).join("B.yaml");
    let next = || {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let event = events
                .recv_timeout(deadline.checked_duration_since(Instant::now()).unwrap())
                .unwrap();
            if let Event::Profile { snapshot, .. } = event
                && snapshot.device.id == device().id
            {
                assert_eq!(snapshot.catalog.active, "B.yaml");
                assert_eq!(snapshot.path, active);
                return snapshot;
            }
        }
    };
    let apply = |target: GamepadButton| {
        let mut profile = Profile::default();
        profile.layers[0]
            .binding_mut(GamepadButton::South)
            .unwrap()
            .target = target.into();
        save_file(&active, &profile.to_yaml().unwrap(), WriteMode::Overwrite).unwrap();
        let snapshot = next();
        assert_eq!(snapshot.profile, profile);
        assert!(matches!(
            receiver.recv_timeout(Duration::from_secs(2)).unwrap(),
            Update::Profile(applied) if Arc::ptr_eq(&applied, &snapshot)
        ));
    };
    apply(GamepadButton::East);

    let yaml = Profile::default().to_yaml().unwrap();
    for name in ["B.yaml.0123456789abcdef.bac", "C.yaml.tmp", "C.yaml"] {
        fs::write(active.with_file_name(name), &yaml).unwrap();
    }
    assert_eq!(
        next().catalog.profiles,
        ["default.yaml", "B.yaml", "C.yaml"]
    );
    fs::remove_file(active.with_file_name("C.yaml")).unwrap();
    let removed = next();
    assert_eq!(removed.catalog.profiles, ["default.yaml", "B.yaml"]);

    // 仅目录增删和激活文件暂时缺失都不应重置设备映射。
    fs::remove_file(&active).unwrap();
    let missing = next();
    assert_eq!(missing.catalog.profiles, ["default.yaml"]);
    assert_eq!(missing.profile, removed.profile);
    assert_eq!(
        removed.refresh(&directory).unwrap().catalog,
        missing.catalog
    );
    assert!(receiver.try_recv().is_err());
    assert!(!active.exists());
    let current = Settings::read_existing_at(&settings_path).unwrap();
    assert_eq!(current.devices[device().id], missing.catalog);
    apply(GamepadButton::West);

    drop(stop);
    finished.recv_timeout(Duration::from_secs(2)).unwrap();
    worker.join().unwrap();
    fs::remove_dir_all(directory).unwrap();
}

/// 同一个监视器发布起始界面基线，并把实际变更同时交给设备与界面。
#[test]
fn watch_directory_syncs_external_changes_and_stops_promptly() {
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
    let (output, display) = Output::capture();
    let revision = Arc::new(AtomicU64::new(0));
    let catalog = CatalogWatch::load(directory.clone(), settings, &output, &revision);
    // 启动快照在监视线程运行前就能交给显示端，新建订阅不依赖再次读盘。
    let mut baseline = None;
    for event in display.try_iter() {
        if let Event::Profile { snapshot, .. } = event
            && snapshot.device.id == device().id
        {
            baseline = Some(snapshot);
        }
    }
    let baseline = baseline.unwrap();
    assert!(Arc::ptr_eq(
        &baseline,
        &catalog.initial_profiles()[device().id]
    ));
    assert_eq!(baseline.profile, Profile::default());
    let watch_revision = revision.clone();
    let handle = thread::spawn(move || {
        let offline = catalog.directory.join("offline");
        catalog.run(
            sender,
            &output,
            &watch_revision,
            &offline,
            || Ok(()),
            || STOP.load(Ordering::Relaxed),
        );
        let _ = done_tx.send(());
    });
    // 已发布的启动基线不再给设备线程和显示端重复投递。
    assert!(display.recv_timeout(Duration::from_millis(600)).is_err());
    assert!(receiver.try_recv().is_err());
    let mut changed = Profile::default();
    changed.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    revision.store(1, Ordering::Relaxed);
    fs::write(&path, changed.to_yaml().unwrap()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    let synced = loop {
        let event = display
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if let Event::Profile {
            revision, snapshot, ..
        } = event
            && snapshot.device.id == device().id
            && snapshot.profile == changed
        {
            assert_eq!(revision, 1);
            break snapshot;
        }
    };
    assert_eq!(synced.path, path);
    assert!(matches!(
        receiver.recv_timeout(Duration::from_secs(2)).unwrap(),
        Update::Profile(applied) if Arc::ptr_eq(&applied, &synced)
    ));
    STOP.store(true, Ordering::Relaxed);
    assert!(
        done_rx.recv_timeout(Duration::from_secs(2)).is_ok(),
        "挂起的目录通知下监视线程未在 2s 内终止"
    );
    handle.join().unwrap();
    fs::remove_dir_all(directory).unwrap();
}

/// 监视器必须把映射文件读取错误投递到传入的出口。
#[test]
fn mapping_watch_reports_read_errors_to_output() {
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
    for model in padnorm_gamepad::models::DEVICES {
        load_active(&directory, &settings, model).unwrap();
    }
    let initial = load_active(&directory, &settings, device()).unwrap();
    let path = initial.path.clone();
    STOP.store(false, Ordering::Relaxed);
    thread::scope(|scope| {
        let _stop = StopOnDrop;
        let (sender, _receiver) = mpsc::channel();
        let (output, events) = Output::capture();
        let watched = directory.clone();
        scope.spawn(move || {
            watch(watched, vec![initial], sender, output, || {
                STOP.load(Ordering::Relaxed)
            });
        });
        // 激活配置文件换成同名目录：读取必然失败，触发读错误上报。
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut reported = false;
        let directory_name = directory.display().to_string();
        while let Ok(event) =
            events.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
        {
            if matches!(event, Event::Notification(notice)
                if notice.category == Category::Mapping
                    && notice.message.to_string().contains(&directory_name))
            {
                reported = true;
                break;
            }
        }
        assert!(reported, "映射监视未把读错误投递到指定出口");
    });
    fs::remove_dir(&path).unwrap();
    fs::remove_dir_all(directory).unwrap();
}
