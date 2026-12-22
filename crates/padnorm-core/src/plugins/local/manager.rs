//! 本地插件的偏好修改、安装与卸载；文件操作在界面后台任务中执行。

use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::mpsc;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use fs_kit::FileError;
use fs_kit::checked_target;
use fs_kit::read_text;
use fs_kit::replace_directory;
use fs_kit::watch::Refresh;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_platform::directory_watch::ChangeWatch;
use padnorm_platform::wait::Wake;
use padnorm_plugin_api::ConfigForm;
use padnorm_plugin_api::ConfigScope;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::Manifest;

use super::preferences::Preferences;
use super::preferences::parse_preferences;
use super::preferences::preferences_path;
use super::preferences::with_preferences;
use super::registry;
use super::registry::PluginEntry;
use super::registry::PluginSource;
use super::registry::Registry;
use super::registry::directory;
use super::registry::registry;
use crate::integrations::errors::to_text;
use crate::integrations::output::Category;
use crate::integrations::output::Output;
use crate::mapping::gamepad::Command;
use crate::plugins::package::manifest::parse_manifest;
use crate::plugins::package::manifest::read_configuration;
use crate::plugins::package::manifest::validate_guid;
use crate::plugins::package::manifest::validate_manifest;
use crate::plugins::package::manifest::validate_package;
use crate::plugins::repository;
use crate::plugins::runtime;

static OPERATIONS: Mutex<()> = Mutex::new(());

pub(in crate::plugins) fn begin_operation() -> io::Result<MutexGuard<'static, ()>> {
    OPERATIONS
        .lock()
        .map_err(|error| io::Error::other(message::err_plugin_operation_lock(&Text::raw(error))))
}

fn save(
    registry: Registry,
    wake: &Wake,
    output: &Output,
    edit: impl FnOnce(&mut Registry) -> io::Result<()>,
) -> io::Result<()> {
    registry::publish(save_preferences(registry, edit)?, output)?;
    wake.signal();
    Ok(())
}

fn save_preferences(
    mut registry: Registry,
    edit: impl FnOnce(&mut Registry) -> io::Result<()>,
) -> io::Result<Registry> {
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
    Ok(registry)
}

