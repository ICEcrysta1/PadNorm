//! 监视配置目录，修复并向界面与设备线程发布已应用的配置。

use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::time::Duration;
use std::time::Instant;

use padnorm_message::Text;
use padnorm_platform::directory_watch::ChangeWatch;

use super::LoadedProfile;
use super::Snapshot;
use super::load_active;
use super::parse_at;
use super::repair_profile;
use crate::files::io::error_at;
use crate::files::io::read_text;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::settings::Settings;
use crate::settings::profile::Profile;

/// 配置始终携带所属型号，避免切换界面或热加载时应用到另一种设备。
#[derive(Clone, Debug)]
pub(crate) struct DeviceProfile {
    pub(crate) device: &'static DeviceDefinition,
    pub(crate) profile: Profile,
}

/// 配置更新通道；读错误改经 messages 原生弹窗投递，不再占用此通道。
#[derive(Clone, Debug)]
pub(crate) enum Update {
    Persistence,
    Profile(Box<DeviceProfile>),
}

struct ProfileWatch {
    device: &'static DeviceDefinition,
    current: Option<Arc<Snapshot>>,
    error: Option<Text>,
}

impl ProfileWatch {
    fn seed(
        device: &'static DeviceDefinition,
        settings: &Settings,
        loaded: io::Result<LoadedProfile>,
    ) -> Self {
        let mut error = None;
        let current = match loaded {
            Ok(loaded) => Some(Arc::new(Snapshot {
                device: loaded.device,
                path: loaded.path,
                profile: loaded.profile,
                profile_text: loaded.text,
                settings: settings.clone(),
            })),
            Err(err) => {
                report_reload_error(&mut error, Some(err), Some(device.id));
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
        let path = settings.active_profile_path(directory, device.id)?;
        let text = read_text(&path)?;
        let unchanged = |text: &str| {
            self.current.as_ref().is_some_and(|current| {
                current.path == path
                    && current.profile_text == text
                    && current.settings.devices[device.id] == settings.devices[device.id]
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
            match parse_at(&path, &text, device) {
                Ok(profile) => (text, profile),
                Err(_) => {
                    let last_good = repair_content(
                        device,
                        &path,
                        &text,
                        self.current
                            .as_ref()
                            .map(|current| (current.path.as_path(), current.profile_text.as_str())),
                        self.current.as_ref().map(|current| &current.profile),
                    )?;
                    repair_profile(&path, &text, &last_good, device)?
                }
            }
        };
        Ok((!unchanged(&profile_text)).then(|| Snapshot {
            device,
            settings: settings.clone(),
            path,
            profile,
            profile_text,
        }))
    }
}

/// 一轮读取的快照同时供设备线程和界面使用。界面订阅也能读到订阅建立前的最新状态。
#[derive(Clone, Default)]
pub(crate) struct Observations {
    pub(crate) settings: Option<Arc<Settings>>,
    pub(crate) profiles: std::collections::BTreeMap<&'static str, Observation>,
}

#[derive(Clone)]
pub(crate) struct Observation {
    pub(crate) revision: u64,
    pub(crate) started: Instant,
    pub(crate) snapshot: Arc<Snapshot>,
}

#[derive(Clone)]
pub(crate) struct CatalogFeed {
    pub(crate) updates: tokio::sync::watch::Receiver<Observations>,
    pub(crate) revision: Arc<AtomicU64>,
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
        settings: Settings,
        observations: &tokio::sync::watch::Sender<Observations>,
        revision: &AtomicU64,
    ) -> Self {
        let profiles = crate::mapping::gamepad::device::models::DEVICES
            .iter()
            .map(|&device| {
                let revision = revision.load(Ordering::Relaxed);
                let started = Instant::now();
                let profile = ProfileWatch::seed(
                    device,
                    &settings,
                    load_active(&directory, &settings, device),
                );
                if let Some(snapshot) = &profile.current {
                    observations.send_modify(|view| {
                        view.profiles.insert(
                            device.id,
                            Observation {
                                revision,
                                started,
                                snapshot: snapshot.clone(),
                            },
                        );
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

    pub(crate) fn initial_profiles(&self) -> Vec<DeviceProfile> {
        self.profiles
            .iter()
            .filter_map(|profile| {
                let snapshot = profile.current.as_ref()?;
                Some(DeviceProfile {
                    device: snapshot.device,
                    profile: snapshot.profile.clone(),
                })
            })
            .collect()
    }
}

impl CatalogFeed {
    pub(crate) fn channel() -> (tokio::sync::watch::Sender<Observations>, Self) {
        let (sender, updates) = tokio::sync::watch::channel(Observations::default());
        (
            sender,
            Self {
                updates,
                revision: Arc::new(AtomicU64::new(0)),
            },
        )
    }
}

enum WatchRefresh {
    Ready,
    Retry,
    Stop,
}

/// 正常时等待目录通知，刷新出错时退避重试，处理文件解锁未产生新通知的情况。
fn watch_directory(
    directory: &Path,
    should_stop: impl Fn() -> bool,
    mut refresh: impl FnMut() -> WatchRefresh,
) {
    let mut change = ChangeWatch::new(directory).ok();
    let mut delay = Duration::from_secs(1);
    while !should_stop() {
        // 初始化失败后每轮重试建立监听，目录恢复即回到事件驱动，而非永久退化为轮询。
        if change.is_none() {
            change = ChangeWatch::new(directory).ok();
        }
        // 先武装通知再刷新：刷新读盘期间的磁盘变更也被捕获，纯事件驱动不漏事件。
        let armed = change
            .as_mut()
            .and_then(|change| change.arm().then_some(change));
        let result = refresh();
        if matches!(result, WatchRefresh::Stop) {
            return;
        }
        let retry = if matches!(result, WatchRefresh::Retry) {
            let retry = delay;
            delay = (delay * 2).min(Duration::from_secs(30));
            Some(retry)
        } else {
            delay = Duration::from_secs(1);
            None
        };
        if let Some(change) = armed {
            let outcome = padnorm_wait::wait_until(
                retry.map(|delay| Instant::now() + delay),
                WATCH_WAIT_SLICE,
                |chunk| change.wait(chunk),
                &should_stop,
            );
            if !matches!(outcome, Ok(padnorm_wait::WaitOutcome::Ready(()))) {
                if outcome.is_err() {
                    sleep_until_stop(WATCH_WAIT_SLICE, &should_stop);
                }
                change.cancel();
            }
        } else {
            // 武装失败或通知不可用：退避后重试，降低故障时读盘频率。
            sleep_until_stop(retry.unwrap_or(Duration::from_secs(1)), &should_stop);
        }
    }
}

const WATCH_WAIT_SLICE: Duration = Duration::from_millis(250);

/// 使用与事件等待一致的切片进行可中断退避。
fn sleep_until_stop(timeout: Duration, should_stop: &impl Fn() -> bool) {
    padnorm_wait::pause(Instant::now() + timeout, WATCH_WAIT_SLICE, should_stop);
}

impl CatalogWatch {
    /// 沿用已发布的启动快照，通过单个目录监视器增量刷新两个消费方。
    pub(crate) fn run(
        self,
        updates: Sender<Update>,
        observations: tokio::sync::watch::Sender<Observations>,
        revision: Arc<AtomicU64>,
        should_stop: impl Fn() -> bool,
    ) {
        let Self {
            directory,
            settings: mut previous_settings,
            mut profiles,
        } = self;
        let settings_path = directory.join("settings.yaml");
        let mut settings_error = None;
        watch_directory(&directory, should_stop, || {
            let rev = revision.load(Ordering::Relaxed);
            let started = Instant::now();
            let settings = match Settings::reload_at(&settings_path) {
                Ok(settings) => {
                    report_reload_error(&mut settings_error, None, None);
                    settings
                }
                Err(error) => {
                    report_reload_error(
                        &mut settings_error,
                        Some(error_at(&settings_path, error)),
                        None,
                    );
                    return WatchRefresh::Retry;
                }
            };
            if (previous_settings.restore_mapping != settings.restore_mapping
                || previous_settings.controller_state != settings.controller_state)
                && updates.send(Update::Persistence).is_err()
            {
                return WatchRefresh::Stop;
            }
            let global_changed = previous_settings.language != settings.language
                || previous_settings.theme != settings.theme
                || previous_settings.repositories != settings.repositories
                || previous_settings.restore_mapping != settings.restore_mapping
                || previous_settings.debug != settings.debug;
            let mut changed = Vec::new();
            let mut retry = false;
            for profile in &mut profiles {
                let device = profile.device;
                match profile.read(&directory, &settings) {
                    Ok(next) => {
                        report_reload_error(&mut profile.error, None, Some(device.id));
                        if let Some(snapshot) = next {
                            if profile
                                .current
                                .as_ref()
                                .is_none_or(|current| current.profile != snapshot.profile)
                                && updates
                                    .send(Update::Profile(Box::new(DeviceProfile {
                                        device,
                                        profile: snapshot.profile.clone(),
                                    })))
                                    .is_err()
                            {
                                return WatchRefresh::Stop;
                            }
                            let snapshot = Arc::new(snapshot);
                            profile.current = Some(snapshot.clone());
                            changed.push((
                                device.id,
                                Observation {
                                    revision: rev,
                                    started,
                                    snapshot,
                                },
                            ));
                        }
                    }
                    Err(error) => {
                        report_reload_error(&mut profile.error, Some(error), Some(device.id));
                        retry = true;
                    }
                }
            }
            if global_changed || !changed.is_empty() {
                observations.send_modify(|view| {
                    if global_changed {
                        view.settings = Some(Arc::new(settings.clone()));
                    }
                    view.profiles.extend(changed);
                });
            }
            previous_settings = settings;
            if retry {
                WatchRefresh::Retry
            } else {
                WatchRefresh::Ready
            }
        });
    }
}

/// 读错误去重后经 messages 原生弹窗投递（设备级归映射、settings 级归设置）；
/// 恢复（None）只更新去重基线，不弹窗。错误不再经 UI 通道，忙/守门吞不掉。
fn report_reload_error(
    previous: &mut Option<Text>,
    error: Option<io::Error>,
    device: Option<&'static str>,
) {
    let error = error.as_ref().map(crate::integrations::errors::to_text);
    if *previous != error {
        *previous = error.clone();
        if let Some(error) = error {
            let category = if device.is_some() {
                crate::messages::Category::Mapping
            } else {
                crate::messages::Category::Settings
            };
            crate::messages::error(category, error);
        }
    }
}

/// 热加载修复内容依次采用同路径上次原文、已应用配置、抢救结果或设备默认。
fn repair_content(
    device: &DeviceDefinition,
    path: &Path,
    text: &str,
    previous: Option<(&Path, &str)>,
    current: Option<&Profile>,
) -> io::Result<String> {
    if let Some((_, previous)) = previous.filter(|(previous_path, _)| *previous_path == path) {
        return Ok(previous.to_owned());
    }
    let content = match current {
        Some(profile) => profile.to_yaml(),
        None => Profile::repair(text, device)
            .unwrap_or_else(|_| Profile::for_device(device))
            .to_yaml(),
    };
    content.map_err(|error| error_at(path, error))
}

#[cfg(test)]
#[path = "../../../tests/src/files/catalog/watch_test.rs"]
mod tests;
