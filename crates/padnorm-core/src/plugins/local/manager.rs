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

use fs_kit::ConfigFile;
use fs_kit::DirectoryChange;
use fs_kit::FileError;
use fs_kit::change_directory;
use fs_kit::checked_target;
use fs_kit::read_text;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_platform::wait::Wake;
use padnorm_plugin_api::ConfigForm;
use padnorm_plugin_api::ConfigScope;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::Manifest;

use super::preferences::decode_preferences;
use super::preferences::forget_directory;
use super::preferences::preferences_path;
use super::preferences::with_preferences;
use super::preferences::write_preferences;
use super::registry;
use super::registry::PluginEntry;
use super::registry::PluginSource;
use super::registry::Registry;
use super::registry::directory;
use super::registry::registry;
use crate::integrations::errors::error_at;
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
use crate::settings::merge_checked;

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
    registry::publish(save_preferences(registry, edit)?, wake, output)
}

fn save_preferences(
    mut registry: Registry,
    edit: impl FnOnce(&mut Registry) -> io::Result<()>,
) -> io::Result<Registry> {
    let path = preferences_path()?;
    let file = ConfigFile::read(&path)?;
    let (preferences, _) = decode_preferences(&file).map_err(|error| error_at(&path, error))?;
    let unmatched = registry.apply_preferences(preferences);
    edit(&mut registry)?;
    // 不让其它插件的保存操作清掉暂时无法匹配的偏好。
    for (guid, preference) in unmatched {
        registry.preferences.entry(guid).or_insert(preference);
    }
    registry.apply_preferences(write_preferences(&file, &registry.preferences)?);
    Ok(registry)
}

