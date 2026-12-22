//! 统一监视映射与本地插件目录，向界面与设备线程发布已应用的配置。

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::time::Instant;

use fs_kit::watch::Refresh;
use padnorm_gamepad::models::DeviceDefinition;
use padnorm_message::Text;
use padnorm_platform::directory_watch::ChangeWatch;

use super::catalog::Snapshot;
use super::catalog::active_text;
use super::catalog::load_startup;
use super::catalog::lock_catalog;
use super::catalog::parse_or_repair_profile;
use crate::integrations::errors::error_at;
use crate::integrations::output::Category;
use crate::integrations::output::Event;
use crate::integrations::output::Output;
use crate::settings::Settings;
use crate::settings::profile::Profile;

/// 通知设备线程重新应用持久化配置或当前映射。
#[derive(Debug)]
pub(crate) enum Update {
    Persistence,
    Profile(Arc<Snapshot>),
}

struct ProfileWatch {
    device: &'static DeviceDefinition,
    current: Option<Arc<Snapshot>>,
    error: Option<Text>,
}

impl ProfileWatch {
    fn seed(
        device: &'static DeviceDefinition,
        loaded: io::Result<Snapshot>,
        output: &Output,
    ) -> Self {
        let mut error = None;
        let current = match loaded {
            Ok(snapshot) => Some(Arc::new(snapshot)),
            Err(err) => {
                report_reload_error(output, Category::Mapping, &mut error, Some(err));
                None
            }
        };
        Self {
            device,
            current,
            error,
        }
    }

    fn read(&self, directory: &Path, settings: &Settings) -> io::Result<Option<Snapshot>> {
        let device = self.device;
        let (catalog, path) = settings.active_profile(directory, device.id)?;
        let text = active_text(&path, self.current.as_deref())?;
        let unchanged = |text: &str| {
            self.current.as_ref().is_some_and(|current| {
                current.path == path && current.profile_text == text && current.catalog == catalog
            })
        };
        if unchanged(&text) {
            return Ok(None);
        }
        let (profile_text, profile) = if let Some(current) = self
            .current
            .as_ref()
            .filter(|current| current.profile_text == text)
        {
            (text, current.profile.clone())
        } else {
            parse_or_repair_profile(&path, text, |text| match &self.current {
                Some(current) if current.path == path => Ok(current.profile_text.clone()),
                Some(_) => Profile::repair(text)?.to_yaml(),
                None => Profile::repair(text).unwrap_or_default().to_yaml(),
            })?
        };
        Ok((!unchanged(&profile_text)).then(|| Snapshot {
            device,
            catalog,
            path,
            profile,
            profile_text,
        }))
    }
}

pub(crate) struct CatalogWatch {
    directory: PathBuf,
    settings: Settings,
    profiles: Vec<ProfileWatch>,
}

impl CatalogWatch {
    /// 按型号加载后立即发布同一份启动快照，避免界面等待其余型号或再次解析。
    pub(crate) fn load(
        directory: PathBuf,
        mut settings: Settings,
        output: &Output,
        revision: &AtomicU64,
    ) -> Self {
        let profiles = padnorm_gamepad::models::DEVICES
            .iter()
            .map(|&device| {
                let revision = revision.load(Ordering::Relaxed);
                let started = Instant::now();
                let profile = ProfileWatch::seed(
                    device,
                    load_startup(&directory, &mut settings, device),
                    output,
                );
                if let Some(snapshot) = &profile.current {
                    output.emit(Event::Profile {
                        revision,
                        started,
                        snapshot: snapshot.clone(),
                    });
                }
                profile
            })
            .collect();
        Self {
            directory,
            settings,
            profiles,
        }
    }

