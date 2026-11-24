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
    time::Duration,
};

use iced::widget::{Space, column, row};
use iced::{Element, Fill, Subscription, Task};

use crate::assets::{action, navigation, status};
use crate::mapping::gamepad::device::models;
use crate::settings::{DeviceProfiles, Settings, catalog::Snapshot};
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
    profile_edit: Option<ProfileNameEdit>,
    busy: bool,
    error: Option<String>,
    /// 最近一次由监视读错误（SyncError）设置的 error 原文；恢复清错时只清它，
    /// 不误清配置操作错误（回滚失败等须由用户主动操作或成功结果清除）。
    sync_error: Option<String>,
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
    Synced(&'static str, u64, Box<Snapshot>),
    /// 监视读盘失败/恢复：设备 id（None 为 settings 级）与错误（None 为恢复）。
    SyncError(Option<&'static str>, Option<String>),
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
            profile_edit: None,
            busy: false,
            error: None,
            sync_error: None,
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
                    // 读错误去重：仅状态变化（含恢复）时上报，避免持续故障刷屏。
                    let mut settings_error: Option<String> = None;
                    let mut device_errors: BTreeMap<&'static str, Option<String>> = BTreeMap::new();
                    let report = |previous: &mut Option<String>,
                                  error: Option<String>,
                                  device: Option<&'static str>|
                     -> bool {
                        if *previous == error {
                            return true;
                        }
                        *previous = error.clone();
                        sender
                            .blocking_send(Message::SyncError(device, error))
                            .is_ok()
                    };
                    crate::settings::catalog::watch_directory(
                        &directory,
                        move || thread_stop.load(Ordering::Relaxed),
                        || {
                            // 读盘前读基线代际给本轮 Synced 打标：读盘后若发生配置操作
                            // （发起/完成各递增代际），晚到的本轮快照即过期，须丢弃。
                            let rev = revision.load(Ordering::Relaxed);
                            // 事件触发才读盘：合法新设置以磁盘为准，损坏由 reload_at 修复；
                            // 读取失败上报错误并保留上次基线，等待下一轮重试。
                            let settings =
                                match Settings::reload_at(&directory.join("settings.yaml")) {
                                    Ok(settings) => {
                                        if !report(&mut settings_error, None, None) {
                                            return false;
                                        }
                                        settings
                                    }
                                    Err(error) => {
                                        if !report(
                                            &mut settings_error,
                                            Some(error.to_string()),
                                            None,
                                        ) {
                                            return false;
                                        }
                                        return true;
                                    }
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
                                return false;
                            }
                            previous_settings = Some(settings);
                            for &device in models::DEVICES {
                                let last_good = previous
                                    .get(device.id)
                                    .map(|(path, text, _)| (path.as_path(), text.as_str()));
                                // 损坏由 read_or_restore 用最后好版本修复后重读；读取失败
                                // （权限/共享冲突/路径被目录占据）上报错误，不再静默吞掉。
                                match Snapshot::read_or_restore(&directory, device, last_good) {
                                    Ok(snapshot) => {
                                        if !report(
                                            device_errors.entry(device.id).or_insert(None),
                                            None,
                                            Some(device.id),
                                        ) {
                                            return false;
                                        }
                                        let fingerprint = snapshot.fingerprint();
                                        if previous.get(device.id) != Some(&fingerprint) {
                                            previous.insert(device.id, fingerprint);
                                            if sender
                                                .blocking_send(Message::Synced(
                                                    device.id,
                                                    rev,
                                                    Box::new(snapshot),
                                                ))
                                                .is_err()
                                            {
                                                return false;
                                            }
                                        }
                                    }
                                    Err(error) => {
                                        if !report(
                                            device_errors.entry(device.id).or_insert(None),
                                            Some(error.to_string()),
                                            Some(device.id),
                                        ) {
                                            return false;
                                        }
                                    }
                                }
                            }
                            true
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
                    return Task::none();
                }
                match result {
                    Ok(snapshot) => {
                        self.snapshots.insert(id, *snapshot);
                        self.retry_delay = Duration::from_secs(1);
                        if self.selected == Some(id) {
                            self.error = None;
                        }
                    }
                    Err(error) if self.selected == Some(id) => {
                        self.error = Some(error);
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
            Message::Synced(id, revision, snapshot) => {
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
                if revision < self.revision.load(Ordering::Relaxed) {
                    self.pending.insert(id);
                    return self.flush_pending();
                }
                // 外部修改刷新内存基线；草稿是否覆盖由 main_page 的 sync_baseline 协调。
                // 取消该设备尚在途的首载，避免随后到达的旧 Loaded 覆盖此更新基线。
                self.loading.remove(id);
                self.retry_delay = Duration::from_secs(1);
                let had_snapshot = self.snapshots.contains_key(id);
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
                // 仅首载恢复（此前无快照）清错；已有基线时的操作错误（如回滚失败）
                // 不被外部事件清掉，须由用户主动操作或成功结果清除。
                if self.selected == Some(id) && !had_snapshot {
                    self.error = None;
                }
            }
            Message::SyncError(device, error) => {
                // 只处理影响当前选中设备的读错误（settings 级影响全部设备）；
                // 操作在途时不干扰，Written 会带回权威结果。
                if self.busy || !device.is_none_or(|id| self.selected == Some(id)) {
                    return Task::none();
                }
                match error {
                    Some(error) => {
                        self.sync_error = Some(error.clone());
                        self.error = Some(error);
                    }
                    // 恢复只清监视读错误本身；已被操作错误替换时不误清。
                    None => {
                        if self.error == self.sync_error {
                            self.error = None;
                        }
                        self.sync_error = None;
                    }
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
                        self.error = None;
                        self.profile_edit = None;
                    }
                    Err(error) => self.error = Some(error),
                }
                return self.flush_pending();
            }
            Message::Exported(result) => {
                self.busy = false;
                match result {
                    Ok(Some(())) => self.error = None,
                    Ok(None) => {}
                    Err(error) => self.error = Some(error),
                }
                return self.flush_pending();
            }
            Message::Imported(result) => {
                self.busy = false;
                match result {
                    Ok(Some(saved)) => return self.update(Message::Written(Ok(saved))),
                    Ok(None) => {}
                    Err(error) => self.error = Some(error),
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
                self.busy = true;
                self.revision.fetch_add(1, Ordering::Relaxed);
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
                self.busy = true;
                self.revision.fetch_add(1, Ordering::Relaxed);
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
                self.busy = true;
                self.revision.fetch_add(1, Ordering::Relaxed);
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
                self.busy = true;
                self.revision.fetch_add(1, Ordering::Relaxed);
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

    /// 选中设备并加载其基线；切换设备清空错误，已加载或正在加载则不重复读盘。
    pub(super) fn select(
        &mut self,
        device: Option<&'static models::DeviceDefinition>,
    ) -> Task<Message> {
        let selected = device.map(|device| device.id);
        if self.selected != selected {
            self.selected = selected;
            self.error = None;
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

    /// 当前错误（加载失败或配置操作失败），供主区在无快照时展示，避免误显加载中。
    pub(super) fn error(&self) -> Option<&str> {
        self.error.as_deref()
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
            // 首载失败（无快照）也要显示错误，避免隐藏失败原因且主区卡在加载中。
            if let Some(error) = &self.error {
                return caption(error).color(theme::warning()).into();
            }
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
        // 配置操作错误就近显示在列表处（迁自原映射主区的错误提示）。
        if let Some(error) = &self.error {
            content = content.push(caption(error).color(theme::warning()));
        }
        content.into()
    }

    pub(super) fn selected(&self) -> Option<&'static str> {
        self.selected
    }

    pub(super) fn busy(&self) -> bool {
        self.busy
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
    /// 的外部修改），以当前代际投递 Synced 走正常基线刷新；读失败转 SyncError。不重放
    /// busy 期间暂存的旧快照本身，避免把操作中间态/写盘前状态回退到已完成的操作结果上。
    fn flush_pending(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for id in std::mem::take(&mut self.pending) {
            let Some(device) = models::find(id) else {
                continue;
            };
            let directory = self.directory.clone();
            let revision = self.revision.load(Ordering::Relaxed);
            tasks.push(Task::perform(
                async move {
                    Snapshot::read(&directory, device)
                        .map(Box::new)
                        .map_err(|error| error.to_string())
                },
                move |result| match result {
                    Ok(snapshot) => Message::Synced(id, revision, snapshot),
                    Err(error) => Message::SyncError(Some(id), Some(error)),
                },
            ));
        }
        Task::batch(tasks)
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