pub fn set_enabled(
    entry: &PluginEntry,
    enabled: bool,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let _operation = begin_operation()?;
    let manifest = entry.identity()?;
    let guid = &manifest.guid;
    let mut registry = (*registry()?).clone();
    if enabled && registry.suspended.as_ref() == Some(&entry.directory) {
        registry = registry.recover(&directory()?)?;
    }
    registered_manifest(&registry, entry)?;
    save(registry, wake, output, |registry| {
        let preference = registry.preferences.entry(guid.clone()).or_default();
        preference.bind(&manifest.id, entry.relative_directory());
        preference.enabled = enabled;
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
    entry: &PluginEntry,
    expected: &ConfigForm,
    configuration: ConfigForm,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let _operation = begin_operation()?;
    let registry = (*registry()?).clone();
    let manifest = registered_manifest(&registry, entry)?;
    if manifest.config_file.is_none() {
        return Err(io::Error::other(message::err_plugin_no_config()));
    }
    let guid = manifest.guid.clone();
    let defaults = read_configuration(&entry.directory, manifest)?;
    let conflict = || io::Error::other(message::err_plugin_config_changed());
    if registry.configurations.get(&guid) != Some(&defaults) {
        return Err(conflict());
    }
    save(registry, wake, output, |registry| {
        let current = registry.global_config(&guid);
        if current.fields.len() != expected.fields.len()
            || current.fields.len() != configuration.fields.len()
        {
            return Err(conflict());
        }
        let preference = registry.preferences.entry(guid).or_default();
        preference.bind(&entry.identity()?.id, entry.relative_directory());
        let overrides = &mut preference.config;
        for (((default, current), base), edited) in defaults
            .fields
            .into_iter()
            .filter(|field| field.scope == ConfigScope::Global)
            .zip(current.fields)
            .zip(&expected.fields)
            .zip(configuration.fields)
        {
            if base.id != current.id || edited.id != current.id {
                return Err(conflict());
            }
            let merged = merge_checked(base, &edited, &current).ok_or_else(conflict)?;
            if &current == merged {
                continue;
            }
            let value = ConfigValue::from(&merged.control);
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

/// 输入会话就绪和主题实际应用后共用后台保存，不阻塞设备或界面线程。
pub(crate) fn record_usage(started: Vec<Arc<Manifest>>, wake: &Wake, output: &Output) {
    if started.is_empty() {
        return;
    }
    let pending = crate::files::background::PendingSave::start();
    let wake = wake.clone();
    let output = output.clone();
    std::thread::spawn(move || {
        let _pending = pending;
        save_usage(started, &wake, &output);
    });
}

fn save_usage(started: Vec<Arc<Manifest>>, wake: &Wake, output: &Output) {
    let result = (|| {
        let _operation = begin_operation()?;
        let registry = (*registry()?).clone();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs();
        save(registry, wake, output, |registry| {
            for manifest in started {
                // 异步保存前同一 GUID 可能已经换成另一个安装实例。
                if registry
                    .manifests
                    .iter()
                    .any(|item| Arc::ptr_eq(item, &manifest))
                    && registry.enabled(&manifest.guid)
                    && let Some(preference) = registry.preferences.get_mut(&manifest.guid)
                {
                    preference.last_used = now;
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

/// 两个来源共用一次扫描。只发布有效变化，避免写入日志时反复重建设备会话。
pub(crate) fn refresh_installed(library: &Path, wake: &Wake, output: &Output) -> io::Result<()> {
    // 与启停、保存和卸载串行，在锁内取得最新快照，保留既有 GUID 归属。
    let _operation = begin_operation()?;
    let current = registry_for_directory_change(library, wake, output)?;
    let next = current.reload(library, None)?;
    if current.entries() != next.entries() {
        registry::publish(with_preferences(next)?, wake, output)?;
    }
    Ok(())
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
    install_directory(source, None, commands, wake, output)
}

/// 下载完成后才进入安装锁。
pub fn install_online(
    repository: &str,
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
            Some((repository, &package.manifest)),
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

fn current_entry<'a>(
    registry: &'a Registry,
    expected: &PluginEntry,
) -> io::Result<&'a PluginEntry> {
    let manifest = expected.identity().ok();
    registry
        .entries()
        .iter()
        .find(|entry| {
            entry.source == expected.source
                && entry.directory == expected.directory
                && match manifest {
                    Some(item) => entry.matches_identity(&item.guid, &item.id),
                    None => *entry == expected,
                }
        })
        .ok_or_else(|| io::Error::other(message::err_plugin_not_listed()))
}

fn verify_identity(entry: &PluginEntry, path: &Path) -> io::Result<()> {
    let matches = if let Some(directory) = entry.unidentified_directory {
        let manifest = checked_target(Some(path), Path::new(Manifest::FILE_NAME))?;
        directory == padnorm_platform::filesystem::directory_id(path)?
            && entry.manifest_bytes.as_deref() == ConfigFile::read(&manifest)?.bytes()
    } else {
        entry.identity()?;
        let installed = read_manifest(path)?;
        entry.matches_identity(&installed.guid, &installed.id)
    };
    if matches {
        Ok(())
    } else {
        Err(io::Error::other(message::err_plugin_config_changed()))
    }
}

fn registered_manifest<'a>(
    registry: &'a Registry,
    expected: &PluginEntry,
) -> io::Result<&'a Manifest> {
    let entry = current_entry(registry, expected)?;
    if !entry.is_registered() {
        return Err(io::Error::other(message::err_plugin_invalid_manifest()));
    }
    verify_identity(entry, &entry.directory)?;
    entry.identity()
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
    registry::publish(restored, wake, output)?;
    registry()
}

fn install_directory(
    source: &Path,
    online: Option<(&str, &Manifest)>,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let manifest = read_manifest(source)?;
    if online.is_some_and(|(_, expected)| *expected != manifest) {
        return Err(io::Error::other(message::err_repository_manifest_mismatch()));
    }
    validate_manifest(&manifest)?;
    validate_package(&manifest)?;
    let repository = online.map(|(url, _)| url);
    change_plugin(
        Change::Install {
            source,
            repository,
            manifest: &manifest,
        },
        commands,
        wake,
        output,
    )
}

pub fn uninstall(
    entry: &PluginEntry,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    change_plugin(Change::Uninstall(entry), commands, wake, output)
}

#[derive(Clone, Copy)]
enum Change<'a> {
    Install {
        source: &'a Path,
        repository: Option<&'a str>,
        manifest: &'a Manifest,
    },
    Uninstall(&'a PluginEntry),
}

fn install_target(
    source: &Path,
    root: &Path,
    existing: Option<&PluginEntry>,
) -> io::Result<PathBuf> {
    fs::create_dir_all(root)?;
    let source = source.canonicalize()?;
    if root.canonicalize()?.starts_with(&source) {
        return Err(io::Error::other(message::err_plugin_directory_overlap()));
    }
    if let Some(entry) = existing {
        if source.starts_with(entry.directory.canonicalize()?) {
            return Err(io::Error::other(message::err_plugin_directory_overlap()));
        }
        Ok(entry.directory.clone())
    } else {
        let name = source
            .file_name()
            .ok_or_else(|| io::Error::other(message::err_plugin_file_directory()))?;
        checked_target(Some(root), Path::new(name))
    }
}

fn change_plugin(
    change: Change<'_>,
    commands: &mpsc::Sender<Command>,
    wake: &Wake,
    output: &Output,
) -> io::Result<()> {
    let _operation = begin_operation()?;
    let library = directory()?;
    let current = registry_for_directory_change(&library, wake, output)?;
    let origin = match change {
        Change::Install {
            repository: Some(_),
            ..
        } => PluginSource::Online,
        Change::Install {
            repository: None, ..
        } => PluginSource::Offline,
        Change::Uninstall(entry) => entry.source,
    };
    let root = checked_target(Some(&library), Path::new(origin.folder()))?;
    let (existing, destination) = match change {
        Change::Install {
            source,
            repository,
            manifest,
        } => {
            let guid = &manifest.guid;
            if PluginSource::ALL
                .into_iter()
                .any(|other| other != origin && current.installed(other, guid).is_some())
            {
                return Err(io::Error::other(message::err_plugin_source_conflict()));
            }
            let existing = current.installed(origin, guid);
            if let Some(entry) = existing {
                if !entry.matches_identity(guid, &manifest.id) {
                    return Err(io::Error::other(message::err_plugin_id_conflict()));
                }
                if repository
                    .is_some_and(|url| current.online_entry(url, guid, &manifest.id).is_none())
                {
                    return Err(io::Error::other(message::err_plugin_config_changed()));
                }
            }
            (existing, install_target(source, &root, existing)?)
        }
        Change::Uninstall(expected) => {
            let entry = current_entry(&current, expected)?;
            (Some(entry), entry.directory.clone())
        }
    };
    if destination.parent() != Some(root.as_path()) {
        return Err(io::Error::other(match change {
            Change::Install { .. } => message::err_plugin_update_directory(),
            Change::Uninstall(_) => message::err_plugin_uninstall_directory(),
        }));
    }
    let mut stopped = false;
    let result = change_directory(
        &destination,
        |staged| {
            let action = match change {
                Change::Install {
                    source, manifest, ..
                } => {
                    copy_package(source, manifest, staged)?;
                    if read_manifest(staged)? != *manifest {
                        return Err(io::Error::other(message::err_plugin_config_changed()));
                    }
                    DirectoryChange::Replace
                }
                Change::Uninstall(_) => DirectoryChange::Remove,
            };
            if let Some(entry) = existing {
                verify_identity(entry, &destination)?;
                stop_plugin(&destination, commands, wake)?;
                stopped = true;
                verify_identity(entry, &destination)?;
            } else if destination.try_exists()? {
                return Err(io::Error::from(io::ErrorKind::AlreadyExists));
            }
            Ok(action)
        },
        |previous| {
            // 再校验实际移走的目录，防止最后一次读取与重命名之间被换包。
            match (existing, previous) {
                (Some(entry), Some(path)) => verify_identity(entry, path)?,
                (None, None) => {}
                _ => return Err(io::Error::other(message::err_plugin_config_changed())),
            }
            let mut next =
                current.reload(&library, existing.map(|entry| entry.directory.as_path()))?;
            let Change::Install {
                repository,
                manifest,
                ..
            } = change
            else {
                next.apply_preferences(current.preferences.clone());
                return Ok(next);
            };
            let guid = &manifest.guid;
            let installed = next
                .installed(origin, guid)
                .filter(|entry| entry.is_registered())
                .ok_or_else(|| io::Error::other(message::err_plugin_install_registration()))?;
            if installed.directory != destination {
                return Err(io::Error::other(message::err_plugin_duplicate_guid(guid)));
            }
            if installed.manifest.as_deref() != Some(manifest) {
                return Err(io::Error::other(message::err_plugin_config_changed()));
            }
            let directory = installed.relative_directory();
            save_preferences(next, |registry| {
                if existing.is_some()
                    && repository
                        .is_some_and(|url| registry.online_entry(url, guid, &manifest.id).is_none())
                {
                    return Err(io::Error::other(message::err_plugin_config_changed()));
                }
                let preference = registry.preferences.entry(guid.clone()).or_default();
                if existing.is_none() {
                    preference.enabled = false;
                    preference.last_used = 0;
                }
                preference.bind(&manifest.id, directory);
                preference.repository = repository.map(str::to_owned);
                Ok(())
            })
        },
        forget_directory,
    );
    match result {
        Ok((next, cleanup)) => {
            if let Some(warning) = registry::cleanup_warning(&root, cleanup) {
                output.warning(Category::Plugin, warning);
            }
            registry::publish(next, wake, output)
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
            let next = if !pending && let Ok(mut refreshed) = current.reload(&library, None) {
                refreshed.apply_preferences(current.preferences.clone());
                refreshed
            } else {
                let mut suspended = (*current).clone();
                suspended.suspended = Some(destination);
                suspended
            };
            let restore = registry::publish(next, wake, output);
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

#[cfg(test)]
#[path = "../../../tests/src/plugins/local/manager_test.rs"]
mod tests;
