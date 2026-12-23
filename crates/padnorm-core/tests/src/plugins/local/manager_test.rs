#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use padnorm_i18n::render_in;
use padnorm_message::Language;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::PhysicalControl;

use super::*;
use crate::integrations::output::Event;
use crate::settings::Settings;

fn error_text(error: io::Error) -> String {
    render_in(Language::ZhHans, &to_text(&error)).into_owned()
}
use crate::plugins::local::preferences::read_preferences;

const GUID: &str = "019b6bae-8fc4-49c9-aef2-2e392d022e7e";
const SECOND_GUID: &str = "00000000-0000-4000-8000-000000000001";

#[test]
fn startup_recovers_interrupted_plugin_installs() {
    use std::io::BufRead;
    use std::io::Read;
    use std::io::Write;
    use std::process::Stdio;

    const CHILD: &str = "PADNORM_TEST_INTERRUPTED_INSTALL";
    if let Some(path) = std::env::var_os(CHILD) {
        change_directory(
            Path::new(&path),
            |staged| {
                fs::write(staged.join("main.lua"), "new")?;
                Ok(DirectoryChange::Replace)
            },
            |_| {
                // 通知父进程在目录已切换、校验尚未完成时强制终止本进程。
                writeln!(io::stdout(), "switched")?;
                io::stdin().read_exact(&mut [0])
            },
            |_| Ok(()),
        )
        .unwrap();
        return;
    }
    let library = std::env::temp_dir().join(format!("padnorm-interrupt-{}", std::process::id()));
    fs::create_dir(&library).unwrap();
    for (source, guid) in [
        (PluginSource::Offline, GUID),
        (PluginSource::Online, SECOND_GUID),
    ] {
        let target = library.join(source.folder()).join("自定义目录");
        for update in [false, true] {
            if update {
                fs::create_dir_all(&target).unwrap();
                fs::write(target.join("main.lua"), "old").unwrap();
                fs::write(
                    target.join("manifest.yaml"),
                    format!(
                        "id: example\nguid: {guid}\nname: {{en: Example}}\nfiles: [main.lua]\n"
                    ),
                )
                .unwrap();
            }
            let mut command = std::process::Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "plugins::local::manager::tests::startup_recovers_interrupted_plugin_installs",
                    "--nocapture",
                ])
                .env(CHILD, &target)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped());
            let mut child = padnorm_platform::process::background(&mut command)
                .spawn()
                .unwrap();
            let mut output = io::BufReader::new(child.stdout.take().unwrap()).lines();
            assert!(output.any(|line| line.unwrap().ends_with("switched")));
            assert_eq!(fs::read(target.join("main.lua")).unwrap(), b"new");
            child.kill().unwrap();
            child.wait().unwrap();
            let restarted = Registry::load(&library).unwrap();
            if update {
                assert_eq!(fs::read(target.join("main.lua")).unwrap(), b"old");
                let entry = restarted.installed(source, guid).unwrap();
                assert_eq!(entry.directory, target);
                assert!(entry.is_registered());
            } else {
                assert!(!target.exists());
            }
        }
    }
    fs::remove_dir_all(library).unwrap();
}

