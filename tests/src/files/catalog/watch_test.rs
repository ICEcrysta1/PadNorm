#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::fs;
use std::thread;

use super::*;
use crate::files::io::WriteMode;
use crate::files::io::save_file;
use crate::mapping::GamepadButton;
use crate::mapping::Mapper;
use crate::mapping::gamepad::outputs::tests::DualSenseReport as DualSenseInputReport;
use crate::mapping::gamepad::outputs::tests::dualsense_input;
use crate::mapping::gamepad::outputs::tests::encode_dualsense as encode;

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
    CatalogWatch {
        directory,
        settings,
        profiles,
    }
    .run(
        updates,
        Output::new(|_| {}),
        Arc::new(AtomicU64::new(0)),
        should_stop,
    );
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
fn file_creation_reload_recovery_and_no_overwrite() {
    let _guard = crate::integrations::output::serial_guard();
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
        let batch = crate::integrations::output::drain_matching(&directory.display().to_string());
        assert!(
            !batch
                .iter()
                .any(|item| item.category == crate::integrations::output::Category::Mapping),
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
            !crate::integrations::output::drain_matching(&directory.display().to_string())
                .iter()
                .any(|item| item.category == crate::integrations::output::Category::Settings)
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
    let (display_sender, display) = mpsc::channel();
    let output = Output::new(move |event| {
        let _ = display_sender.send(event);
    });
    let revision = Arc::new(AtomicU64::new(0));
    let catalog = CatalogWatch::load(directory.clone(), settings, &output, &revision);
    // 启动快照在监视线程运行前就能交给显示端，新建订阅不依赖再次读盘。
    let mut baseline = None;
    for event in display.try_iter() {
        if let Event::Profile { id, snapshot, .. } = event
            && id == device().id
        {
            baseline = Some(snapshot);
        }
    }
    let baseline = baseline.unwrap();
    assert_eq!(baseline.profile, Profile::for_device(device()));
    let watch_revision = revision.clone();
    let handle = thread::spawn(move || {
        catalog.run(sender, output, watch_revision, || {
            STOP.load(Ordering::Relaxed)
        });
        let _ = done_tx.send(());
    });
    // 已发布的启动基线不再给设备线程和显示端重复投递。
    assert!(display.recv_timeout(Duration::from_millis(600)).is_err());
    assert!(receiver.try_recv().is_err());
    let mut changed = Profile::for_device(device());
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
            id,
            revision,
            snapshot,
            ..
        } = event
            && id == device().id
            && snapshot.profile == changed
        {
            assert_eq!(revision, 1);
            break snapshot;
        }
    };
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

/// 监视器必须把映射文件读取错误投递到消息队列。
#[test]
fn mapping_watch_reports_read_errors_to_messages() {
    let _guard = crate::integrations::output::serial_guard();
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
            if crate::integrations::output::drain_matching(&directory.display().to_string())
                .iter()
                .any(|item| item.category == crate::integrations::output::Category::Mapping)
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
