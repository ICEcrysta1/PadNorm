//! 本地插件的全局偏好、安装与卸载；文件操作在界面后台任务中执行。

use super::{PluginSource, Registry, directory, registry, runtime::Wake};
use padnorm_plugin_api::{ConfigScope, ConfigValue, Configuration};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    time::{SystemTime, UNIX_EPOCH},
};

static OPERATIONS: Mutex<()> = Mutex::new(());

type Preferences = BTreeMap<String, Preference>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Preference {
    pub enabled: bool,
    pub last_used: u64,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) config: BTreeMap<String, ConfigValue>,
}

impl Default for Preference {
    fn default() -> Self {
        Self {
            enabled: true,
            last_used: 0,
            config: BTreeMap::new(),
        }
    }
}

fn preferences_path() -> io::Result<PathBuf> {
    Ok(crate::settings::directory()?.join("plugins.yaml"))
}

fn read_preferences(path: &Path) -> io::Result<(Option<String>, Preferences)> {
    match fs::read_to_string(path) {
        Ok(text) => match serde_saphyr::from_str::<Preferences>(&text) {
            Ok(preferences) => Ok((Some(text), preferences)),
            // 与 settings/profile 一视同仁：抢救可识别条目并修复落盘，而非直接报错。
            Err(_) => {
                let salvaged = repair_preferences(&text);
                let yaml = serde_saphyr::to_string(&salvaged).map_err(io::Error::other)?;
                if let Err(error) = crate::settings::file::save_file(
                    path,
                    &yaml,
                    crate::settings::file::WriteMode::IfUnchanged(&text),
                ) {
                    // 与 restore_profile 一致：重读区分并发修改与真 I/O 故障，
                    // 并以磁盘真实内容为后续 IfUnchanged 基线，避免永久“外部修改”冲突。
                    match fs::read_to_string(path) {
                        Ok(current) if current != text => {
                            let preferences = serde_saphyr::from_str::<Preferences>(&current)
                                .unwrap_or_else(|_| repair_preferences(&current));
                            return Ok((Some(current), preferences));
                        }
                        // 内容未变却写失败或重读失败：真 I/O 故障，磁盘仍是损坏原文。
                        _ => return Err(error),
                    }
                }
                Ok((Some(yaml), salvaged))
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok((None, Preferences::new())),
        Err(error) => Err(error),
    }
}

/// 松散解析损坏的 plugins.yaml，捡回能识别的偏好条目，认不出的丢弃（整体乱码则空默认）。
fn repair_preferences(content: &str) -> Preferences {
    use serde_json::Value;
    let Ok(root) = serde_saphyr::from_str::<BTreeMap<String, Value>>(content) else {
        return Preferences::new();
    };
    root.into_iter()
        .filter_map(|(guid, value)| {
            serde_json::from_value::<Preference>(value)
                .ok()
                .map(|preference| (guid, preference))
        })
        .collect()
}

pub(super) fn with_preferences(mut registry: Registry) -> io::Result<Registry> {
    (_, registry.preferences) = read_preferences(&preferences_path()?)?;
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

fn save(
    mut registry: Registry,
    wake: &Wake,
    edit: impl FnOnce(&mut Registry) -> io::Result<()>,
) -> io::Result<()> {
    use crate::settings::file::{WriteMode, save_file};

    let path = preferences_path()?;
    let (original, preferences) = read_preferences(&path)?;
    registry.preferences = preferences;
    edit(&mut registry)?;
    let text = serde_saphyr::to_string(&registry.preferences).map_err(io::Error::other)?;
    save_file(
        &path,
        &text,
        original
            .as_deref()
            .map_or(WriteMode::CreateNew, WriteMode::IfUnchanged),
    )?;
    super::publish(registry)?;
    wake.signal();
    Ok(())
}

pub(crate) fn set_enabled(
    guid: &str,
    enabled: bool,
    commands: &mpsc::Sender<crate::mapping::gamepad::Command>,
    wake: &Wake,
) -> io::Result<()> {
    let _operation = OPERATIONS.lock().expect("插件管理操作锁异常");
    let registry = (*registry()?).clone();
    if !registry.manifests.iter().any(|item| item.guid == guid) {
        return Err(io::Error::other(i18n!(err_plugin_invalid_manifest)));
    }
    save(registry, wake, |registry| {
        registry.preferences.entry(guid.into()).or_default().enabled = enabled;
        Ok(())
    })?;
    let (complete, applied) = mpsc::channel();
    let notification = commands
        .send(crate::mapping::gamepad::Command::PluginsChanged { complete })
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

/// 仅保存全局用户覆盖值，发布新快照以重建对应会话。
pub(crate) fn save_configuration(
    directory: &Path,
    expected: &Configuration,
    configuration: Configuration,
    wake: &Wake,
) -> io::Result<()> {
    let _operation = OPERATIONS.lock().expect("插件管理操作锁异常");
    let registry = (*registry()?).clone();
    let entry = registry
        .entries
        .iter()
        .find(|entry| entry.directory == directory && entry.is_registered())
        .ok_or_else(|| io::Error::other(i18n!(err_plugin_missing_manifest)))?;
    let manifest = entry.manifest.as_ref().expect("有效插件声明");
    if manifest.config.is_none() {
        return Err(io::Error::other(i18n!(err_plugin_no_config)));
    }
    let guid = manifest.guid.clone();
    let defaults = super::read_configuration(directory, manifest)?;
    let conflict = || io::Error::other(i18n!(err_plugin_config_changed));
    if registry.configurations.get(&guid) != Some(&defaults) {
        return Err(conflict());
    }
    save(registry, wake, |registry| {
        let current = registry.configuration(&guid);
        if &current != expected || current.fields.len() != configuration.fields.len() {
            return Err(conflict());
        }
        let overrides = &mut registry.preferences.entry(guid).or_default().config;
        for ((default, current), edited) in defaults
            .fields
            .into_iter()
            .filter(|field| field.scope == ConfigScope::Global)
            .zip(current.fields)
            .zip(configuration.fields)
        {
            if current == edited {
                continue;
            }
            let value = ConfigValue::from(&edited.control);
            let mut verified = current;
            if !super::apply_config_value(&mut verified.control, &value) || verified != edited {
                return Err(conflict());
            }
            if value == ConfigValue::from(&default.control) {
                overrides.remove(&default.id);
            } else {
                overrides.insert(default.id, value);
            }
        }
        Ok(())
    })
}

/// 首次成功进入运行状态才记录使用时间，不将打开详情算作使用。
pub(crate) fn record_usage(guids: Vec<String>, wake: Wake) {
    let result = (|| {
        let _operation = OPERATIONS.lock().expect("插件管理操作锁异常");
        let registry = (*registry()?).clone();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs();
        save(registry, &wake, |registry| {
            for guid in guids {
                if registry.manifests.iter().any(|item| item.guid == guid) {
                    registry.preferences.entry(guid).or_default().last_used = now;
                }
            }
            Ok(())
        })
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
    commands: &mpsc::Sender<crate::mapping::gamepad::Command>,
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
    commands: &mpsc::Sender<crate::mapping::gamepad::Command>,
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
        .send(crate::mapping::gamepad::Command::StopPlugin {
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
        let next = current.reload(&directory()?)?;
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
        save(next, wake, |registry| {
            if replacement.is_none() {
                let preference = registry
                    .preferences
                    .entry(manifest.guid.to_ascii_lowercase())
                    .or_default();
                preference.enabled = false;
                preference.last_used = 0;
            }
            Ok(())
        })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&destination);
    }
    result
}

pub(crate) fn uninstall(
    path: &Path,
    commands: &mpsc::Sender<crate::mapping::gamepad::Command>,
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
        .send(crate::mapping::gamepad::Command::StopPlugin {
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
#[path = "../../tests/src/plugins/manager_test.rs"]
mod tests;
