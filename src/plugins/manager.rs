//! 本地插件的全局偏好、安装与卸载；文件操作在界面后台任务中执行。

use super::{PluginSource, Registry, directory, registry, runtime::Wake};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    time::{SystemTime, UNIX_EPOCH},
};

static OPERATIONS: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Preference {
    pub enabled: bool,
    pub last_used: u64,
}

impl Default for Preference {
    fn default() -> Self {
        Self {
            enabled: true,
            last_used: 0,
        }
    }
}

fn preferences_path() -> io::Result<PathBuf> {
    Ok(crate::settings::directory()?.join("plugins.yaml"))
}

pub(super) fn with_preferences(mut registry: Registry) -> io::Result<Registry> {
    registry.preferences = match fs::read_to_string(preferences_path()?) {
        Ok(text) => serde_saphyr::from_str(&text).map_err(io::Error::other)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
        Err(error) => return Err(error),
    };
    Ok(registry)
}

impl Registry {
    pub(crate) fn enabled(&self, guid: &str) -> bool {
        self.preferences.get(guid).is_none_or(|item| item.enabled)
    }
    pub(crate) fn last_used(&self, guid: &str) -> u64 {
        self.preferences.get(guid).map_or(0, |item| item.last_used)
    }
}

fn save(registry: Registry, wake: &Wake) -> io::Result<()> {
    let path = preferences_path()?;
    let text = serde_saphyr::to_string(&registry.preferences).map_err(io::Error::other)?;
    crate::settings::create_if_missing(&path, "{}\n")?;
    let original = fs::read_to_string(&path)?;
    crate::settings::save_file(
        &path,
        &text,
        crate::settings::WriteMode::IfUnchanged(&original),
    )?;
    super::publish(registry)?;
    wake.signal();
    Ok(())
}

pub(crate) fn set_enabled(
    guid: &str,
    enabled: bool,
    commands: &mpsc::Sender<crate::devices::Command>,
    wake: &Wake,
) -> io::Result<()> {
    let _operation = OPERATIONS.lock().expect("插件管理操作锁异常");
    let mut registry = (*registry()?).clone();
    if !registry.manifests.iter().any(|item| item.guid == guid) {
        return Err(io::Error::other(i18n!(err_plugin_invalid_manifest)));
    }
    registry
        .preferences
        .entry(guid.to_owned())
        .or_default()
        .enabled = enabled;
    save(registry, wake)?;
    let (complete, applied) = mpsc::channel();
    let notification = commands
        .send(crate::devices::Command::PluginsChanged { complete })
        .map_err(|_| io::Error::other(i18n!(err_device_thread_stopped)))
        .and_then(|_| {
            wake.signal();
            // 确认设备线程观察到本次开关，快速停用再启用也不会被快照合并掉。
            applied
                .recv()
                .map_err(|_| io::Error::other(i18n!(err_plugin_toggle_interrupted)))
        });
    let settings = crate::settings::Settings::reconcile_theme_at(
        &crate::settings::directory()?.join("settings.yaml"),
    );
    notification.and(settings.map(|_| ()))
}

/// 保存插件声明的当前值，发布新快照以重建对应会话。
pub(crate) fn save_configuration(
    directory: &Path,
    expected: &padnorm_plugin_api::Configuration,
    configuration: padnorm_plugin_api::Configuration,
    wake: &Wake,
) -> io::Result<()> {
    let _operation = OPERATIONS.lock().expect("插件管理操作锁异常");
    let mut registry = (*registry()?).clone();
    let entry = registry
        .entries
        .iter()
        .find(|entry| entry.directory == directory && entry.is_registered())
        .ok_or_else(|| io::Error::other(i18n!(err_plugin_missing_manifest)))?;
    let manifest = entry.manifest.as_ref().expect("有效插件声明");
    let path = super::configuration_path(
        directory,
        manifest
            .config
            .as_deref()
            .ok_or_else(|| io::Error::other(i18n!(err_plugin_no_config)))?,
    )?;
    let original = fs::read_to_string(&path)?;
    let current: padnorm_plugin_api::Configuration =
        serde_saphyr::from_str(&original).map_err(io::Error::other)?;
    if &current != expected {
        return Err(io::Error::other(i18n!(err_plugin_config_changed)));
    }
    super::validate_configuration(
        &configuration,
        manifest.default_language.as_deref().unwrap_or("en"),
    )?;
    let guid = manifest.guid.clone();
    let text = serde_saphyr::to_string(&configuration).map_err(io::Error::other)?;
    crate::settings::save_file(
        &path,
        &text,
        crate::settings::WriteMode::IfUnchanged(&original),
    )?;
    registry.configurations.insert(guid, configuration);
    super::publish(registry)?;
    wake.signal();
    Ok(())
}