    pub(crate) fn initial_profiles(&self) -> BTreeMap<&'static str, Arc<Snapshot>> {
        self.profiles
            .iter()
            .filter_map(|profile| Some((profile.device.id, profile.current.clone()?)))
            .collect()
    }

    /// 同一线程等待两个目录，变更只刷新命中的列表。
    pub(crate) fn run(
        self,
        updates: Sender<Update>,
        output: &Output,
        revision: &AtomicU64,
        offline: &Path,
        mut refresh_plugins: impl FnMut() -> io::Result<()>,
        should_stop: impl Fn() -> bool,
    ) {
        let Self {
            directory,
            settings: mut previous_settings,
            mut profiles,
        } = self;
        let settings_path = Settings::path_in(&directory);
        let mut settings_error = None;
        let mut plugin_error = None;
        fs_kit::watch::directories::<ChangeWatch>(&[&directory, offline], should_stop, |root| {
            if root == offline {
                let error = refresh_plugins().err();
                report_reload_error(output, Category::Plugin, &mut plugin_error, error);
                return if plugin_error.is_some() {
                    Refresh::Retry
                } else {
                    Refresh::Ready
                };
            }
            let catalog = lock_catalog();
            let rev = revision.load(Ordering::Relaxed);
            let started = Instant::now();
            let settings = match Settings::reload_at(&settings_path) {
                Ok(settings) => settings,
                Err(error) => {
                    report_reload_error(
                        output,
                        Category::Settings,
                        &mut settings_error,
                        Some(error_at(&settings_path, error)),
                    );
                    return Refresh::Retry;
                }
            };
            if (previous_settings.restore_mapping != settings.restore_mapping
                || previous_settings.controller_state != settings.controller_state)
                && updates.send(Update::Persistence).is_err()
            {
                return Refresh::Stop;
            }
            let global_changed = previous_settings.language != settings.language
                || previous_settings.repositories != settings.repositories
                || previous_settings.controller_state.mapped != settings.controller_state.mapped
                || previous_settings.restore_mapping != settings.restore_mapping;
            let mut changed = Vec::new();
            let mut orders = Vec::new();
            let mut retry = false;
            for profile in &mut profiles {
                match profile.read(&directory, &settings) {
                    Ok(next) => {
                        report_reload_error(output, Category::Mapping, &mut profile.error, None);
                        if let Some(snapshot) = next {
                            let snapshot = Arc::new(snapshot);
                            if profile
                                .current
                                .as_ref()
                                .is_none_or(|current| current.profile != snapshot.profile)
                                && updates.send(Update::Profile(snapshot.clone())).is_err()
                            {
                                return Refresh::Stop;
                            }
                            profile.current = Some(snapshot.clone());
                            changed.push(Event::Profile {
                                revision: rev,
                                started,
                                snapshot,
                            });
                        }
                        if let Some(current) = &profile.current
                            && settings.devices[profile.device.id] != current.catalog
                        {
                            orders.push((profile.device.id, current.catalog.clone()));
                        }
                    }
                    Err(error) => {
                        report_reload_error(
                            output,
                            Category::Mapping,
                            &mut profile.error,
                            Some(error),
                        );
                        retry = true;
                    }
                }
            }
            // 一批目录变更只写一次排序，期间其他操作提交的新顺序留给下一轮重新读取。
            let error = if orders.is_empty() {
                None
            } else {
                Settings::update_at(&settings_path, |latest| {
                    for (device, catalog) in orders {
                        latest.apply_catalog(device, &settings.devices[device], &catalog)?;
                    }
                    Ok(())
                })
                .err()
            };
            drop(catalog);
            report_reload_error(output, Category::Settings, &mut settings_error, error);
            if global_changed {
                output.emit(Event::SettingsChanged);
            }
            for event in changed {
                output.emit(event);
            }
            previous_settings = settings;
            if retry || settings_error.is_some() {
                Refresh::Retry
            } else {
                Refresh::Ready
            }
        });
    }
}

/// 读错误去重后经统一出口投递（设备级归映射、settings 级归设置）；
/// 恢复（None）只更新去重基线，不弹窗。错误不再经 UI 通道，忙/守门吞不掉。
fn report_reload_error(
    output: &Output,
    category: Category,
    previous: &mut Option<Text>,
    error: Option<io::Error>,
) {
    let error = error.as_ref().map(crate::integrations::errors::to_text);
    if *previous != error {
        *previous = error.clone();
        if let Some(error) = error {
            output.error(category, error);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/src/files/watch_test.rs"]
mod tests;
