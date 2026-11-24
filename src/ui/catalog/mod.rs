//! 共享配置目录：持各设备 Snapshot 内存基线，独立于页面生命周期。
//! 配置列表视图与配置操作迁自 button_mapping::Page，语义保持一致；
//! 草稿脏守卫由 main_page 协调，本模块只守 busy 与 profile_edit。

mod profile_menu;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use iced::widget::{Space, column, row};
use iced::{Element, Fill, Subscription, Task};

use crate::assets::{action, navigation, status};
use crate::mapping::gamepad::device::models;
use crate::settings::{
    DeviceProfiles, Settings,
    catalog::{Snapshot, WatchRefresh},
};
use crate::ui::{controls, theme};
use controls::{caption, label};

#[derive(Clone)]
pub(super) struct Catalog {
    directory: PathBuf,
    selected: Option<&'static str>,
    snapshots: BTreeMap<&'static str, Snapshot>,
    loading: BTreeSet<&'static str>,
    /// busy 期间到达的 Synced 不丢弃而是记入此集合：监视线程已推进指纹不会重发，
    /// 操作完成后对这些设备重新读盘补同步，避免文件对话框等长 busy 窗口丢失外部修改。
    pending: BTreeSet<&'static str>,
    synced_at: BTreeMap<&'static str, Instant>,
    profile_edit: Option<ProfileNameEdit>,
    busy: bool,
    /// 基线代际，与监视线程共享：配置操作发起与完成（Written）各递增一次。
    /// 监视读盘前读取并给 Synced 打标，过期/在途快照据此丢弃，不回退较新基线。
    revision: Arc<AtomicU64>,
    /// 首载失败重试的退避间隔，指数增长封顶，避免持续损坏时无限每秒空转重绘。
    retry_delay: Duration,
}

#[derive(Clone)]
struct ProfileNameEdit {
    original: Option<String>,
    name: String,
}

/// 订阅 key：目录 + 与 Catalog 共享的基线代际。run_with 的 builder 须为非捕获
/// fn 指针，共享计数器只能经 key 传入；AtomicU64 无 Hash，按 Arc 指针身份哈希。
struct WatchKey {
    directory: PathBuf,
    revision: Arc<AtomicU64>,
}

impl std::hash::Hash for WatchKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.directory.hash(state);
        Arc::as_ptr(&self.revision).hash(state);
    }
}