/// 首次成功进入运行状态才记录使用时间，不将打开详情算作使用。
pub(crate) fn record_usage(guids: Vec<String>, wake: Wake) {
    let result = (|| {
        let _operation = OPERATIONS.lock().expect("插件管理操作锁异常");
        let mut registry = (*registry()?).clone();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs();
        for guid in guids {
            if registry.manifests.iter().any(|item| item.guid == guid) {
                registry.preferences.entry(guid).or_default().last_used = now;
            }
        }
        save(registry, &wake)
    })();
    if let Err(error) = result {
        eprintln!("{}", i18n!(err_plugin_save_usage, error = error));
    }
}

// 选择能力声明文件，仅安装 files 清单中的 Lua、模块及图片。
pub(crate) fn choose_manifest() -> io::Result<Option<PathBuf>> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut file = vec![0u16; 32768];
    let filter: Vec<u16> = i18n!(err_plugin_manifest_filter).encode_utf16().collect();
    let title: Vec<u16> = i18n!(err_plugin_manifest_title).encode_utf16().collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..unsafe { std::mem::zeroed() }
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(None)
        } else {
            Err(io::Error::other(i18n!(err_plugin_open_file, error = error)))
        };
    }
    use std::os::windows::ffi::OsStringExt;
    let end = file
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(file.len());
    Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(
        &file[..end],
    ))))
}

pub(crate) fn install(manifest_path: &Path, wake: &Wake) -> io::Result<()> {
    let _operation = OPERATIONS.lock().expect("插件管理操作锁异常");
    install_directory(manifest_path, wake, PluginSource::Offline, None)
}

/// 下载完成后才进入安装锁；更新时先停止旧进程，失败则恢复旧目录及快照。
pub(crate) fn install_online(
    plugin: &super::repository::Plugin,
    commands: &mpsc::Sender<crate::devices::Command>,
    wake: &Wake,
) -> io::Result<()> {
    super::validate_guid(&plugin.guid)?;
    let scratch = std::env::temp_dir().join(format!(
        "padnorm-download-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos()
    ));
    let source = scratch.join(&plugin.guid);
    let result = (|| {
        super::repository::download(plugin, &source)?;
        install_downloaded(&plugin.guid, &source, commands, wake)
    })();
    let cleanup = if scratch.exists() {
        fs::remove_dir_all(&scratch)
    } else {
        Ok(())
    };
    result.and(cleanup)
}

fn install_downloaded(
    guid: &str,
    source: &Path,
    commands: &mpsc::Sender<crate::devices::Command>,
    wake: &Wake,
) -> io::Result<()> {
    let _operation = OPERATIONS.lock().expect("插件管理操作锁异常");
    let current = registry()?;
    let existing = current.entries().iter().find(|entry| {
        entry
            .manifest
            .as_ref()
            .is_some_and(|item| item.guid == guid)
    });
    let Some(existing) = existing else {
        return install_directory(
            &source.join("manifest.yaml"),
            wake,
            PluginSource::Online,
            None,
        );
    };
    if existing.source != PluginSource::Online {
        return Err(io::Error::other(i18n!(err_plugin_offline_guid)));
    }
    let root = directory()?
        .join(PluginSource::Online.folder())
        .canonicalize()?;
    let target = existing.directory.canonicalize()?;
    if target.parent() != Some(root.as_path())
        || fs::symlink_metadata(&existing.directory)?
            .file_type()
            .is_symlink()
    {
        return Err(io::Error::other(i18n!(err_plugin_update_directory)));
    }
    let backup = root.with_file_name(format!("padnorm-plugin-backup-{}", guid));
    if backup.exists() {
        return Err(io::Error::other(i18n!(err_plugin_backup_exists)));
    }
    let (complete, stopped) = mpsc::channel();
    commands
        .send(crate::devices::Command::StopPlugin {
            directory: existing.directory.clone(),
            complete,
        })
        .map_err(|_| io::Error::other(i18n!(err_device_thread_stopped)))?;
    wake.signal();
    stopped
        .recv()
        .map_err(|_| io::Error::other(i18n!(err_plugin_stop_interrupted)))?
        .map_err(io::Error::other)?;
    if let Err(error) = fs::rename(&target, &backup) {
        super::publish((*current).clone())?;
        wake.signal();
        return Err(error);
    }
    let result = install_directory(
        &source.join("manifest.yaml"),
        wake,
        PluginSource::Online,
        Some(&existing.directory),
    );
    if let Err(error) = result {
        // install_directory 已清理本次失败目录，回滚后才重新唤醒运行时。
        fs::rename(&backup, &target)?;
        super::publish((*current).clone())?;
        wake.signal();
        return Err(error);
    }
    fs::remove_dir_all(backup)
}

