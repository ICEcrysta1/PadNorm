//! 本地插件的偏好修改、安装与卸载；文件操作在界面后台任务中执行。

use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::mpsc;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use fs_kit::checked_target;
use fs_kit::read_text;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_platform::wait::Wake;
use padnorm_plugin_api::ConfigForm;
use padnorm_plugin_api::ConfigScope;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::Manifest;

use super::PluginEntry;
use super::PluginSource;
use super::Registry;
use super::directory;
use super::manifest::read_configuration;
use super::manifest::validate_guid;
use super::manifest::validate_manifest;
use super::preferences::Preferences;
use super::preferences::parse_preferences;
use super::preferences::preferences_path;
use super::preferences::with_preferences;
use super::registry;
use crate::integrations::errors::to_text;
use crate::integrations::output::Category;
use crate::integrations::output::Output;
use crate::mapping::gamepad::Command;

static OPERATIONS: Mutex<()> = Mutex::new(());

pub(super) fn begin_operation() -> io::Result<MutexGuard<'static, ()>> {
    OPERATIONS
        .lock()
        .map_err(|error| io::Error::other(message::err_plugin_operation_lock(&Text::raw(error))))
}

fn save(
    mut registry: Registry,
    wake: &Wake,
    output: &Output,
    edit: impl FnOnce(&mut Registry) -> io::Result<()>,
) -> io::Result<()> {
    use fs_kit::save_config;

    let path = preferences_path()?;
    // 唯一保存流程 save_config：读盘→解析/抢救→edit→IfUnchanged 原子写（缺失 CreateNew）。
    save_config(
        &path,
        |text| text.map_or_else(|| Ok(Preferences::new()), parse_preferences),
        |preferences| {
            registry.preferences = std::mem::take(preferences);
            edit(&mut registry)?;
            *preferences = registry.preferences.clone();
            Ok(())
        },
        |_| Ok(()),
        |preferences| serde_saphyr::to_string(preferences).map_err(io::Error::other),
    )?;
    super::publish(registry, output)?;
    wake.signal();
    Ok(())
}

pub fn set_enabled(
    guid: &str,
    enabled: bool,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let _operation = begin_operation()?;
    let registry = (*registry()?).clone();
    if !registry.manifests.iter().any(|item| item.guid == guid) {
        return Err(io::Error::other(message::err_plugin_invalid_manifest()));
    }
    save(registry, wake, output, |registry| {
        registry.preferences.entry(guid.into()).or_default().enabled = enabled;
        Ok(())
    })?;
    let (complete, applied) = mpsc::channel();
    commands
        .send(Command::PluginsChanged { complete })
        .map_err(|_| io::Error::other(message::err_device_thread_stopped()))
        .and_then(|_| {
            wake.signal();
            // 确认设备线程观察到本次开关，快速停用再启用也不会被快照合并掉。
            applied
                .recv()
                .map_err(|_| io::Error::other(message::err_plugin_toggle_interrupted()))
        })
}