#[test]
fn local_install_preferences_refresh_and_uninstall() {
    if std::env::var_os("PADNORM_TEST_MANAGEMENT_CHILD").is_some() {
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        let source = root.join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("manifest.yaml"), "id: local\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 本地插件, fr: Plugin local}\nbuttons: [{id: action, name: {en: 动作, fr: Action}}]\nlogo: absent.png\n").unwrap();
        let manifest = fs::read_to_string(source.join("manifest.yaml")).unwrap();
        fs::write(
                source.join("manifest.yaml"),
                format!("{manifest}version: '0.1.0'\ndefault_language: fr\nconfig_file: settings/options.yaml\nfiles: [main.lua, settings/options.yaml]\nthemes: [{{id: colors, name: {{en: Colors, fr: Couleurs}}}}]\n"),
            )
            .unwrap();
        fs::create_dir(source.join("settings")).unwrap();
        let declaration = "fields:
  - {id: enabled, name: {fr: Activer}, type: toggle, value: true}
  - {id: strength, name: {fr: Intensité}, type: slider, min: 0, max: 100, step: 1, value: 5, scope: global}
  - {id: activation, name: {fr: Bouton}, type: button, value: {button: west}}
  - {id: local, name: {fr: Local}, type: toggle, value: true, scope: binding}
";
        fs::write(source.join("settings/options.yaml"), declaration).unwrap();
        fs::write(
                source.join("main.lua"),
                "return {init=function() end,reset=function() end,process=function() return {} end,shutdown=function() end,theme=function() return {accent=0x112233} end}",
            )
            .unwrap();
        fs::create_dir(source.join(".git")).unwrap();
        fs::write(source.join(".git/private"), "不应安装").unwrap();
        fs::write(source.join("debug.log"), "不应安装").unwrap();
        fs::write(source.join("settings/private.yaml"), "不应安装").unwrap();
        let wake = Wake::new().unwrap();
        let (output, events) = Output::capture();
        let (commands, received) = mpsc::channel();
        let stopped = std::thread::spawn(move || {
            let mut stops = 0;
            for command in received {
                match command {
                    crate::mapping::gamepad::Command::PluginsChanged { complete } => {
                        complete.send(()).unwrap();
                    }
                    crate::mapping::gamepad::Command::StopPlugin {
                        directory,
                        complete,
                    } => {
                        assert!(directory.join("main.lua").is_file());
                        let replacement = super::directory().unwrap().join("replacement");
                        if replacement.is_dir() {
                            fs::rename(&directory, replacement.with_file_name("previous")).unwrap();
                            fs::rename(replacement, &directory).unwrap();
                        }
                        // 在停机确认与目录切换之间制造冲突，旧目录在备份中，原路径被占用。
                        if directory.join("block-rollback").exists() {
                            let mut device = registry().unwrap();
                            device.suspend_directory(&directory);
                            assert!(!device.enabled(ONLINE_GUID));
                            assert!(registry().unwrap().enabled(ONLINE_GUID));
                            let pending =
                                super::directory().unwrap().join(".fs-kit/online/pending");
                            fs::create_dir(&pending).unwrap();
                            fs::rename(&directory, pending.join(directory.file_name().unwrap()))
                                .unwrap();
                            fs::create_dir(&directory).unwrap();
                        }
                        complete.send(Ok(())).unwrap();
                        stops += 1;
                    }
                    _ => panic!("只应收到插件管理命令"),
                }
            }
            stops
        });
        let local_install =
            |path: &Path| install(&path.join("manifest.yaml"), &commands, &wake, &output);
        let online_install = |path: &Path| {
            install_directory(
                path,
                Some(("https://example.org/repo.yaml", &read_manifest(path)?)),
                &commands,
                &wake,
                &output,
            )
        };
        // 已提交的目录清理不完时，启动应报告警告并继续发布注册表。
        let committed = directory().unwrap().join(".fs-kit/offline/committed");
        fs::create_dir_all(&committed).unwrap();
        let busy = committed.join("busy");
        fs::write(&busy, "").unwrap();
        crate::plugins::publish_current(&output).unwrap();
        let Event::Notification(warning) = events.try_recv().unwrap() else {
            panic!("应报告插件目录清理警告");
        };
        assert_eq!(warning.category, Category::Plugin);
        assert_eq!(warning.level, crate::integrations::output::Level::Warning);
        fs::remove_file(busy).unwrap();
        let Event::PluginRegistry(snapshot) = events.try_recv().unwrap() else {
            panic!("启动时应发布插件注册表");
        };
        assert!(snapshot.entries().is_empty());
        // 从已有空注册表开始，实际放入和移出目录，验证自动发现不会执行新插件。
        let library = directory().unwrap();
        let offline = library.join("offline");
        let online = library.join("online");
        fs::create_dir_all(&offline).unwrap();
        fs::create_dir_all(&online).unwrap();
        let (watch_output, changes) = Output::capture();
        std::thread::scope(|scope| {
            let (stop, stopped_watch) = mpsc::channel::<()>();
            let watch_output = &watch_output;
            let watch_wake = wake.clone();
            let config = root.join("config");
            let settings =
                crate::settings::Settings::load_at(&config.join("settings.yaml")).unwrap();
            let revision = std::sync::atomic::AtomicU64::new(0);
            let catalogs = crate::files::watch::CatalogWatch::load(
                config.clone(),
                settings,
                &Output::discard(),
                &revision,
            );
            let (updates, _receiver) = mpsc::channel();
            let library = library.as_path();
            let watch = scope.spawn(move || {
                catalogs.run(
                    updates,
                    watch_output,
                    &revision,
                    library,
                    || refresh_installed(library, &watch_wake, watch_output),
                    || {
                        matches!(
                            stopped_watch.try_recv(),
                            Err(mpsc::TryRecvError::Disconnected)
                        )
                    },
                )
            });
            let target = offline.join("manual");
            let next = || {
                let Event::PluginRegistry(snapshot) = changes
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap()
                else {
                    panic!("目录发生变化后应发布插件快照");
                };
                snapshot
            };
            fs::rename(&source, &target).unwrap();
            let discovered = next();
            let entry = discovered.installed(PluginSource::Offline, GUID).unwrap();
            assert!(entry.is_registered());
            assert!(!discovered.entry_enabled(entry));
            assert_eq!(discovered.themes().count(), 0);
            fs::write(config.join("dualsense/侧栏.yaml"), "未激活").unwrap();
            assert!(matches!(
                changes.recv_timeout(std::time::Duration::from_secs(5)).unwrap(),
                Event::Profile { snapshot, .. } if snapshot.catalog.profiles == ["default.yaml", "侧栏.yaml"]
            ));
            set_enabled(entry, true, &commands, &wake, watch_output).unwrap();
            assert!(next().enabled(GUID));
            set_enabled(entry, false, &commands, &wake, watch_output).unwrap();
            assert!(!next().enabled(GUID));
            fs::rename(target, &source).unwrap();
            assert!(next().entries().is_empty());
            let target = online.join("manual");
            fs::rename(&source, &target).unwrap();
            let discovered = next();
            let entry = discovered.installed(PluginSource::Online, GUID).unwrap();
            assert!(entry.is_registered());
            assert!(!discovered.entry_enabled(entry));
            fs::rename(target, &source).unwrap();
            let removed = next();
            drop(stop);
            watch.join().unwrap();
            assert!(removed.entries().is_empty());
        });
        let declared = fs::read_to_string(source.join("manifest.yaml")).unwrap();
        for files in [
            "[]",
            "[settings/options.yaml]",
            "[main.lua, missing.dat]",
            "[main.lua, settings]",
        ] {
            fs::write(
                source.join("manifest.yaml"),
                declared.replace("[main.lua, settings/options.yaml]", files),
            )
            .unwrap();
            assert!(local_install(&source).is_err());
            assert!(registry().unwrap().entries().is_empty());
            assert!(!directory().unwrap().join("offline/source").exists());
        }
        fs::write(source.join("manifest.yaml"), declared).unwrap();
        assert!(install(&source.join("main.lua"), &commands, &wake, &output).is_err());
        local_install(&source).unwrap();
        let installed = registry().unwrap();
        let Event::PluginRegistry(snapshot) = events.try_recv().unwrap() else {
            panic!("安装后应发布插件注册表");
        };
        assert!(std::sync::Arc::ptr_eq(&snapshot, &installed));
        let entry = &installed.entries()[0];
        let installed_directory = &entry.directory;
        assert!(local_install(installed_directory).is_err());
        assert_eq!(fs::read_dir(installed_directory).unwrap().count(), 3);
        assert!(installed_directory.join("manifest.yaml").is_file());
        assert!(installed_directory.join("main.lua").is_file());
        assert_eq!(
            fs::read_dir(installed_directory.join("settings"))
                .unwrap()
                .count(),
            1
        );
        assert!(installed_directory.join("settings/options.yaml").is_file());
        assert!(!installed_directory.join(".git").exists());
        assert!(!installed_directory.join("debug.log").exists());
        assert!(!installed_directory.join("settings/private.yaml").exists());
        assert_eq!(installed.entries().len(), 1);
        assert!(installed.entries()[0].is_registered());
        assert!(installed.entries()[0].diagnostics.is_empty());
        assert!(!installed.enabled(GUID));
        let expected = installed.global_config(GUID);
        assert_eq!(expected.fields.len(), 3);
        assert_eq!(installed.configurations[GUID].fields.len(), 4);
        let mut configuration = expected.clone();
        configuration.fields[0].control = ConfigControl::Toggle { value: false };
        let ConfigControl::Slider { value, .. } = &mut configuration.fields[1].control else {
            panic!("应为滑块");
        };
        *value = 50.0;
        configuration.fields[2].control = ConfigControl::Button {
            value: Some(PhysicalControl::Button(
                padnorm_plugin_api::Button::TouchpadSecondRightPress,
            )),
        };
        save_configuration(entry, &expected, configuration.clone(), &wake, &output).unwrap();
        assert_eq!(registry().unwrap().global_config(GUID), configuration);
        assert_eq!(
            with_preferences(Registry::load(&directory().unwrap()).unwrap())
                .unwrap()
                .global_config(GUID),
            configuration
        );
        assert_eq!(
            fs::read_to_string(installed_directory.join("settings/options.yaml")).unwrap(),
            declaration
        );
        let preference_file = preferences_path().unwrap();
        let preferences = read_preferences(&preference_file, |_| false).unwrap();
        let backups = || {
            fs::read_dir(preference_file.parent().unwrap())
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| {
                            name.starts_with("plugins.yaml.") && name.ends_with(".bac")
                        })
                })
                .map(|path| fs::read_to_string(path).unwrap())
                .collect::<Vec<_>>()
        };
        assert!(backups().is_empty());
        let original = fs::read_to_string(&preference_file).unwrap();
        let corrupt = "enabled: [";
        fs::write(&preference_file, corrupt).unwrap();
        let before = registry().unwrap();
        assert!(read_preferences(&preference_file, |_| false).is_err());
        assert_eq!(backups(), [corrupt]);
        assert!(set_enabled(entry, true, &commands, &wake, &output).is_err());
        assert!(Arc::ptr_eq(&before, &registry().unwrap()));
        assert_eq!(fs::read_to_string(&preference_file).unwrap(), corrupt);
        fs::write(&preference_file, original).unwrap();
        assert_eq!(
            preferences[GUID]
                .config
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["activation", "enabled", "strength"]
        );
        // 提交时按字段合并，未动的字段保留磁盘值，同一滑块的冲突不可静默覆盖。
        let mut stale = expected.clone();
        let ConfigControl::Slider { value, .. } = &mut stale.fields[1].control else {
            panic!("应为滑块");
        };
        *value = 30.0;
        assert!(save_configuration(entry, &expected, stale, &wake, &output).is_err());
        save_configuration(entry, &expected, expected.clone(), &wake, &output).unwrap();
        assert_eq!(registry().unwrap().global_config(GUID), configuration);
        let damaged = fs::read_to_string(&preference_file)
            .unwrap()
            .replace(GUID, &GUID.to_ascii_uppercase());
        fs::write(&preference_file, &damaged).unwrap();
        let mut reset = configuration.clone();
        reset.fields[1].control = expected.fields[1].control.clone();
        reset.fields[2].control = ConfigControl::Button { value: None };
        save_configuration(entry, &configuration, reset.clone(), &wake, &output).unwrap();
        let backups = backups();
        assert_eq!(backups.len(), 2);
        assert!(backups.contains(&damaged));
        assert!(
            !registry().unwrap().preferences[GUID]
                .config
                .contains_key("strength")
        );
        assert_eq!(registry().unwrap().global_config(GUID), reset);
        let target = installed.button_targets()[0].clone();
        let original = fs::read_to_string(source.join("manifest.yaml")).unwrap();
        fs::write(
            source.join("manifest.yaml"),
            original
                .replace("id: local", "id: renamed")
                .replace(GUID, "019B6BAE-8FC4-49C9-AEF2-2E392D022E7E"),
        )
        .unwrap();
        assert!(error_text(local_install(&source).unwrap_err()).contains("插件 ID 不同"));
        fs::write(source.join("manifest.yaml"), &original).unwrap();
        let installed_manifest = installed_directory.join("manifest.yaml");
        assert_eq!(fs::read_to_string(&installed_manifest).unwrap(), original);
        // 即使快照仍是原插件，也不能覆盖磁盘上已换成另一 ID 的插件。
        let changed = original.replace("id: local", "id: other");
        fs::write(&installed_manifest, &changed).unwrap();
        assert!(error_text(local_install(&source).unwrap_err()).contains("外部修改"));
        assert!(uninstall(entry, &commands, &wake, &output).is_err());
        assert_eq!(fs::read_to_string(&installed_manifest).unwrap(), changed);
        // 目录已重新扫描，旧页面持有的条目仍不能操作同路径的新插件。
        let refresh = || refresh_installed(&library, &wake, &output).unwrap();
        for guid in [GUID, SECOND_GUID] {
            let text = changed.replace(GUID, guid);
            fs::write(&installed_manifest, &text).unwrap();
            refresh();
            let current = registry().unwrap();
            let new = current.installed(PluginSource::Offline, guid).unwrap();
            assert_eq!(new.directory, entry.directory);
            assert_eq!(new.manifest.as_ref().unwrap().id, "other");
            let form = current.global_config(guid);
            assert!(set_enabled(entry, true, &commands, &wake, &output).is_err());
            assert!(save_configuration(entry, &form, form.clone(), &wake, &output).is_err());
            assert!(uninstall(entry, &commands, &wake, &output).is_err());
            assert_eq!(fs::read_to_string(&installed_manifest).unwrap(), text);
        }
        fs::write(&installed_manifest, &original).unwrap();
        refresh();
        let current = registry().unwrap();
        let entry = current.installed(PluginSource::Offline, GUID).unwrap();
        set_enabled(entry, true, &commands, &wake, &output).unwrap();

        // 停机确认前，外部把整个目录换成另一插件，覆盖和卸载都必须保留它。
        let replacement = library.join("replacement");
        fs::create_dir(&replacement).unwrap();
        fs::write(replacement.join("main.lua"), "-- other").unwrap();
        fs::write(replacement.join("keep.txt"), "保留").unwrap();
        for (update, guid) in [(false, SECOND_GUID), (true, GUID)] {
            let other =
                format!("id: other\nguid: {guid}\nname: {{en: Other}}\nfiles: [main.lua]\n");
            fs::write(replacement.join("manifest.yaml"), &other).unwrap();
            let result = if update {
                local_install(&source)
            } else {
                uninstall(entry, &commands, &wake, &output)
            };
            assert!(result.is_err());
            assert_eq!(fs::read_to_string(&installed_manifest).unwrap(), other);
            assert_eq!(
                fs::read_to_string(installed_directory.join("keep.txt")).unwrap(),
                "保留"
            );
            assert_eq!(registry().unwrap().themes().count(), 0);
            refresh();
            let next = registry().unwrap();
            let new = next.installed(PluginSource::Offline, guid).unwrap();
            assert_eq!(new.directory, entry.directory);
            assert!(new.is_registered());
            assert!(!next.entry_enabled(new));
            fs::rename(installed_directory, &replacement).unwrap();
            fs::rename(library.join("previous"), installed_directory).unwrap();
            refresh();
            assert_eq!(registry().unwrap().themes().count(), 1);
        }
        fs::remove_dir_all(replacement).unwrap();
        // 坏清单不能只凭路径删除，停机时同名目录可能被换成另一份同样损坏的插件。
        let broken = library.join("offline/broken");
        let manifest_path = broken.join("manifest.yaml");
        fs::create_dir(&broken).unwrap();
        fs::write(&manifest_path, "id: [").unwrap();
        fs::write(broken.join("main.lua"), "-- broken").unwrap();
        refresh();
        let broken_entry = || {
            registry()
                .unwrap()
                .entries()
                .iter()
                .find(|entry| entry.directory == broken)
                .unwrap()
                .clone()
        };
        let stale = broken_entry();
        assert!(stale.manifest.is_none());
        fs::write(&manifest_path, [0xff]).unwrap();
        assert!(uninstall(&stale, &commands, &wake, &output).is_err());
        fs::write(&manifest_path, "id: [").unwrap();
        let replacement = library.join("replacement");
        fs::create_dir(&replacement).unwrap();
        fs::write(replacement.join("manifest.yaml"), "id: [").unwrap();
        fs::write(replacement.join("main.lua"), "-- keep").unwrap();
        assert!(uninstall(&stale, &commands, &wake, &output).is_err());
        assert_eq!(fs::read(broken.join("main.lua")).unwrap(), b"-- keep");
        assert!(uninstall(&stale, &commands, &wake, &output).is_err());
        uninstall(&broken_entry(), &commands, &wake, &output).unwrap();
        assert!(!broken.exists());
        assert!(!library.join(".fs-kit/offline/pending").exists());
        fs::remove_dir_all(library.join("previous")).unwrap();
        let second_source = root.join("second-source");
        fs::create_dir(&second_source).unwrap();
        fs::write(
            second_source.join("manifest.yaml"),
            original
                .replace(GUID, SECOND_GUID)
                .replace("version: '0.1.0'\n", ""),
        )
        .unwrap();
        fs::copy(source.join("main.lua"), second_source.join("main.lua")).unwrap();
        fs::create_dir(second_source.join("settings")).unwrap();
        fs::copy(
            source.join("settings/options.yaml"),
            second_source.join("settings/options.yaml"),
        )
        .unwrap();
        local_install(&second_source).unwrap();
        // 本地覆盖不要求清单提供版本号。
        local_install(&second_source).unwrap();
        let both = registry().unwrap();
        assert_eq!(both.manifests().len(), 2);
        assert!(both.manifests().iter().all(|item| item.id == "local"));
        assert_ne!(both.button_targets()[0], both.button_targets()[1]);
        let entry = both.installed(PluginSource::Offline, GUID).unwrap();
        set_enabled(entry, false, &commands, &wake, &output).unwrap();
        let settings_path = crate::files::directory().unwrap().join("settings.yaml");
        let settings = Settings::current_at(&settings_path).unwrap();
        let mut plugin_language = crate::settings::subscribe_language();
        assert_eq!(*plugin_language.borrow_and_update(), settings.language);
        let language = if settings.language == Language::Fr {
            Language::De
        } else {
            Language::Fr
        };
        // 启用等待设备回执，主题等待启用。设备必须能先写完接管记录再回执。
        let (loading, started) = mpsc::channel();
        let (persisted, saved) = mpsc::channel();
        let timeout = std::time::Duration::from_secs(5);
        let selected = std::thread::scope(|scope| {
            let (toggle, device) = mpsc::channel();
            let (wake, output) = (&wake, &output);
            scope.spawn(move || set_enabled(entry, true, &toggle, wake, output).unwrap());
            let Command::PluginsChanged { complete } = device.recv_timeout(timeout).unwrap() else {
                panic!("应收到启用命令");
            };
            let preferences = scope.spawn(|| {
                Settings::save_preferences_at(
                    &settings_path,
                    &settings.repositories,
                    &settings.repositories,
                    crate::settings::PreferenceChanges {
                        language: Some(language),
                        restore_mapping: Some(false),
                    },
                    &Default::default(),
                    |candidate| {
                        loading.send(()).unwrap();
                        let selection = crate::plugins::PluginItemRef {
                            plugin: GUID.into(),
                            id: "colors".into(),
                        };
                        runtime::load_theme(&selection, candidate.language, None).map(drop)
                    },
                )
            });
            started.recv_timeout(timeout).unwrap();
            scope.spawn(|| {
                Settings::save_controller_state_at(&settings_path, |state| {
                    state.mapped.insert(
                        "controller-path".into(),
                        padnorm_gamepad::discovery::RememberedDevice {
                            name: "DualSense Edge".into(),
                            model: "dualsense_edge".into(),
                            targets: vec!["HID\\test".into()],
                        },
                    );
                })
                .unwrap();
                persisted.send(()).unwrap();
            });
            let recorded = saved.recv_timeout(timeout);
            complete.send(()).unwrap();
            recorded.expect("主题等待插件操作时不能阻塞设备写入");
            preferences.join().unwrap().unwrap()
        });
        assert_eq!(
            selected.remembered_devices()["controller-path"],
            "DualSense Edge"
        );
        assert!(registry().unwrap().enabled(GUID));
        assert!(plugin_language.has_changed().unwrap());
        assert_eq!(*plugin_language.borrow_and_update(), language);
        assert_eq!(registry().unwrap().themes().count(), 1);
        set_enabled(entry, false, &commands, &wake, &output).unwrap();
        assert!(!registry().unwrap().enabled(GUID));
        assert_eq!(registry().unwrap().themes().count(), 0);
        assert!(target.plugin_index(&registry().unwrap()).is_some());
        assert_eq!(
            crate::settings::Settings::load_at(&settings_path).unwrap(),
            selected
        );
        assert!(!plugin_language.has_changed().unwrap());
        set_enabled(entry, true, &commands, &wake, &output).unwrap();
        assert_eq!(registry().unwrap().themes().count(), 1);
        let selection = crate::plugins::PluginItemRef {
            plugin: GUID.into(),
            id: "colors".into(),
        };
        let (theme, _) = runtime::load_theme(&selection, language, None).unwrap();
        assert_eq!(registry().unwrap().last_used(GUID), 0);
        theme.record_usage(&wake, &output);
        crate::files::background::wait_for_saves();
        drop(theme);
        let reloaded = with_preferences(Registry::load(&directory().unwrap()).unwrap()).unwrap();
        assert!(reloaded.enabled(GUID));
        assert!(reloaded.last_used(GUID) > 0);
        assert!(!reloaded.enabled(SECOND_GUID));
        assert_eq!(reloaded.last_used(SECOND_GUID), 0);
        assert!(!reloaded.preferences.contains_key("local"));
        // 另一目录的新版缺少配置文件，复制中途失败应恢复旧脚本和原注册快照。
        let update = root.join("local-v2");
        fs::create_dir(&update).unwrap();
        let newer = original
            .replace("0.1.0", "0.2.0")
            .replace(GUID, &GUID.to_ascii_uppercase());
        fs::write(update.join("manifest.yaml"), &newer).unwrap();
        fs::write(update.join("main.lua"), "-- v2").unwrap();
        assert!(local_install(&update).is_err());
        assert_eq!(
            fs::read(installed_directory.join("main.lua")).unwrap(),
            fs::read(source.join("main.lua")).unwrap()
        );
        assert_eq!(registry().unwrap().manifests(), reloaded.manifests());
        fs::create_dir(update.join("settings")).unwrap();
        fs::write(update.join("settings/options.yaml"), declaration).unwrap();
        local_install(&update).unwrap();
        let upgraded = registry().unwrap();
        assert_eq!(fs::read_to_string(&installed_manifest).unwrap(), newer);
        assert!(!directory().unwrap().join("offline/local-v2").exists());
        assert!(upgraded.enabled(GUID));
        assert_eq!(upgraded.last_used(GUID), reloaded.last_used(GUID));
        assert_eq!(upgraded.global_config(GUID), reset);
        assert!(target.plugin_index(&upgraded).is_some());
        // 清单不变也应重载脚本，随后允许用原包降级。
        fs::write(update.join("main.lua"), "-- hotfix").unwrap();
        local_install(&update).unwrap();
        assert_eq!(
            fs::read_to_string(installed_directory.join("main.lua")).unwrap(),
            "-- hotfix"
        );
        assert!(!registry().unwrap().retains_session(&upgraded, GUID));
        local_install(&source).unwrap();
        assert_eq!(registry().unwrap().manifests(), reloaded.manifests());
        assert!(error_text(online_install(&source).unwrap_err()).contains("本地"));
        const ONLINE_GUID: &str = "00000000-0000-4000-8000-000000000002";
        let online_source = root.join("online-source");
        fs::create_dir(&online_source).unwrap();
        let online_manifest = original.replace(GUID, ONLINE_GUID);
        fs::write(online_source.join("manifest.yaml"), &online_manifest).unwrap();
        fs::copy(source.join("main.lua"), online_source.join("main.lua")).unwrap();
        fs::create_dir(online_source.join("settings")).unwrap();
        fs::copy(
            source.join("settings/options.yaml"),
            online_source.join("settings/options.yaml"),
        )
        .unwrap();
        fs::write(online_source.join("debug.log"), "不应安装").unwrap();
        fs::write(online_source.join("settings/private.yaml"), "不应安装").unwrap();
        online_install(&online_source).unwrap();
        assert!(error_text(local_install(&online_source).unwrap_err()).contains("跨来源"));
        let online = with_preferences(Registry::load(&library).unwrap()).unwrap();
        let repo = "https://example.org/repo.yaml";
        let other_repo = "https://other.example.org/repo.yaml";
        let online_entry = online.online_entry(repo, ONLINE_GUID, "local").unwrap();
        assert!(online.online_entry(repo, ONLINE_GUID, "Local").is_none());
        assert!(
            online
                .online_entry(other_repo, ONLINE_GUID, "local")
                .is_none()
        );
        assert!(
            install_directory(
                &online_source,
                Some((other_repo, &read_manifest(&online_source).unwrap())),
                &commands,
                &wake,
                &output,
            )
            .is_err()
        );
        let online_directory = online_entry.directory.clone();
        let prior_preferences = fs::read_to_string(&preference_file).unwrap();
        let external = prior_preferences.replace(repo, other_repo);
        fs::write(&preference_file, &external).unwrap();
        assert!(online_install(&online_source).is_err());
        assert_eq!(fs::read_to_string(&preference_file).unwrap(), external);
        fs::write(&preference_file, prior_preferences).unwrap();
        assert!(!online_directory.join("debug.log").exists());
        assert!(!online_directory.join("settings/private.yaml").exists());
        assert_eq!(
            online_directory,
            directory().unwrap().join("online/online-source")
        );
        assert!(
            online
                .entries()
                .iter()
                .filter(|entry| entry.source == PluginSource::Offline)
                .count()
                == 2
        );
        assert!(!online.enabled(ONLINE_GUID));
        // 同来源的有效副本排序更靠前，刷新时保留原目录，但更新不能依赖这份临时优先权。
        let earlier = directory().unwrap().join("online/a");
        fs::create_dir_all(earlier.join("settings")).unwrap();
        fs::write(earlier.join("manifest.yaml"), &online_manifest).unwrap();
        fs::copy(source.join("main.lua"), earlier.join("main.lua")).unwrap();
        fs::write(earlier.join("settings/options.yaml"), declaration).unwrap();
        let refreshed = online.reload(&directory().unwrap(), None).unwrap();
        // 没有目录记录时，两个同身份的副本都不能自动继承启用状态。
        let previous = fs::read(&preference_file).unwrap();
        let ambiguous = format!("{ONLINE_GUID}: {{id: local, enabled: true}}\n");
        fs::write(&preference_file, &ambiguous).unwrap();
        assert!(
            !with_preferences(refreshed.clone())
                .unwrap()
                .enabled(ONLINE_GUID)
        );
        assert_eq!(fs::read_to_string(&preference_file).unwrap(), ambiguous);
        fs::write(&preference_file, previous).unwrap();
        registry::publish(with_preferences(refreshed).unwrap(), &wake, &output).unwrap();
        let expected_online = online.global_config(ONLINE_GUID);
        let mut edited_online = expected_online.clone();
        edited_online.fields[0].control = ConfigControl::Toggle { value: false };
        let ConfigControl::Slider { value, .. } = &mut edited_online.fields[1].control else {
            panic!("应为滑块");
        };
        *value = 50.0;
        save_configuration(
            online_entry,
            &expected_online,
            edited_online,
            &wake,
            &output,
        )
        .unwrap();
        set_enabled(online_entry, true, &commands, &wake, &output).unwrap();
        save_usage(vec![online_entry.manifest.clone().unwrap()], &wake, &output);
        // 在线更新失败恢复文件、偏好和快照，不改变本地插件。
        let used = registry().unwrap().last_used(ONLINE_GUID);
        assert!(used > 0);
        fs::write(
            online_source.join("manifest.yaml"),
            online_manifest.replace("0.1.0", "0.2.0"),
        )
        .unwrap();
        let updated_declaration = declaration
            .replace("max: 100", "max: 10")
            .replace("value: 5", "value: 8");
        fs::write(
            online_source.join("settings/options.yaml"),
            &updated_declaration,
        )
        .unwrap();
        let error = online_install(&online_source).unwrap_err();
        assert!(error_text(error).contains("GUID 重复"));
        assert_eq!(
            fs::read_to_string(online_directory.join("manifest.yaml")).unwrap(),
            online_manifest
        );
        // 排在前面的副本已损坏，不妨碍更新原目录。
        fs::remove_file(earlier.join("settings/options.yaml")).unwrap();
        let preferences = preferences_path().unwrap();
        let saved_preferences = preferences.with_extension("saved");
        fs::rename(&preferences, &saved_preferences).unwrap();
        fs::create_dir(&preferences).unwrap();
        assert!(online_install(&online_source).is_err());
        assert_eq!(
            fs::read_to_string(online_directory.join("manifest.yaml")).unwrap(),
            online_manifest
        );
        assert!(registry().unwrap().enabled(ONLINE_GUID));
        fs::remove_dir(&preferences).unwrap();
        fs::rename(&saved_preferences, &preferences).unwrap();
        fs::write(online_directory.join("block-rollback"), "").unwrap();
        let error = online_install(&online_source).unwrap_err();
        assert!(error_text(error).contains("恢复旧插件"));
        assert!(online_install(&online_source).is_err());
        assert!(set_enabled(online_entry, true, &commands, &wake, &output).is_err());
        let current = registry().unwrap();
        let local = current.installed(PluginSource::Offline, GUID).unwrap();
        save_usage(vec![local.manifest.clone().unwrap()], &wake, &output);
        let blocked = registry().unwrap();
        let manifest = online_entry.manifest.as_ref().unwrap();
        assert!(!blocked.needs_session(manifest));
        assert!(
            blocked
                .themes()
                .all(|(plugin, _)| plugin.guid != ONLINE_GUID)
        );
        assert!(blocked.enabled(GUID));
        assert!(blocked.preferences[ONLINE_GUID].enabled);
        fs::remove_dir(&online_directory).unwrap();
        set_enabled(online_entry, true, &commands, &wake, &output).unwrap();
        assert!(registry().unwrap().needs_session(manifest));
        assert_eq!(
            fs::read_to_string(online_directory.join("manifest.yaml")).unwrap(),
            online_manifest
        );
        fs::remove_file(online_directory.join("block-rollback")).unwrap();
        online_install(&online_source).unwrap();
        let updated = registry().unwrap();
        let restarted = Registry::load(&directory().unwrap()).unwrap();
        assert_eq!(restarted.manifests(), updated.manifests());
        assert_eq!(
            updated
                .manifests()
                .iter()
                .find(|item| item.guid == ONLINE_GUID)
                .unwrap()
                .version,
            "0.2.0"
        );
        assert!(updated.enabled(ONLINE_GUID));
        assert_eq!(updated.last_used(ONLINE_GUID), used);
        let fields = updated.global_config(ONLINE_GUID).fields;
        assert_eq!(fields[0].control, ConfigControl::Toggle { value: false });
        assert!(matches!(
            fields[1].control,
            ConfigControl::Slider { value: 8.0, .. }
        ));
        assert_eq!(
            updated.preferences[ONLINE_GUID].config["strength"],
            ConfigValue::Slider(50.0)
        );
        assert!(target.plugin_index(&updated).is_some());
        assert!(!updated.enabled(SECOND_GUID));
        assert_eq!(
            fs::read_to_string(installed.entries()[0].directory.join("manifest.yaml")).unwrap(),
            original
        );
        let online_entry = updated
            .installed(PluginSource::Online, ONLINE_GUID)
            .unwrap();
        uninstall(online_entry, &commands, &wake, &output).unwrap();
        let saved = read_preferences(&preference_file, |_| false).unwrap();
        assert!(!saved.contains_key(ONLINE_GUID));
        assert!(saved[GUID].enabled);
        let remaining = registry().unwrap();
        let failed = remaining
            .installed(PluginSource::Online, ONLINE_GUID)
            .unwrap();
        assert_eq!(failed.directory, earlier);
        assert!(!failed.is_registered());
        assert!(remaining.online_entry(repo, ONLINE_GUID, "local").is_none());
        assert!(!remaining.enabled(ONLINE_GUID));
        fs::remove_dir_all(earlier).unwrap();
        assert_eq!(
            crate::settings::Settings::load_at(&settings_path).unwrap(),
            selected
        );
        let entry = remaining.installed(PluginSource::Offline, GUID).unwrap();
        uninstall(entry, &commands, &wake, &output).unwrap();
        assert_eq!(
            crate::settings::Settings::load_at(&settings_path).unwrap(),
            selected
        );
        assert_eq!(registry().unwrap().entries().len(), 1);
        assert!(!registry().unwrap().enabled(SECOND_GUID));
        let second = remaining
            .installed(PluginSource::Offline, SECOND_GUID)
            .unwrap();
        // 清单已损坏且提交后暂时不能清理偏好，重启只补清理，不恢复插件。
        fs::write(second.directory.join("manifest.yaml"), [0xff, 0xfe]).unwrap();
        refresh();
        let broken = registry().unwrap();
        assert!(broken.entries()[0].manifest.is_none());
        fs::rename(&preferences, &saved_preferences).unwrap();
        fs::create_dir(&preferences).unwrap();
        uninstall(&broken.entries()[0], &commands, &wake, &output).unwrap();
        assert!(registry().unwrap().entries().is_empty());
        assert!(!second.directory.exists());
        fs::remove_dir(&preferences).unwrap();
        fs::rename(&saved_preferences, &preferences).unwrap();
        assert!(
            read_preferences(&preferences, |_| false)
                .unwrap()
                .contains_key(SECOND_GUID)
        );
        assert!(Registry::load(&library).unwrap().entries().is_empty());
        assert!(
            read_preferences(&preferences, |_| false)
                .unwrap()
                .is_empty()
        );
        assert!(source.join("main.lua").is_file());
        assert!(target.plugin_index(&registry().unwrap()).is_none());
        // 重装后映射引用仍可用，插件偏好和全局配置恢复默认。
        local_install(&source).unwrap();
        assert_eq!(target, registry().unwrap().button_targets()[0]);
        assert!(!registry().unwrap().enabled(GUID));
        assert_eq!(registry().unwrap().global_config(GUID), expected);
        fs::write(
                source.join("manifest.yaml"),
                "id: broken\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 损坏插件}\nbuttons: [{id: a, name: {en: A}}, {id: a, name: {en: B}}]\n",
            )
            .unwrap();
        assert!(local_install(&source).is_err());
        drop(commands);
        // 提前发现冲突时不能停止插件。
        assert_eq!(stopped.join().unwrap(), 16);
        assert_eq!(registry().unwrap().entries().len(), 1);
        let mut external = crate::settings::Settings::current_at(&settings_path).unwrap();
        external.language = Language::Ja;
        fs::write(&settings_path, serde_saphyr::to_string(&external).unwrap()).unwrap();
        crate::settings::Settings::reload_at(&settings_path).unwrap();
        assert!(plugin_language.has_changed().unwrap());
        assert_eq!(*plugin_language.borrow_and_update(), Language::Ja);
        return;
    }
    // 独立进程拥有独立 EXE 同级目录，不触碰真实插件库和全局 OnceLock。
    let root = std::env::temp_dir().join(format!("padnorm-management-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let executable = root.join("probe.exe");
    fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
    let mut command = std::process::Command::new(&executable);
    command
        .args([
            "--exact",
            "plugins::local::manager::tests::local_install_preferences_refresh_and_uninstall",
            "--nocapture",
        ])
        .env("PADNORM_TEST_MANAGEMENT_CHILD", "1");
    let status = padnorm_platform::process::background(&mut command)
        .status()
        .unwrap();
    let result = fs::remove_dir_all(&root);
    assert!(status.success());
    result.unwrap();
}