fn install_directory(
    manifest_path: &Path,
    wake: &Wake,
    origin: PluginSource,
    replacement: Option<&Path>,
) -> io::Result<()> {
    if manifest_path
        .file_name()
        .is_none_or(|name| name != "manifest.yaml")
    {
        return Err(io::Error::other(i18n!(err_plugin_select_manifest)));
    }
    let source = manifest_path
        .parent()
        .ok_or_else(|| io::Error::other(i18n!(err_plugin_file_directory)))?
        .canonicalize()?;
    let manifest: super::Manifest =
        serde_saphyr::from_str(&fs::read_to_string(manifest_path)?).map_err(io::Error::other)?;
    let mut validation = Registry::default();
    validation.register(manifest.clone())?;
    if !manifest.files.iter().any(|file| file == "main.lua") {
        return Err(io::Error::other(i18n!(err_plugin_missing_main)));
    }
    let current = registry()?;
    if current.entries.iter().any(|entry| {
        entry
            .manifest
            .as_ref()
            .is_some_and(|item| item.guid.eq_ignore_ascii_case(&manifest.guid))
            && replacement != Some(entry.directory.as_path())
    }) {
        return Err(io::Error::other(i18n!(err_plugin_already_installed)));
    }
    let root = directory()?.join(origin.folder());
    fs::create_dir_all(&root)?;
    let root = root.canonicalize()?;
    if root.starts_with(&source) {
        return Err(io::Error::other(i18n!(err_plugin_contains_library)));
    }
    let destination = replacement
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.join(source.file_name().expect("插件目录已规范化")));
    fs::create_dir(&destination)?;
    let result = (|| {
        for file in std::iter::once("manifest.yaml").chain(
            manifest
                .files
                .iter()
                .map(String::as_str)
                .filter(|file| !file.eq_ignore_ascii_case("manifest.yaml")),
        ) {
            let path = source.join(file);
            if !fs::symlink_metadata(&path)?.file_type().is_file() {
                return Err(io::Error::other(i18n!(
                    err_plugin_regular_file,
                    file = file
                )));
            }
            let path = path.canonicalize()?;
            if !path.starts_with(&source) {
                return Err(io::Error::other(i18n!(
                    err_plugin_file_outside,
                    file = file
                )));
            }
            let target = destination.join(file);
            fs::create_dir_all(target.parent().expect("已验证插件相对文件路径"))?;
            fs::copy(path, target)?;
        }
        let mut next = current.reload(&directory()?)?;
        let installed = if let Some(path) = replacement {
            path.to_owned()
        } else {
            directory()?
                .join(origin.folder())
                .join(source.file_name().expect("已验证目录名"))
        };
        if !next
            .entries
            .iter()
            .any(|entry| entry.directory == installed && entry.is_registered())
        {
            return Err(io::Error::other(i18n!(err_plugin_install_registration)));
        }
        next.preferences = current.preferences.clone();
        if replacement.is_none() {
            next.preferences.insert(
                manifest.guid.to_ascii_lowercase(),
                Preference {
                    enabled: false,
                    last_used: 0,
                },
            );
        }
        save(next, wake)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&destination);
    }
    result
}