/// 仅保存全局用户覆盖值，发布新快照以重建对应会话。
pub fn save_configuration(
    directory: &Path,
    expected: &ConfigForm,
    configuration: ConfigForm,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let _operation = begin_operation()?;
    let registry = (*registry()?).clone();
    let manifest = registry
        .entries()
        .iter()
        .find(|entry| entry.directory == directory && entry.is_registered())
        .and_then(|entry| entry.manifest.as_ref())
        .ok_or_else(|| io::Error::other(message::err_plugin_missing_manifest()))?;
    if manifest.config_file.is_none() {
        return Err(io::Error::other(message::err_plugin_no_config()));
    }
    let guid = manifest.guid.clone();
    let defaults = read_configuration(directory, manifest)?;
    let conflict = || io::Error::other(message::err_plugin_config_changed());
    if registry.configurations.get(&guid) != Some(&defaults) {
        return Err(conflict());
    }
    save(registry, wake, output, |registry| {
        let current = registry.global_config(&guid);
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
            if !verified.control.apply_value(&value) || verified != edited {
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
pub(crate) fn record_usage(guids: Vec<String>, wake: Wake, output: &Output) {
    let result = (|| {
        let _operation = begin_operation()?;
        let registry = (*registry()?).clone();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs();
        save(registry, &wake, output, |registry| {
            for guid in guids {
                if registry.manifests.iter().any(|item| item.guid == guid) {
                    registry.preferences.entry(guid).or_default().last_used = now;
                }
            }
            Ok(())
        })
    })();
    if let Err(error) = result {
        output.error(
            Category::Plugin,
            message::err_plugin_save_usage(&to_text(&error)),
        );
    }
}

/// 从文件安装，同一插件允许覆盖任意版本。
pub fn install(
    manifest_path: &Path,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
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
    install_directory(source, PluginSource::Offline, commands, wake, output)
}

/// 下载完成后才进入安装锁。
pub fn install_online(
    plugin: &super::repository::Plugin,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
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
        install_directory(&source, PluginSource::Online, commands, wake, output)
    })();
    let cleanup = checked_target(Some(&temporary), relative).and_then(|directory| {
        if directory.try_exists()? {
            fs::remove_dir_all(directory)?;
        }
        Ok(())
    });
    crate::with_cleanup(result, cleanup, crate::Cleanup::PluginDirectory)
}

/// 更新和卸载只操作来源目录下的直属插件，等待进程停止后还需重新检查路径。
fn installed_directory<'a>(
    entry: &'a PluginEntry,
    library: &Path,
    invalid: fn() -> Text,
) -> io::Result<(PathBuf, &'a Path)> {
    let root = checked_target(Some(library), Path::new(entry.source.folder()))?;
    let relative = entry
        .directory
        .file_name()
        .filter(|_| entry.directory.parent() == Some(root.as_path()))
        .map(Path::new)
        .ok_or_else(|| io::Error::other(invalid()))?;
    if !fs::metadata(checked_target(Some(&root), relative)?)?.is_dir() {
        return Err(io::Error::other(invalid()));
    }
    Ok((root, relative))
}

fn stop_plugin(path: &Path, commands: &mpsc::Sender<Command>, wake: &Wake) -> io::Result<()> {
    super::runtime::stop_themes(path)?;
    let (complete, stopped) = mpsc::channel();
    commands
        .send(Command::StopPlugin {
            directory: path.to_owned(),
            complete,
        })
        .map_err(|_| io::Error::other(message::err_device_thread_stopped()))?;
    wake.signal();
    stopped
        .recv()
        .map_err(|_| io::Error::other(message::err_plugin_stop_interrupted()))?
        .map_err(io::Error::other)
}

fn read_manifest(directory: &Path) -> io::Result<Manifest> {
    let path = checked_target(Some(directory), Path::new("manifest.yaml"))?;
    let mut manifest: Manifest =
        serde_saphyr::from_str(&read_text(&path)?).map_err(io::Error::other)?;
    manifest.guid.make_ascii_lowercase();
    Ok(manifest)
}

/// 同来源、同 GUID 且声明 ID 一致才可替换，失败时恢复旧目录和快照。
fn install_directory(
    source: &Path,
    origin: PluginSource,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let _operation = begin_operation()?;
    let manifest = read_manifest(source)?;
    validate_manifest(&manifest)?;
    if !manifest.files.iter().any(|file| file == "main.lua") {
        return Err(io::Error::other(message::err_plugin_missing_main()));
    }
    let current = registry()?;
    let guid = &manifest.guid;
    if PluginSource::ALL
        .into_iter()
        .any(|other| other != origin && current.installed(other, guid).is_some())
    {
        return Err(io::Error::other(message::err_plugin_source_conflict()));
    }
    let install = |replacement| {
        copy_and_register(
            source,
            &manifest,
            origin,
            replacement,
            &current,
            wake,
            output,
        )
    };
    let Some(existing) = current.installed(origin, guid) else {
        return install(None);
    };
    if existing
        .manifest
        .as_ref()
        .is_none_or(|old| old.id != manifest.id)
    {
        return Err(io::Error::other(message::err_plugin_id_conflict()));
    }
    let library = directory()?;
    let (root, relative) =
        installed_directory(existing, &library, message::err_plugin_update_directory)?;
    // 扫描后目录可能被手动替换，先核对磁盘上的身份再停止原会话。
    let installed = read_manifest(&existing.directory)?;
    if installed.guid != manifest.guid || installed.id != manifest.id {
        return Err(io::Error::other(message::err_plugin_config_changed()));
    }
    let backup_name = format!("padnorm-plugin-backup-{guid}");
    let backup = Path::new(&backup_name);
    let backup_path = checked_target(Some(&library), backup)?;
    if backup_path.exists() {
        return Err(io::Error::other(message::err_plugin_backup_exists()));
    }
    stop_plugin(&existing.directory, commands, wake)?;
    let target = checked_target(Some(&root), relative);
    if let Err(error) = target.and_then(|target| fs::rename(target, &backup_path)) {
        let restore = super::publish((*current).clone(), output).map(|_| wake.signal());
        return crate::with_cleanup(Err(error), restore, crate::Cleanup::PluginRestore);
    }
    if let Err(error) = install(Some(&existing.directory)) {
        // 失败目录已清理，回滚后才重新唤醒运行时。
        let restore = (|| {
            fs::rename(
                checked_target(Some(&library), backup)?,
                checked_target(Some(&root), relative)?,
            )?;
            super::publish((*current).clone(), output)?;
            wake.signal();
            Ok(())
        })();
        return crate::with_cleanup(Err(error), restore, crate::Cleanup::PluginRestore);
    }
    fs::remove_dir_all(checked_target(Some(&library), backup)?)
}

fn copy_and_register(
    source: &Path,
    manifest: &Manifest,
    origin: PluginSource,
    replacement: Option<&Path>,
    current: &Registry,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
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
        .ok_or_else(|| io::Error::other(message::err_plugin_file_directory()))?;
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
                return Err(io::Error::other(message::err_plugin_regular_file(file)));
            }
            let target = checked_target(Some(&destination), relative)?;
            let parent = target
                .parent()
                .ok_or_else(|| io::Error::other(message::err_plugin_file_directory()))?;
            fs::create_dir_all(parent)?;
            fs::copy(path, target)?;
        }
        let next = current.reload(&library, replacement)?;
        let installed = next
            .installed(origin, &manifest.guid)
            .filter(|entry| entry.is_registered())
            .ok_or_else(|| io::Error::other(message::err_plugin_install_registration()))?;
        if installed.directory != destination {
            return Err(io::Error::other(message::err_plugin_duplicate_guid(
                &manifest.guid,
            )));
        }
        if installed.manifest.as_deref() != Some(manifest) {
            return Err(io::Error::other(message::err_plugin_config_changed()));
        }
        save(next, wake, output, |registry| {
            if replacement.is_none() {
                let preference = registry
                    .preferences
                    .entry(manifest.guid.clone())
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

pub fn uninstall(
    path: &Path,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let _operation = begin_operation()?;
    let current = registry()?;
    let entry = current
        .entries()
        .iter()
        .find(|entry| entry.directory == path)
        .ok_or_else(|| io::Error::other(message::err_plugin_not_listed()))?;
    let library = directory()?;
    let (root, relative) =
        installed_directory(entry, &library, message::err_plugin_uninstall_directory)?;
    stop_plugin(path, commands, wake)?;
    let removal = checked_target(Some(&root), relative).and_then(fs::remove_dir_all);
    // 删除失败也发布现存目录，使被停止的插件恢复到原来的启用状态。
    let refresh = (|| {
        let next = with_preferences(current.reload(&library, None)?)?;
        super::publish(next, output)?;
        wake.signal();
        Ok(())
    })();
    crate::with_cleanup(removal, refresh, crate::Cleanup::PluginRestore)
}

#[cfg(test)]
#[path = "../../tests/src/plugins/manager_test.rs"]
mod tests;
