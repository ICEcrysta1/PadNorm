//! 本地插件的全局偏好、安装与卸载；文件操作在界面后台任务中执行。

use super::PluginSource;
use super::Registry;
use super::directory;
use super::manifest::read_configuration;
use super::manifest::validate_guid;
use super::registry;
use super::runtime::Wake;
use crate::i18n::message;
use crate::paths::checked_target;
use crate::settings::file::read_text;
use padnorm_plugin_api::ConfigScope;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::Configuration;
use padnorm_plugin_api::Manifest;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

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
    use crate::settings::file::read_if_present;
    use crate::settings::file::repair_file;

    let Some(text) = read_if_present(path)? else {
        return Ok((None, Preferences::new()));
    };
    if let Ok(preferences) = serde_saphyr::from_str::<Preferences>(&text) {
        return Ok((Some(text), preferences));
    }
    let salvaged = repair_preferences(&text);
    let yaml = serde_saphyr::to_string(&salvaged).map_err(io::Error::other)?;
    let current = repair_file(path, Some(&text), &yaml)?;
    let preferences = parse_preferences(&current);
    Ok((Some(current), preferences))
}

/// 严格解析偏好，损坏则抢救可识别条目（read_preferences 与 save 共用）。
fn parse_preferences(text: &str) -> Preferences {
    serde_saphyr::from_str(text).unwrap_or_else(|_| repair_preferences(text))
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
    use crate::settings::file::save_config;

    let path = preferences_path()?;
    // 唯一保存流程 save_config：读盘→解析/抢救→edit→IfUnchanged 原子写（缺失 CreateNew）。
    save_config(
        &path,
        |text| Ok(text.map_or_else(Preferences::new, parse_preferences)),
        |preferences| {
            registry.preferences = std::mem::take(preferences);
            edit(&mut registry)?;
            *preferences = registry.preferences.clone();
            Ok(())
        },
        |_| Ok(()),
        |preferences| serde_saphyr::to_string(preferences).map_err(io::Error::other),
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
        return Err(io::Error::other(message::err_plugin_invalid_manifest()));
    }
    save(registry, wake, |registry| {
        registry.preferences.entry(guid.into()).or_default().enabled = enabled;
        Ok(())
    })?;
    let (complete, applied) = mpsc::channel();
    let notification = commands
        .send(crate::mapping::gamepad::Command::PluginsChanged { complete })
        .map_err(|_| io::Error::other(message::err_device_thread_stopped()))
        .and_then(|_| {
            wake.signal();
            // 确认设备线程观察到本次开关，快速停用再启用也不会被快照合并掉。
            applied
                .recv()
                .map_err(|_| io::Error::other(message::err_plugin_toggle_interrupted()))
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
        .ok_or_else(|| io::Error::other(message::err_plugin_missing_manifest()))?;
    let manifest = entry.manifest.as_ref().expect("有效插件声明");
    if manifest.config.is_none() {
        return Err(io::Error::other(message::err_plugin_no_config()));
    }
    let guid = manifest.guid.clone();
    let defaults = read_configuration(directory, manifest)?;
    let conflict = || io::Error::other(message::err_plugin_config_changed());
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
        crate::messages::error(
            crate::messages::Category::Plugin,
            message::err_plugin_save_usage(&error),
        );
    }
}

// 选择能力声明文件，仅安装 files 清单中的 Lua、模块及图片。
pub(crate) fn choose_manifest() -> io::Result<Option<PathBuf>> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut file = vec![0u16; 32768];
    let filter: Vec<u16> = message::err_plugin_manifest_filter()
        .encode_utf16()
        .collect();
    let title: Vec<u16> = message::err_plugin_manifest_title()
        .encode_utf16()
        .collect();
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
            Err(io::Error::other(message::err_plugin_open_file(&error)))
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
    validate_guid(&plugin.release().guid)?;
    let temporary = std::env::temp_dir();
    let name = format!(
        "padnorm-download-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos()
    );
    let relative = Path::new(&name);
    let scratch = checked_target(Some(&temporary), relative)?;
    let source = scratch.join(&plugin.release().guid);
    let result = (|| {
        super::repository::download(plugin, &source)?;
        install_downloaded(&plugin.release().guid, &source, commands, wake)
    })();
    let cleanup = checked_target(Some(&temporary), relative).and_then(|directory| {
        if directory.try_exists()? {
            fs::remove_dir_all(directory)?;
        }
        Ok(())
    });
    crate::with_cleanup(result, cleanup, crate::Cleanup::PluginDirectory)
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
        return Err(io::Error::other(message::err_plugin_offline_guid()));
    }
    let library = directory()?;
    let root = checked_target(Some(&library), Path::new(PluginSource::Online.folder()))?;
    if existing.directory.parent() != Some(root.as_path()) {
        return Err(io::Error::other(message::err_plugin_update_directory()));
    }
    let relative = Path::new(existing.directory.file_name().expect("直属插件目录"));
    if !fs::metadata(checked_target(Some(&root), relative)?)?.is_dir() {
        return Err(io::Error::other(message::err_plugin_update_directory()));
    }
    let backup_name = format!("padnorm-plugin-backup-{guid}");
    let backup = Path::new(&backup_name);
    let backup_path = checked_target(Some(&library), backup)?;
    if backup_path.exists() {
        return Err(io::Error::other(message::err_plugin_backup_exists()));
    }
    let (complete, stopped) = mpsc::channel();
    commands
        .send(crate::mapping::gamepad::Command::StopPlugin {
            directory: existing.directory.clone(),
            complete,
        })
        .map_err(|_| io::Error::other(message::err_device_thread_stopped()))?;
    wake.signal();
    stopped
        .recv()
        .map_err(|_| io::Error::other(message::err_plugin_stop_interrupted()))?
        .map_err(io::Error::other)?;
    let target = checked_target(Some(&root), relative);
    if let Err(error) = target.and_then(|target| fs::rename(target, &backup_path)) {
        let restore = super::publish((*current).clone()).map(|_| wake.signal());
        return crate::with_cleanup(Err(error), restore, crate::Cleanup::PluginRestore);
    }
    let result = install_directory(
        &source.join("manifest.yaml"),
        wake,
        PluginSource::Online,
        Some(&existing.directory),
    );
    if let Err(error) = result {
        // install_directory 已清理本次失败目录，回滚后才重新唤醒运行时。
        let restore = (|| {
            fs::rename(
                checked_target(Some(&library), backup)?,
                checked_target(Some(&root), relative)?,
            )?;
            super::publish((*current).clone())?;
            wake.signal();
            Ok(())
        })();
        return crate::with_cleanup(Err(error), restore, crate::Cleanup::PluginRestore);
    }
    fs::remove_dir_all(checked_target(Some(&library), backup)?)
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
        return Err(io::Error::other(message::err_plugin_select_manifest()));
    }
    let source = manifest_path
        .parent()
        .ok_or_else(|| io::Error::other(message::err_plugin_file_directory()))?;
    let manifest_path = checked_target(Some(source), Path::new("manifest.yaml"))?;
    let manifest: Manifest =
        serde_saphyr::from_str(&read_text(&manifest_path)?).map_err(io::Error::other)?;
    let mut validation = Registry::default();
    validation.register(manifest.clone())?;
    if !manifest.files.iter().any(|file| file == "main.lua") {
        return Err(io::Error::other(message::err_plugin_missing_main()));
    }
    let current = registry()?;
    if current.entries.iter().any(|entry| {
        entry
            .manifest
            .as_ref()
            .is_some_and(|item| item.guid.eq_ignore_ascii_case(&manifest.guid))
            && replacement != Some(entry.directory.as_path())
    }) {
        return Err(io::Error::other(message::err_plugin_already_installed()));
    }
    let library = directory()?;
    let root = checked_target(Some(&library), Path::new(origin.folder()))?;
    fs::create_dir_all(&root)?;
    let canonical_source = source.canonicalize()?;
    if root.canonicalize()?.starts_with(&canonical_source) {
        return Err(io::Error::other(message::err_plugin_contains_library()));
    }
    let installed_name = replacement
        .unwrap_or(&canonical_source)
        .file_name()
        .expect("插件目录有名称");
    let destination = checked_target(Some(&root), Path::new(installed_name))?;
    fs::create_dir(&destination)?;
    let result = (|| {
        for file in std::iter::once("manifest.yaml").chain(
            manifest
                .files
                .iter()
                .map(String::as_str)
                .filter(|file| !file.eq_ignore_ascii_case("manifest.yaml")),
        ) {
            let relative = Path::new(file);
            let path = checked_target(Some(source), relative)?;
            if !fs::metadata(&path)?.is_file() {
                return Err(io::Error::other(message::err_plugin_regular_file(&file)));
            }
            let target = checked_target(Some(&destination), relative)?;
            fs::create_dir_all(target.parent().expect("已验证插件相对文件路径"))?;
            fs::copy(path, target)?;
        }
        let next = current.reload(&directory()?)?;
        if !next
            .entries
            .iter()
            .any(|entry| entry.directory == destination && entry.is_registered())
        {
            return Err(io::Error::other(message::err_plugin_install_registration()));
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
    if let Err(error) = result {
        let cleanup =
            checked_target(Some(&root), Path::new(installed_name)).and_then(fs::remove_dir_all);
        return crate::with_cleanup(Err(error), cleanup, crate::Cleanup::PluginDirectory);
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
        .ok_or_else(|| io::Error::other(message::err_plugin_not_listed()))?;
    let library = directory()?;
    let root = checked_target(Some(&library), Path::new(entry.source.folder()))?;
    if path.parent() != Some(root.as_path()) {
        return Err(io::Error::other(message::err_plugin_uninstall_directory()));
    }
    let relative = Path::new(path.file_name().expect("直属插件目录"));
    if !fs::metadata(checked_target(Some(&root), relative)?)?.is_dir() {
        return Err(io::Error::other(message::err_plugin_uninstall_directory()));
    }
    let (sender, result) = mpsc::channel();
    commands
        .send(crate::mapping::gamepad::Command::StopPlugin {
            directory: path.to_owned(),
            complete: sender,
        })
        .map_err(|_| io::Error::other(message::err_device_thread_stopped()))?;
    wake.signal();
    result
        .recv()
        .map_err(|_| io::Error::other(message::err_plugin_stop_interrupted()))?
        .map_err(io::Error::other)?;
    let removal = checked_target(Some(&root), relative).and_then(fs::remove_dir_all);
    // 删除失败也发布现存目录，使被停止的插件恢复到原来的启用状态。
    let refresh = (|| {
        let next = with_preferences(current.reload(&directory()?)?)?;
        super::publish(next)?;
        wake.signal();
        crate::settings::Settings::reconcile_theme_at(
            &crate::settings::directory()?.join("settings.yaml"),
        )
        .map(|_| ())
    })();
    crate::with_cleanup(removal, refresh, crate::Cleanup::PluginRestore)
}

#[cfg(test)]
#[path = "../../tests/src/plugins/manager_test.rs"]
mod tests;