pub(crate) fn uninstall(
    path: &Path,
    commands: &mpsc::Sender<crate::devices::Command>,
    wake: &Wake,
) -> io::Result<()> {
    let _operation = OPERATIONS.lock().expect("插件管理操作锁异常");
    let current = registry()?;
    let entry = current
        .entries
        .iter()
        .find(|entry| entry.directory == path)
        .ok_or_else(|| io::Error::other(i18n!(err_plugin_not_listed)))?;
    let root = directory()?.join(entry.source.folder()).canonicalize()?;
    let target = path.canonicalize()?;
    if target.parent() != Some(root.as_path())
        || fs::symlink_metadata(path)?.file_type().is_symlink()
    {
        return Err(io::Error::other(i18n!(err_plugin_uninstall_directory)));
    }
    let (sender, result) = mpsc::channel();
    commands
        .send(crate::devices::Command::StopPlugin {
            directory: path.to_owned(),
            complete: sender,
        })
        .map_err(|_| io::Error::other(i18n!(err_device_thread_stopped)))?;
    wake.signal();
    result
        .recv()
        .map_err(|_| io::Error::other(i18n!(err_plugin_stop_interrupted)))?
        .map_err(io::Error::other)?;
    let removal = fs::remove_dir_all(&target);
    // 删除失败也发布现存目录，使被停止的插件恢复到原来的启用状态。
    let next = with_preferences(current.reload(&directory()?)?)?;
    super::publish(next)?;
    wake.signal();
    let settings = crate::settings::Settings::reconcile_theme_at(
        &crate::settings::directory()?.join("settings.yaml"),
    );
    removal.and(settings.map(|_| ()))
}

