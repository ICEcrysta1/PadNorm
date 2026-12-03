#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use padnorm_i18n::render_in;
use padnorm_message::Language;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::Control;
use padnorm_plugin_api::DiagnosticLevel;

use super::*;
use crate::integrations::output::Event;

fn error_text(error: io::Error) -> String {
    render_in(Language::ZhHans, &Text::from(error)).into_owned()
}
use crate::plugins::preferences::read_preferences;

const GUID: &str = "019b6bae-8fc4-49c9-aef2-2e392d022e7e";
const SECOND_GUID: &str = "00000000-0000-4000-8000-000000000001";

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
                format!("{manifest}default_language: fr\nconfig: settings/options.yaml\nfiles: [main.lua, settings/options.yaml]\nthemes: [{{id: colors, name: {{en: Colors, fr: Couleurs}}}}]\n"),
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
                "return {init=function() end,reset=function() end,process=function() return {} end,shutdown=function() end}",
            )
            .unwrap();
        fs::create_dir(source.join(".git")).unwrap();
        fs::write(source.join(".git/private"), "不应安装").unwrap();
        fs::write(source.join("debug.log"), "不应安装").unwrap();
        fs::write(source.join("settings/private.yaml"), "不应安装").unwrap();
        let wake = Wake::new().unwrap();
        let (output, events) = Output::capture();
        crate::plugins::publish_current(&output).unwrap();
        let Event::PluginRegistry(snapshot) = events.try_recv().unwrap() else {
            panic!("启动时应发布插件注册表");
        };
        assert!(snapshot.entries().is_empty());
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
            assert!(install(&source.join("manifest.yaml"), &wake, &output).is_err());
            assert!(registry().unwrap().entries().is_empty());
            assert!(!directory().unwrap().join("offline/source").exists());
        }
        fs::write(source.join("manifest.yaml"), declared).unwrap();
        install(&source.join("manifest.yaml"), &wake, &output).unwrap();
        let installed = registry().unwrap();
        let Event::PluginRegistry(snapshot) = events.try_recv().unwrap() else {
            panic!("安装后应发布插件注册表");
        };
        assert!(std::sync::Arc::ptr_eq(&snapshot, &installed));
        let installed_directory = &installed.entries()[0].directory;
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
        assert_eq!(
            installed.entries()[0].diagnostics[0].level,
            DiagnosticLevel::Warning
        );
        assert!(!installed.enabled(GUID));
        let expected = installed.configuration(GUID);
        assert_eq!(expected.fields.len(), 3);
        assert_eq!(installed.configurations[GUID].fields.len(), 4);
        let mut configuration = expected.clone();
        configuration.fields[0].control = ConfigControl::Toggle { value: false };
        let ConfigControl::Slider { value, .. } = &mut configuration.fields[1].control else {
            panic!("应为滑块");
        };
        *value = 50.0;
        configuration.fields[2].control = ConfigControl::Button {
            value: Some(Control::Button(padnorm_plugin_api::Button::East)),
        };
        let installed_directory = &installed.entries()[0].directory;
        save_configuration(
            installed_directory,
            &expected,
            configuration.clone(),
            &wake,
            &output,
        )
        .unwrap();
        assert_eq!(registry().unwrap().configuration(GUID), configuration);
        assert_eq!(
            with_preferences(Registry::load(&directory().unwrap()).unwrap())
                .unwrap()
                .configuration(GUID),
            configuration
        );
        assert_eq!(
            fs::read_to_string(installed_directory.join("settings/options.yaml")).unwrap(),
            declaration
        );
        let preferences = read_preferences(&preferences_path().unwrap()).unwrap();
        assert_eq!(
            preferences[GUID]
                .config
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["activation", "enabled", "strength"]
        );
        assert!(
            save_configuration(
                installed_directory,
                &expected,
                expected.clone(),
                &wake,
                &output
            )
            .is_err()
        );
        let mut reset = configuration.clone();
        reset.fields[1].control = expected.fields[1].control.clone();
        save_configuration(
            installed_directory,
            &configuration,
            reset.clone(),
            &wake,
            &output,
        )
        .unwrap();
        assert!(
            !registry().unwrap().preferences[GUID]
                .config
                .contains_key("strength")
        );
        assert_eq!(registry().unwrap().configuration(GUID), reset);
        let target = installed.button_targets()[0].clone();
        assert!(install(&source.join("manifest.yaml"), &wake, &output).is_err());
        let original = fs::read_to_string(source.join("manifest.yaml")).unwrap();
        fs::write(
            source.join("manifest.yaml"),
            original
                .replace("id: local", "id: renamed")
                .replace(GUID, "019B6BAE-8FC4-49C9-AEF2-2E392D022E7E"),
        )
        .unwrap();
        assert!(
            error_text(install(&source.join("manifest.yaml"), &wake, &output).unwrap_err())
                .contains("相同 GUID")
        );
        fs::write(source.join("manifest.yaml"), &original).unwrap();
        assert!(
            directory()
                .unwrap()
                .join("offline/source/main.lua")
                .is_file()
        );
        let second_source = root.join("second-source");
        fs::create_dir(&second_source).unwrap();
        fs::write(
            second_source.join("manifest.yaml"),
            original.replace(GUID, SECOND_GUID),
        )
        .unwrap();
        fs::copy(source.join("main.lua"), second_source.join("main.lua")).unwrap();
        fs::create_dir(second_source.join("settings")).unwrap();
        fs::copy(
            source.join("settings/options.yaml"),
            second_source.join("settings/options.yaml"),
        )
        .unwrap();
        install(&second_source.join("manifest.yaml"), &wake, &output).unwrap();
        let both = registry().unwrap();
        assert_eq!(both.manifests().len(), 2);
        assert!(both.manifests().iter().all(|item| item.id == "local"));
        assert_ne!(both.button_targets()[0], both.button_targets()[1]);
        let second_directory = directory().unwrap().join("offline/second-source");
        let (commands, received) = mpsc::channel();
        let stopped = std::thread::spawn(move || {
            let mut remaining = 5;
            loop {
                match received.recv().unwrap() {
                    crate::mapping::gamepad::Command::PluginsChanged { complete } => {
                        complete.send(()).unwrap();
                    }
                    crate::mapping::gamepad::Command::StopPlugin {
                        directory,
                        complete,
                    } => {
                        assert!(directory.join("main.lua").is_file());
                        complete.send(Ok(())).unwrap();
                        remaining -= 1;
                        if remaining == 0 {
                            break;
                        }
                    }
                    _ => panic!("只应收到插件管理命令"),
                }
            }
        });
        set_enabled(GUID, true, &commands, &wake, &output).unwrap();
        assert!(registry().unwrap().enabled(GUID));
        let settings_path = crate::files::directory().unwrap().join("settings.yaml");
        let theme = padnorm_plugin_api::ControlId {
            plugin: GUID.into(),
            id: "colors".into(),
        };
        crate::settings::Settings::save_controller_state_at(&settings_path, |state| {
            state
                .mapped
                .insert("controller-path".into(), vec!["HID\\test".into()]);
            state
                .device_names
                .insert("controller-path".into(), "DualSense Edge".into());
        })
        .unwrap();
        let settings = crate::settings::Settings::current_at(&settings_path).unwrap();
        let mut plugin_language = crate::settings::subscribe_language();
        assert_eq!(*plugin_language.borrow_and_update(), settings.language);
        let language = if settings.language == Language::Fr {
            Language::De
        } else {
            Language::Fr
        };
        let mut selected = crate::settings::Settings::save_preferences_at(
            &settings_path,
            &settings.repositories,
            &settings.repositories,
            crate::settings::PreferenceChanges {
                language: Some(language),
                theme: Some(Some(theme.clone())),
                restore_mapping: Some(false),
            },
            &Default::default(),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(selected.theme, Some(theme.clone()));
        assert!(plugin_language.has_changed().unwrap());
        assert_eq!(*plugin_language.borrow_and_update(), language);
        // 仓库等其它偏好保存时，保留磁盘上已经选中的主题。
        assert_eq!(
            crate::settings::Settings::save_preferences_at(
                &settings_path,
                &settings.repositories,
                &settings.repositories,
                crate::settings::PreferenceChanges::default(),
                &Default::default(),
                |_| Ok(()),
            )
            .unwrap()
            .theme,
            Some(theme.clone()),
        );
        assert!(!plugin_language.has_changed().unwrap());
        assert_eq!(registry().unwrap().themes().count(), 1);
        set_enabled(GUID, false, &commands, &wake, &output).unwrap();
        assert!(!registry().unwrap().enabled(GUID));
        assert_eq!(registry().unwrap().themes().count(), 0);
        assert!(target.plugin(&registry().unwrap()).is_some());
        selected.theme = None;
        assert_eq!(
            crate::settings::Settings::load_at(&settings_path).unwrap(),
            selected
        );
        assert!(
            fs::read_to_string(&settings_path)
                .unwrap()
                .contains("theme: default")
        );
        // 晚到的保存不能重新写入已停用的主题；其它偏好照常保存。
        let saved = crate::settings::Settings::save_preferences_at(
            &settings_path,
            &selected.repositories,
            &selected.repositories,
            crate::settings::PreferenceChanges {
                language: Some(selected.language),
                theme: Some(Some(theme.clone())),
                restore_mapping: Some(selected.restore_mapping),
            },
            &Default::default(),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(saved, selected);
        set_enabled(GUID, true, &commands, &wake, &output).unwrap();
        assert_eq!(
            crate::settings::Settings::load_at(&settings_path)
                .unwrap()
                .theme,
            None
        );
        selected = crate::settings::Settings::save_preferences_at(
            &settings_path,
            &selected.repositories,
            &selected.repositories,
            crate::settings::PreferenceChanges {
                language: Some(selected.language),
                theme: Some(Some(theme)),
                restore_mapping: Some(selected.restore_mapping),
            },
            &Default::default(),
            |_| Ok(()),
        )
        .unwrap();
        record_usage(vec![GUID.into()], wake.clone(), &output);
        let reloaded = with_preferences(Registry::load(&directory().unwrap()).unwrap()).unwrap();
        assert!(reloaded.enabled(GUID));
        assert!(reloaded.last_used(GUID) > 0);
        assert!(!reloaded.enabled(SECOND_GUID));
        assert_eq!(reloaded.last_used(SECOND_GUID), 0);
        assert!(!reloaded.preferences.contains_key("local"));
        assert!(
            error_text(install_downloaded(GUID, &source, &commands, &wake, &output).unwrap_err())
                .contains("本地")
        );
        const ONLINE_GUID: &str = "00000000-0000-4000-8000-000000000002";
        let online_source = root.join("online-source");
        fs::create_dir(&online_source).unwrap();
        let online_manifest = format!("{}version: '0.1.0'\n", original.replace(GUID, ONLINE_GUID));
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
        install_downloaded(ONLINE_GUID, &online_source, &commands, &wake, &output).unwrap();
        let online = registry().unwrap();
        let online_entry = online
            .entries()
            .iter()
            .find(|entry| entry.source == PluginSource::Online)
            .unwrap();
        let online_directory = online_entry.directory.clone();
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
        let expected_online = online.configuration(ONLINE_GUID);
        let mut edited_online = expected_online.clone();
        edited_online.fields[0].control = ConfigControl::Toggle { value: false };
        let ConfigControl::Slider { value, .. } = &mut edited_online.fields[1].control else {
            panic!("应为滑块");
        };
        *value = 50.0;
        save_configuration(
            &online_directory,
            &expected_online,
            edited_online,
            &wake,
            &output,
        )
        .unwrap();
        set_enabled(ONLINE_GUID, true, &commands, &wake, &output).unwrap();
        record_usage(vec![ONLINE_GUID.into()], wake.clone(), &output);
        // 在线更新失败恢复文件、偏好和快照，不改变本地插件。
        let used = registry().unwrap().last_used(ONLINE_GUID);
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
        let preferences = preferences_path().unwrap();
        let saved_preferences = preferences.with_extension("saved");
        fs::rename(&preferences, &saved_preferences).unwrap();
        fs::create_dir(&preferences).unwrap();
        assert!(
            install_downloaded(ONLINE_GUID, &online_source, &commands, &wake, &output).is_err()
        );
        assert_eq!(
            fs::read_to_string(online_directory.join("manifest.yaml")).unwrap(),
            online_manifest
        );
        assert!(registry().unwrap().enabled(ONLINE_GUID));
        fs::remove_dir(&preferences).unwrap();
        fs::rename(saved_preferences, &preferences).unwrap();
        install_downloaded(ONLINE_GUID, &online_source, &commands, &wake, &output).unwrap();
        let updated = registry().unwrap();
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
        let fields = updated.configuration(ONLINE_GUID).fields;
        assert_eq!(fields[0].control, ConfigControl::Toggle { value: false });
        assert!(matches!(
            fields[1].control,
            ConfigControl::Slider { value: 8.0, .. }
        ));
        assert_eq!(
            updated.preferences[ONLINE_GUID].config["strength"],
            ConfigValue::Slider(50.0)
        );
        assert!(target.plugin(&updated).is_some());
        assert!(!updated.enabled(SECOND_GUID));
        assert_eq!(
            fs::read_to_string(installed.entries()[0].directory.join("manifest.yaml")).unwrap(),
            original
        );
        uninstall(&online_directory, &commands, &wake, &output).unwrap();
        assert_eq!(
            crate::settings::Settings::load_at(&settings_path).unwrap(),
            selected
        );
        uninstall(&installed.entries()[0].directory, &commands, &wake, &output).unwrap();
        selected.theme = None;
        assert_eq!(
            crate::settings::Settings::load_at(&settings_path).unwrap(),
            selected
        );
        assert!(
            fs::read_to_string(&settings_path)
                .unwrap()
                .contains("theme: default")
        );
        assert_eq!(registry().unwrap().entries().len(), 1);
        assert!(!registry().unwrap().enabled(SECOND_GUID));
        uninstall(&second_directory, &commands, &wake, &output).unwrap();
        stopped.join().unwrap();
        assert!(registry().unwrap().entries().is_empty());
        assert!(source.join("main.lua").is_file());
        assert!(target.plugin(&registry().unwrap()).is_none());
        // 重新安装、控制表重排后，保留在草稿中的引用仍指向原 GUID 和控件 ID。
        install(&source.join("manifest.yaml"), &wake, &output).unwrap();
        assert_eq!(target, registry().unwrap().button_targets()[0]);
        assert!(!registry().unwrap().enabled(GUID));
        assert_eq!(registry().unwrap().configuration(GUID), reset);
        fs::write(
                source.join("manifest.yaml"),
                "id: broken\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 损坏插件}\nbuttons: [{id: a, name: {en: A}}, {id: a, name: {en: B}}]\n",
            )
            .unwrap();
        assert!(install(&source.join("manifest.yaml"), &wake, &output).is_err());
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
            "plugins::manager::tests::local_install_preferences_refresh_and_uninstall",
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