pub fn set_enabled(
    guid: &str,
    enabled: bool,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let _operation = begin_operation()?;
    let mut registry = (*registry()?).clone();
    if enabled && registry.suspended.as_deref() == Some(guid) {
        registry = registry.recover(&directory()?)?;
    }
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

/// 本地插件直接放在 offline 的子目录。只发布有效变化，避免日志写入反复重建设备会话。
pub(crate) fn watch_offline(
    library: &Path,
    wake: &Wake,
    output: &Output,
    should_stop: impl Fn() -> bool,
) {
    let offline = library.join(PluginSource::Offline.folder());
    let mut failure = None;
    fs_kit::watch::directory::<ChangeWatch>(&offline, should_stop, || {
        let refresh = || -> io::Result<()> {
            // 与启停、保存和卸载串行，在锁内取得最新快照，保留既有 GUID 归属。
            let _operation = begin_operation()?;
            let current = registry_for_directory_change(library, wake, output)?;
            if !offline.try_exists()?
                && current
                    .entries()
                    .iter()
                    .all(|entry| entry.source != PluginSource::Offline)
            {
                return Ok(());
            }
            let mut next = current.reload(library, None)?;
            if current.entries() != next.entries() {
                next.preferences.clone_from(&current.preferences);
                registry::publish(next, output)?;
                wake.signal();
            }
            Ok(())
        };
        match refresh() {
            Ok(()) => {
                failure = None;
                Refresh::Ready
            }
            Err(error) => {
                let error = to_text(&error);
                if failure.as_ref() != Some(&error) {
                    output.error(Category::Plugin, error.clone());
                    failure = Some(error);
                }
                Refresh::Retry
            }
        }
    });
}

/// 从用户选中的插件清单安装本地插件。
pub fn install(
    manifest_path: &Path,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let source = manifest_path
        .parent()
        .filter(|_| manifest_path.ends_with(Manifest::FILE_NAME))
        .ok_or_else(|| io::Error::other(message::err_plugin_select_manifest()))?;
    let manifest = read_manifest(source)?;
    validate_manifest(&manifest)?;
    validate_package(&manifest)?;
    install_directory(
        source,
        &manifest,
        PluginSource::Offline,
        commands,
        wake,
        output,
    )
}

/// 下载完成后才进入安装锁。
pub fn install_online(
    plugin: &repository::Plugin,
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
        let package = repository::download(plugin, &source)?;
        install_directory(
            &source,
            &package.manifest,
            PluginSource::Online,
            commands,
            wake,
            output,
        )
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
    runtime::stop_themes(path)?;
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
    let path = checked_target(Some(directory), Path::new(Manifest::FILE_NAME))?;
    parse_manifest(&read_text(&path)?)
}

// 安装和卸载都会重新扫描两个来源，不能把尚未回滚的目录当作有效插件。
fn registry_for_directory_change(
    library: &Path,
    wake: &Wake,
    output: &Output,
) -> io::Result<Arc<Registry>> {
    let current = registry()?;
    if current.suspended.is_none() {
        return Ok(current);
    }
    let restored = with_preferences(current.recover(library)?)?;
    registry::publish(restored, output)?;
    wake.signal();
    registry()
}

/// 同来源、同 GUID 且声明 ID 一致才可替换，回滚成功后才能恢复旧会话。
fn install_directory(
    source: &Path,
    manifest: &Manifest,
    origin: PluginSource,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let _operation = begin_operation()?;
    let library = directory()?;
    let current = registry_for_directory_change(&library, wake, output)?;
    let guid = &manifest.guid;
    if PluginSource::ALL
        .into_iter()
        .any(|other| other != origin && current.installed(other, guid).is_some())
    {
        return Err(io::Error::other(message::err_plugin_source_conflict()));
    }
    let root = checked_target(Some(&library), Path::new(origin.folder()))?;
    fs::create_dir_all(&root)?;
    let canonical_source = source.canonicalize()?;
    if root.canonicalize()?.starts_with(&canonical_source) {
        return Err(io::Error::other(message::err_plugin_directory_overlap()));
    }
    let existing = current.installed(origin, guid);
    let destination = if let Some(entry) = existing {
        if entry
            .manifest
            .as_ref()
            .is_none_or(|old| old.id != manifest.id)
        {
            return Err(io::Error::other(message::err_plugin_id_conflict()));
        }
        installed_directory(entry, &library, message::err_plugin_update_directory)?;
        // 提交后会删除旧目录，不能连同安装包或开发目录一起删除。
        if canonical_source.starts_with(entry.directory.canonicalize()?) {
            return Err(io::Error::other(message::err_plugin_directory_overlap()));
        }
        entry.directory.clone()
    } else {
        let name = canonical_source
            .file_name()
            .ok_or_else(|| io::Error::other(message::err_plugin_file_directory()))?;
        checked_target(Some(&root), Path::new(name))?
    };
    let replacement = existing.map(|entry| entry.directory.as_path());
    let mut stopped = false;
    let result = replace_directory(
        &destination,
        |staged| {
            copy_package(source, manifest, staged)?;
            if let Some(path) = replacement {
                // 暂存完成后再核对原目录，避免复制期间中断当前会话。
                let installed = read_manifest(path)?;
                if installed.guid != manifest.guid || installed.id != manifest.id {
                    return Err(io::Error::other(message::err_plugin_config_changed()));
                }
                stop_plugin(path, commands, wake)?;
                stopped = true;
            } else if destination.try_exists()? {
                return Err(io::Error::from(io::ErrorKind::AlreadyExists));
            }
            Ok(())
        },
        || {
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
            save_preferences(next, |registry| {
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
        },
    );
    match result {
        Ok((next, cleanup)) => {
            if let Some(warning) = registry::cleanup_warning(&root, cleanup) {
                output.warning(Category::Plugin, warning);
            }
            registry::publish(next, output)?;
            wake.signal();
            Ok(())
        }
        Err(error) => {
            let pending = matches!(
                error
                    .get_ref()
                    .and_then(|inner| inner.downcast_ref::<FileError>()),
                Some(FileError::DirectoryRollback { .. })
            );
            if !stopped && !pending {
                return Err(error);
            }
            let mut next = (*current).clone();
            if pending {
                next.suspended = Some(guid.clone());
            }
            let restore = registry::publish(next, output).map(|_| wake.signal());
            crate::with_cleanup(Err(error), restore, crate::Cleanup::PluginRestore)
        }
    }
}

fn copy_package(source: &Path, manifest: &Manifest, destination: &Path) -> io::Result<()> {
    for file in manifest.package_files() {
        let relative = Path::new(file);
        let path = checked_target(Some(source), relative)?;
        if !fs::metadata(&path)?.is_file() {
            return Err(io::Error::other(message::err_plugin_regular_file(file)));
        }
        let target = checked_target(Some(destination), relative)?;
        let parent = target
            .parent()
            .ok_or_else(|| io::Error::other(message::err_plugin_file_directory()))?;
        fs::create_dir_all(parent)?;
        fs::copy(path, target)?;
    }
    Ok(())
}

pub fn uninstall(
    path: &Path,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let _operation = begin_operation()?;
    let library = directory()?;
    let current = registry_for_directory_change(&library, wake, output)?;
    let entry = current
        .entries()
        .iter()
        .find(|entry| entry.directory == path)
        .ok_or_else(|| io::Error::other(message::err_plugin_not_listed()))?;
    let (root, relative) =
        installed_directory(entry, &library, message::err_plugin_uninstall_directory)?;
    stop_plugin(path, commands, wake)?;
    let removal = checked_target(Some(&root), relative).and_then(fs::remove_dir_all);
    // 删除失败也发布现存目录，使被停止的插件恢复到原来的启用状态。
    let refresh = (|| {
        let next = with_preferences(current.reload(&library, None)?)?;
        registry::publish(next, output)?;
        wake.signal();
        Ok(())
    })();
    crate::with_cleanup(removal, refresh, crate::Cleanup::PluginRestore)
}

#[cfg(test)]
#[path = "../../../tests/src/plugins/local/manager_test.rs"]
mod tests;