#[cfg(test)]
mod tests {
    use super::*;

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
            fs::write(
                source.join("settings/options.yaml"),
                "fields: [{id: enabled, name: {fr: Activer}, description: {en: Enable processing., fr: Activer le traitement.}, type: toggle, value: true}]\n",
            )
            .unwrap();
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
                assert!(install(&source.join("manifest.yaml"), &wake).is_err());
                assert!(registry().unwrap().entries().is_empty());
                assert!(!directory().unwrap().join("offline/source").exists());
            }
            fs::write(source.join("manifest.yaml"), declared).unwrap();
            install(&source.join("manifest.yaml"), &wake).unwrap();
            let installed = registry().unwrap();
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
                super::super::DiagnosticLevel::Warning
            );
            assert!(!installed.enabled(GUID));
            let expected = installed.configuration(GUID);
            let mut configuration = expected.clone();
            configuration.fields[0].control =
                padnorm_plugin_api::ConfigControl::Toggle { value: false };
            let installed_directory = &installed.entries()[0].directory;
            save_configuration(installed_directory, &expected, configuration.clone(), &wake)
                .unwrap();
            assert_eq!(registry().unwrap().configuration(GUID), configuration);
            assert_eq!(
                Registry::load(&directory().unwrap())
                    .unwrap()
                    .configuration(GUID),
                configuration
            );
            assert!(
                save_configuration(installed_directory, &expected, expected.clone(), &wake)
                    .is_err()
            );
            let target = installed.button_targets()[0];
            assert!(install(&source.join("manifest.yaml"), &wake).is_err());
            let original = fs::read_to_string(source.join("manifest.yaml")).unwrap();
            fs::write(
                source.join("manifest.yaml"),
                original
                    .replace("id: local", "id: renamed")
                    .replace(GUID, "019B6BAE-8FC4-49C9-AEF2-2E392D022E7E"),
            )
            .unwrap();
            assert!(
                install(&source.join("manifest.yaml"), &wake)
                    .unwrap_err()
                    .to_string()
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
            install(&second_source.join("manifest.yaml"), &wake).unwrap();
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
                        crate::devices::Command::PluginsChanged { complete } => {
                            complete.send(()).unwrap();
                        }
                        crate::devices::Command::StopPlugin {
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
            set_enabled(GUID, true, &commands, &wake).unwrap();
            assert!(registry().unwrap().enabled(GUID));
            let settings_path = crate::settings::directory().unwrap().join("settings.yaml");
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
            let mut selected = crate::settings::Settings::save_preferences_at(
                &settings_path,
                &settings.repositories,
                crate::settings::Language::Fr,
                Some(theme.clone()),
                false,
                &Default::default(),
            )
            .unwrap();
            assert_eq!(selected.theme, Some(theme.clone()));
            assert_eq!(registry().unwrap().themes().count(), 1);
            set_enabled(GUID, false, &commands, &wake).unwrap();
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
                selected.language,
                Some(theme.clone()),
                selected.restore_mapping,
                &Default::default(),
            )
            .unwrap();
            assert_eq!(saved, selected);
            set_enabled(GUID, true, &commands, &wake).unwrap();
            assert_eq!(
                crate::settings::Settings::load_at(&settings_path)
                    .unwrap()
                    .theme,
                None
            );
            selected = crate::settings::Settings::save_preferences_at(
                &settings_path,
                &selected.repositories,
                selected.language,
                Some(theme.clone()),
                selected.restore_mapping,
                &Default::default(),
            )
            .unwrap();
            record_usage(vec![GUID.into()], wake.clone());
            let reloaded =
                with_preferences(Registry::load(&directory().unwrap()).unwrap()).unwrap();
            assert!(reloaded.enabled(GUID));
            assert!(reloaded.last_used(GUID) > 0);
            assert!(!reloaded.enabled(SECOND_GUID));
            assert_eq!(reloaded.last_used(SECOND_GUID), 0);
            assert!(!reloaded.preferences.contains_key("local"));
            assert!(
                install_downloaded(GUID, &source, &commands, &wake)
                    .unwrap_err()
                    .to_string()
                    .contains("本地")
            );
            const ONLINE_GUID: &str = "00000000-0000-4000-8000-000000000002";
            let online_source = root.join("online-source");
            fs::create_dir(&online_source).unwrap();
            let online_manifest =
                format!("{}version: '0.1.0'\n", original.replace(GUID, ONLINE_GUID));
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
            install_downloaded(ONLINE_GUID, &online_source, &commands, &wake).unwrap();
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
            set_enabled(ONLINE_GUID, true, &commands, &wake).unwrap();
            record_usage(vec![ONLINE_GUID.into()], wake.clone());
            // 在线更新失败恢复文件、偏好和快照，不改变本地插件。
            let used = registry().unwrap().last_used(ONLINE_GUID);
            fs::write(
                online_source.join("manifest.yaml"),
                online_manifest.replace("0.1.0", "0.2.0"),
            )
            .unwrap();
            let preferences = preferences_path().unwrap();
            let saved_preferences = preferences.with_extension("saved");
            fs::rename(&preferences, &saved_preferences).unwrap();
            fs::create_dir(&preferences).unwrap();
            assert!(install_downloaded(ONLINE_GUID, &online_source, &commands, &wake).is_err());
            assert_eq!(
                fs::read_to_string(online_directory.join("manifest.yaml")).unwrap(),
                online_manifest
            );
            assert!(registry().unwrap().enabled(ONLINE_GUID));
            fs::remove_dir(&preferences).unwrap();
            fs::rename(saved_preferences, &preferences).unwrap();
            install_downloaded(ONLINE_GUID, &online_source, &commands, &wake).unwrap();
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
            assert!(target.plugin(&updated).is_some());
            assert!(!updated.enabled(SECOND_GUID));
            assert_eq!(
                fs::read_to_string(installed.entries()[0].directory.join("manifest.yaml")).unwrap(),
                original
            );
            uninstall(&online_directory, &commands, &wake).unwrap();
            assert_eq!(
                crate::settings::Settings::load_at(&settings_path).unwrap(),
                selected
            );
            uninstall(&installed.entries()[0].directory, &commands, &wake).unwrap();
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
            uninstall(&second_directory, &commands, &wake).unwrap();
            stopped.join().unwrap();
            assert!(registry().unwrap().entries().is_empty());
            assert!(source.join("main.lua").is_file());
            assert!(target.plugin(&registry().unwrap()).is_none());
            // 重新安装、控制表重排后，保留在草稿中的引用仍指向原 GUID 和控件 ID。
            install(&source.join("manifest.yaml"), &wake).unwrap();
            assert_eq!(target, registry().unwrap().button_targets()[0]);
            assert!(!registry().unwrap().enabled(GUID));
            fs::write(
                source.join("manifest.yaml"),
                "id: broken\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 损坏插件}\nbuttons: [{id: a, name: {en: A}}, {id: a, name: {en: B}}]\n",
            )
            .unwrap();
            assert!(install(&source.join("manifest.yaml"), &wake).is_err());
            assert_eq!(registry().unwrap().entries().len(), 1);
            return;
        }
        // 独立进程拥有独立 EXE 同级目录，不触碰真实插件库和全局 OnceLock。
        use std::os::windows::process::CommandExt;
        let root = std::env::temp_dir().join(format!("padnorm-management-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let executable = root.join("probe.exe");
        fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
        let status = std::process::Command::new(&executable)
            .args([
                "--exact",
                "plugins::manager::tests::local_install_preferences_refresh_and_uninstall",
                "--nocapture",
            ])
            .env("PADNORM_TEST_MANAGEMENT_CHILD", "1")
            .creation_flags(0x08000000)
            .status()
            .unwrap();
        let result = fs::remove_dir_all(&root);
        assert!(status.success());
        result.unwrap();
    }
}