#[derive(Debug, Clone)]
pub(super) enum Message {
    Select(&'static str),
    Loaded(&'static str, u64, Result<Box<Snapshot>, String>),
    /// 监视同步快照，携带读盘前读到的基线代际；代际落后即丢弃，busy 时记入 pending
    /// 待操作完成后重读补同步（不丢外部修改）。
    Synced(&'static str, u64, Instant, Box<Snapshot>),
    RetrySync(&'static str, Duration),
    Activate(String),
    ProfileAction(String, profile_menu::Action),
    NewProfile,
    ImportProfile,
    ProfileName(String),
    CancelProfile,
    SubmitProfileName,
    Written(Result<Box<Snapshot>, String>),
    Exported(Result<Option<()>, String>),
    Imported(Result<Option<Box<Snapshot>>, String>),
    /// 全局设置（语言/主题/仓库/恢复映射）外部变更，交设置页应用并保留其草稿。
    SettingsChanged(Box<Settings>),
}

impl Catalog {
    pub(super) fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            selected: None,
            snapshots: BTreeMap::new(),
            loading: BTreeSet::new(),
            pending: BTreeSet::new(),
            synced_at: BTreeMap::new(),
            profile_edit: None,
            busy: false,
            revision: Arc::new(AtomicU64::new(0)),
            retry_delay: Duration::from_secs(1),
        }
    }

    /// 后台监视配置目录：纯事件驱动（先武装通知再刷新），reload_at 采纳磁盘设置、
    /// 损坏用最后好版本修复，仅指纹变化时发 Synced，无变化不发消息因而不重建 UI。
    /// 接收端经阻塞线程桥接到异步订阅流。
    pub(super) fn subscription(&self) -> Subscription<Message> {
        let key = WatchKey {
            directory: self.directory.clone(),
            revision: self.revision.clone(),
        };
        Subscription::run_with(key, |key| {
            // 先克隆为 owned，异步流据此满足 'static，不借用闭包入参。
            let directory = key.directory.clone();
            let revision = key.revision.clone();
            iced::stream::channel(1, async move |mut output| {
                use iced::futures::SinkExt;

                // 停止标志归本订阅流独有，流结束（Drop）置位令监视线程及时退出。
                let stop = Arc::new(AtomicBool::new(false));
                struct StopOnDrop(Arc<AtomicBool>);
                impl Drop for StopOnDrop {
                    fn drop(&mut self) {
                        self.0.store(true, Ordering::Relaxed);
                    }
                }
                let _stop = StopOnDrop(stop.clone());
                let thread_stop = stop.clone();

                // 监视线程经 blocking_send 直接投递到异步通道；接收端关闭即退出监视。
                let (sender, mut receiver) = tokio::sync::mpsc::channel::<Message>(1);
                std::thread::spawn(move || {
                    let mut previous: BTreeMap<&'static str, (PathBuf, String, DeviceProfiles)> =
                        BTreeMap::new();
                    let mut previous_settings: Option<Settings> = None;
                    crate::settings::catalog::watch_directory(
                        &directory,
                        move || thread_stop.load(Ordering::Relaxed),
                        || {
                            // 读盘前读基线代际给本轮 Synced 打标：读盘后若发生配置操作
                            // （发起/完成各递增代际），晚到的本轮快照即过期，须丢弃。
                            let rev = revision.load(Ordering::Relaxed);
                            let started = Instant::now();
                            // 事件触发才读盘：合法新设置以磁盘为准，损坏由 reload_at 修复；
                            // 读取失败保留上次基线等待下一轮。此处刻意静默：settings 读错误由
                            // settings::catalog::watch 的 report_reload_error 统一投递 messages，
                            // 避免双弹窗。契约护栏见 catalog_test 的读错误上报断言——若那条监视
                            // 被移除或改静默，必须在此补报错，否则错误会无声丢失。
                            let Ok(settings) =
                                Settings::reload_at(&directory.join("settings.yaml"))
                            else {
                                return WatchRefresh::Retry;
                            };
                            // 全局设置（语言/主题/仓库/恢复映射）变化通知设置页应用；
                            // 设备索引与配置原文变化走下方各型号指纹同步。
                            if previous_settings.as_ref().is_some_and(|previous| {
                                previous.language != settings.language
                                    || previous.theme != settings.theme
                                    || previous.repositories != settings.repositories
                                    || previous.restore_mapping != settings.restore_mapping
                                    || previous.debug != settings.debug
                            }) && sender
                                .blocking_send(Message::SettingsChanged(Box::new(settings.clone())))
                                .is_err()
                            {
                                return WatchRefresh::Stop;
                            }
                            previous_settings = Some(settings);
                            let mut retry = false;
                            for &device in models::DEVICES {
                                let last_good = previous
                                    .get(device.id)
                                    .map(|(path, text, _)| (path.as_path(), text.as_str()));
                                // 损坏由 read_or_restore 用最后好版本修复后重读；读取失败
                                // 跳过本设备。此处刻意静默：profile 读错误由 settings::catalog::watch
                                // 的 report_reload_error 统一投递 messages，避免双弹窗。契约护栏见
                                // catalog_test 的读错误上报断言——那条监视改静默时必须在此补报错。
                                if let Ok(snapshot) =
                                    Snapshot::read_or_restore(&directory, device, last_good)
                                {
                                    let fingerprint = snapshot.fingerprint();
                                    if previous.get(device.id) != Some(&fingerprint) {
                                        previous.insert(device.id, fingerprint);
                                        if sender
                                            .blocking_send(Message::Synced(
                                                device.id,
                                                rev,
                                                started,
                                                Box::new(snapshot),
                                            ))
                                            .is_err()
                                        {
                                            return WatchRefresh::Stop;
                                        }
                                    }
                                } else {
                                    retry = true;
                                }
                            }
                            if retry {
                                WatchRefresh::Retry
                            } else {
                                WatchRefresh::Ready
                            }
                        },
                    );
                });
                while let Some(message) = receiver.recv().await {
                    let _ = output.send(message).await;
                }
            })
        })
    }

    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Select(id) => {
                if self.snapshots.contains_key(id) || !self.loading.insert(id) {
                    return Task::none();
                }
                let Some(device) = models::find(id) else {
                    self.loading.remove(id);
                    return Task::none();
                };
                let directory = self.directory.clone();
                let revision = self.revision.load(Ordering::Relaxed);
                return Task::perform(
                    async move {
                        Snapshot::read(&directory, device)
                            .map(Box::new)
                            .map_err(|error| error.to_string())
                    },
                    move |result| Message::Loaded(id, revision, result),
                );
            }
            Message::Loaded(id, revision, result) => {
                // Synced 可能已先送达更新基线并取消加载，过期 Loaded 不得覆盖较新快照。
                if !self.loading.remove(id) {
                    return Task::none();
                }
                if self.busy || revision != self.revision.load(Ordering::Relaxed) {
                    self.pending.insert(id);
                    return self.flush_pending();
                }
                match result {
                    Ok(snapshot) => {
                        self.snapshots.insert(id, *snapshot);
                        self.retry_delay = Duration::from_secs(1);
                    }
                    Err(error) if self.selected == Some(id) => {
                        crate::messages::error(crate::messages::Category::Mapping, error);
                        // 瞬时读失败（独占锁定/同步盘等）退避重试：即便没有目录事件也能
                        // 恢复，避免永久卡在加载中；间隔指数增长封顶，持续损坏不再每秒空转。
                        let delay = self.retry_delay;
                        self.retry_delay = (self.retry_delay * 2).min(Duration::from_secs(30));
                        return Task::perform(
                            async move {
                                tokio::time::sleep(delay).await;
                            },
                            move |_| Message::Select(id),
                        );
                    }
                    Err(_) => {}
                }
            }
            Message::Synced(id, revision, started, snapshot) => {
                // busy 期间基线以即将到达的 Written 为权威，此刻不应用；但监视线程已推进
                // 指纹不会重发，故记入 pending，操作完成后重读补同步，避免外部修改丢失。
                // 先于代际判断：重读结果在途时若又发起新操作，同样记 pending 待下次完成补同步。
                if self.busy {
                    self.pending.insert(id);
                    return Task::none();
                }
                // 代际落后说明快照读盘早于最近一次操作发起/完成，属过期快照，不得应用
                // 回退基线。但不能一丢了之：pending 可能已被取空、监视指纹已推进不再重发，
                // 若只丢弃则外部修改无自愈地丢失。此刻非 busy，记入 pending 并立即重读补同步。
                if revision < self.revision.load(Ordering::Relaxed)
                    || self.synced_at.get(id).is_some_and(|last| started < *last)
                {
                    self.pending.insert(id);
                    return self.flush_pending();
                }
                // 外部修改刷新内存基线；草稿是否覆盖由 main_page 的 sync_baseline 协调。
                // 取消该设备尚在途的首载，避免随后到达的旧 Loaded 覆盖此更新基线。
                self.loading.remove(id);
                self.synced_at.insert(id, started);
                self.retry_delay = Duration::from_secs(1);
                let snapshot = *snapshot;
                // 正在重命名的目标若已不存在，关闭编辑器（迁自 Page 的加载逻辑）。
                if self.selected == Some(id)
                    && let Some(edit) = &self.profile_edit
                    && let Some(original) = &edit.original
                    && !snapshot.settings.devices[snapshot.device.id]
                        .profiles
                        .contains(original)
                {
                    self.profile_edit = None;
                }
                self.snapshots.insert(id, snapshot);
            }
            Message::RetrySync(id, delay) => {
                if self.busy {
                    self.pending.insert(id);
                } else {
                    return self.read_pending(id, delay);
                }
            }
            Message::Written(result) => {
                self.busy = false;
                // 完成再递增代际：读盘早于本次写盘、送达却晚于 Written 的过期 Synced
                // 据此丢弃，不得把基线回退到写盘前（失败回滚后的中间态同样丢弃）。
                self.revision.fetch_add(1, Ordering::Relaxed);
                match result {
                    Ok(saved) => {
                        // 草稿同步由 main_page 调 sync_baseline 完成，这里只更新基线。
                        self.snapshots.insert(saved.device.id, *saved);
                        self.profile_edit = None;
                    }
                    Err(error) => {
                        crate::messages::error(crate::messages::Category::Mapping, error);
                    }
                }
                return self.flush_pending();
            }
            Message::Exported(result) => {
                self.busy = false;
                if let Err(error) = result {
                    crate::messages::error(crate::messages::Category::Mapping, error);
                }
                return self.flush_pending();
            }
            Message::Imported(result) => {
                self.busy = false;
                match result {
                    Ok(Some(saved)) => return self.update(Message::Written(Ok(saved))),
                    Ok(None) => {}
                    Err(error) => {
                        crate::messages::error(crate::messages::Category::Mapping, error);
                    }
                }
                return self.flush_pending();
            }
            _ if self.busy => {}
            Message::Activate(name) => {
                let Some((_, saved)) = self.selected_snapshot() else {
                    return Task::none();
                };
                let saved = saved.clone();
                if name == saved.settings.devices[saved.device.id].active {
                    return Task::none();
                }
                self.begin_operation();
                let directory = self.directory.clone();
                return Task::perform(
                    async move {
                        saved
                            .activate(&directory, &name)
                            .map(Box::new)
                            .map_err(|error| error.to_string())
                    },
                    Message::Written,
                );
            }
            Message::ProfileAction(name, action) if self.profile_edit.is_none() => {
                let Some((_, saved)) = self.selected_snapshot() else {
                    return Task::none();
                };
                let saved = saved.clone();
                if !saved.settings.devices[saved.device.id]
                    .profiles
                    .contains(&name)
                {
                    return Task::none();
                }
                if matches!(action, profile_menu::Action::Rename) {
                    if !is_default(&name) {
                        self.profile_edit = Some(ProfileNameEdit {
                            name: profile_name(&name).to_owned(),
                            original: Some(name),
                        });
                        return iced::widget::operation::focus("profile-name-editor")
                            .chain(iced::widget::operation::select_all("profile-name-editor"));
                    }
                    return Task::none();
                }
                self.begin_operation();
                let directory = self.directory.clone();
                if matches!(action, profile_menu::Action::Export) {
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                let Some(path) = profile_menu::export_path(&name)? else {
                                    return Ok(None);
                                };
                                saved.export(&directory, &name, &path)?;
                                Ok(Some(()))
                            })
                            .await
                            .map_err(|error| error.to_string())?
                            .map_err(|error: std::io::Error| error.to_string())
                        },
                        Message::Exported,
                    );
                }
                return Task::perform(
                    async move {
                        match action {
                            profile_menu::Action::Copy => saved.copy(&directory, &name),
                            profile_menu::Action::Reset => saved.reset(&directory, &name),
                            profile_menu::Action::Delete => saved.delete(&directory, &name),
                            profile_menu::Action::Rename | profile_menu::Action::Export => {
                                unreachable!()
                            }
                        }
                        .map(Box::new)
                        .map_err(|error| error.to_string())
                    },
                    Message::Written,
                );
            }
            Message::NewProfile if self.profile_edit.is_none() => {
                self.profile_edit = Some(ProfileNameEdit {
                    original: None,
                    name: String::new(),
                });
                return iced::widget::operation::focus("profile-name-editor");
            }
            Message::ImportProfile if self.profile_edit.is_none() => {
                let Some((_, saved)) = self.selected_snapshot() else {
                    return Task::none();
                };
                let saved = saved.clone();
                self.begin_operation();
                let directory = self.directory.clone();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let Some(path) = profile_menu::import_path()? else {
                                return Ok(None);
                            };
                            saved
                                .import(&directory, &path)
                                .map(|snapshot| Some(Box::new(snapshot)))
                        })
                        .await
                        .map_err(|error| error.to_string())?
                        .map_err(|error: std::io::Error| error.to_string())
                    },
                    Message::Imported,
                );
            }
            Message::ProfileName(name) if self.profile_edit.is_some() => {
                self.profile_edit.as_mut().unwrap().name = name;
            }
            Message::CancelProfile => self.profile_edit = None,
            Message::SubmitProfileName => {
                let Some(edit) = self
                    .profile_edit
                    .clone()
                    .filter(|edit| !edit.name.trim().is_empty())
                else {
                    return Task::none();
                };
                let Some((_, saved)) = self.selected_snapshot() else {
                    return Task::none();
                };
                let saved = saved.clone();
                self.begin_operation();
                let directory = self.directory.clone();
                return Task::perform(
                    async move {
                        match edit.original {
                            Some(original) => saved.rename(&directory, &original, &edit.name),
                            None => saved.create(&directory, &edit.name),
                        }
                        .map(Box::new)
                        .map_err(|error| error.to_string())
                    },
                    Message::Written,
                );
            }
            _ => {}
        }
        Task::none()
    }

    /// 选中设备并加载其基线；已加载或正在加载则不重复读盘。
    pub(super) fn select(
        &mut self,
        device: Option<&'static models::DeviceDefinition>,
    ) -> Task<Message> {
        let selected = device.map(|device| device.id);
        if self.selected != selected {
            self.selected = selected;
            self.retry_delay = Duration::from_secs(1);
            // 名称编辑归属旧设备，切换设备即取消，避免提交到错误设备或残留禁用态。
            self.profile_edit = None;
        }
        match device {
            Some(device) => Task::done(Message::Select(device.id)),
            None => Task::none(),
        }
    }

    pub(super) fn snapshot(&self, device: &str) -> Option<&Snapshot> {
        self.snapshots.get(device)
    }

    pub(super) fn directory(&self) -> &std::path::Path {
        &self.directory
    }

    /// 配置列表视图。enabled 由 main_page 综合 busy/dirty/profile_edit 计算传入；
    /// dirty 单独传入用于脏草稿提示，编辑器交互另需排除 busy。
    pub(super) fn profiles(
        &self,
        device: &str,
        enabled: bool,
        dirty: bool,
    ) -> Element<'_, Message> {
        let Some(snapshot) = self.snapshots.get(device) else {
            // 无快照（首载在途/失败）不内联报错，错误经 messages 原生弹窗投递。
            return Space::new().into();
        };
        let catalog = &snapshot.settings.devices[snapshot.device.id];
        let editable = enabled || (self.profile_edit.is_some() && !self.busy);
        let add = profile_menu::add(enabled);
        let mut content = column![
            row![
                caption(i18n!(profile_list_title)),
                Space::new().width(Fill),
                add
            ]
            .align_y(iced::Center),
        ]
        .spacing(14)
        .width(Fill);
        let entries = catalog.profiles.iter().map(|name| {
            if let Some(edit) = &self.profile_edit
                && edit.original.as_ref() == Some(name)
            {
                return profile_menu::editor(&edit.name, editable, self.busy);
            }
            let active = name == &catalog.active;
            let entry = controls::button(
                row![
                    profile_icon(active),
                    label(profile_name(name))
                        .color(if active {
                            theme::text_primary()
                        } else {
                            theme::text()
                        })
                        .width(Fill),
                ]
                .spacing(8)
                .align_y(iced::Center),
                controls::ButtonTone::Text,
            )
            .width(Fill)
            .on_press_maybe((enabled && !active).then(|| Message::Activate(name.clone())));
            row![
                entry,
                profile_menu::view(name, enabled, catalog.profiles.len() > 1)
            ]
            .spacing(8)
            .align_y(iced::Center)
            .into()
        });
        content = content.push(column(entries).spacing(14));
        if let Some(edit) = &self.profile_edit
            && edit.original.is_none()
        {
            content = content.push(profile_menu::editor(&edit.name, editable, self.busy));
        }
        // 有未保存草稿时提示先保存或撤销（迁自原映射页 profiles 的 dirty 提示）。
        if dirty {
            content = content.push(caption(i18n!(profile_actions_hint)));
        }
        content.into()
    }

    pub(super) fn selected(&self) -> Option<&'static str> {
        self.selected
    }

    pub(super) fn busy(&self) -> bool {
        self.busy
    }

    fn begin_operation(&mut self) {
        self.busy = true;
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn begin_mapping_save(&mut self, id: &'static str) {
        self.begin_operation();
        // 写入通知可能与外部编辑合并，完成后总是核对该型号的最终磁盘状态。
        self.pending.insert(id);
    }

    /// 当前基线代际，供跨模块测试构造与监视线程同代际的 Synced。
    #[cfg(test)]
    pub(super) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    pub(super) fn profile_edit_active(&self) -> bool {
        self.profile_edit.is_some()
    }

    /// busy 结束后补同步 pending 设备：重新读盘（读操作完成后的磁盘，天然含 busy 期间
    /// 的外部修改），以当前代际投递 Synced 走正常基线刷新。
    fn flush_pending(&mut self) -> Task<Message> {
        if self.busy {
            return Task::none();
        }
        Task::batch(
            std::mem::take(&mut self.pending)
                .into_iter()
                .map(|id| self.read_pending(id, Duration::ZERO)),
        )
    }

    fn read_pending(&self, id: &'static str, delay: Duration) -> Task<Message> {
        let Some(device) = models::find(id) else {
            return Task::none();
        };
        let directory = self.directory.clone();
        let revision = self.revision.clone();
        Task::perform(
            async move {
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                let revision = revision.load(Ordering::Relaxed);
                let started = Instant::now();
                let snapshot = tokio::task::spawn_blocking(move || {
                    Settings::reload_at(&directory.join("settings.yaml"))?;
                    Snapshot::read(&directory, device)
                })
                .await
                .map_err(std::io::Error::other)
                .and_then(|result| result);
                (revision, started, snapshot)
            },
            move |(revision, started, snapshot)| match snapshot {
                Ok(snapshot) => Message::Synced(id, revision, started, Box::new(snapshot)),
                Err(error) => {
                    if delay.is_zero() {
                        crate::messages::error(
                            crate::messages::Category::Mapping,
                            error.to_string(),
                        );
                    }
                    let delay = (delay * 2).clamp(Duration::from_secs(1), Duration::from_secs(30));
                    Message::RetrySync(id, delay)
                }
            },
        )
    }

    fn selected_snapshot(&self) -> Option<(&'static str, &Snapshot)> {
        let id = self.selected?;
        Some((id, self.snapshots.get(id)?))
    }
}

pub(super) fn check_icon(size: u32, color: iced::Color) -> controls::Graphic {
    controls::operation_icon(action::CHECK, size, color)
}

/// 默认配置名判定统一忽略大小写（Windows 文件名不区分大小写）。
pub(super) fn is_default(name: &str) -> bool {
    name.eq_ignore_ascii_case("default.yaml")
}

pub(super) fn profile_name(filename: &str) -> &str {
    if is_default(filename) {
        i18n!(profile_default)
    } else {
        filename.strip_suffix(".yaml").unwrap_or(filename)
    }
}

pub(super) fn profile_icon(active: bool) -> controls::Graphic {
    let (icon, color) = if active {
        (status::CIRCLE_DOT, theme::curve())
    } else {
        (navigation::FILE, theme::axis())
    };
    controls::operation_icon(icon, 14, color)
}

#[cfg(test)]
#[path = "../../../tests/src/ui/catalog/mod_test.rs"]
mod tests;
