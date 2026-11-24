//! 共享配置目录：持各设备 Snapshot 内存基线，独立于页面生命周期。
//! 配置列表视图与配置操作迁自 button_mapping::Page，语义保持一致；
//! 草稿脏守卫由 main_page 协调，本模块只守 busy 与 profile_edit。

mod profile_menu;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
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
    profile_edit: Option<ProfileNameEdit>,
    busy: bool,
    error: Option<String>,
    revision: u64,
    /// 首载失败重试的退避间隔，指数增长封顶，避免持续损坏时无限每秒空转重绘。
    retry_delay: Duration,
}

#[derive(Clone)]
struct ProfileNameEdit {
    original: Option<String>,
    name: String,
}

#[derive(Debug, Clone)]
pub(super) enum Message {
    Select(&'static str),
    Loaded(&'static str, u64, Result<Box<Snapshot>, String>),
    Synced(&'static str, Box<Snapshot>),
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
            profile_edit: None,
            busy: false,
            error: None,
            revision: 0,
            retry_delay: Duration::from_secs(1),
        }
    }

    /// 后台监视配置目录：纯事件驱动（先武装通知再刷新），reload_at 采纳磁盘设置、
    /// 损坏用最后好版本修复，仅指纹变化时发 Synced，无变化不发消息因而不重建 UI。
    /// 接收端经阻塞线程桥接到异步订阅流。
    pub(super) fn subscription(&self) -> Subscription<Message> {
        Subscription::run_with(self.directory.clone(), |directory| {
            // 先克隆为 owned，异步流据此满足 'static，不借用闭包入参。
            let directory = directory.clone();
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
                            // 事件触发才读盘：合法新设置以磁盘为准，损坏由 reload_at 修复；
                            // 读取失败保留上次基线，等待下一轮重试。
                            let Ok(settings) =
                                Settings::reload_at(&directory.join("settings.yaml"))
                            else {
                                return true;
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
                                // 损坏由 read_or_restore 用最后好版本修复后重读。
                                if let Ok(snapshot) =
                                    Snapshot::read_or_restore(&directory, device, last_good)
                                {
                                    let fingerprint = snapshot.fingerprint();
                                    if previous.get(device.id) != Some(&fingerprint) {
                                        previous.insert(device.id, fingerprint);
                                        if sender
                                            .blocking_send(Message::Synced(
                                                device.id,
                                                Box::new(snapshot),
                                            ))
                                            .is_err()
                                        {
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
                let revision = self.revision;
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
                if self.busy || revision != self.revision {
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
            Message::Synced(id, snapshot) => {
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
            Message::Written(result) => {
                self.busy = false;
                match result {
                    Ok(saved) => {
                        // 草稿同步由 main_page 调 sync_baseline 完成，这里只更新基线。
                        self.snapshots.insert(saved.device.id, *saved);
                        self.error = None;
                        self.profile_edit = None;
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            Message::Exported(result) => {
                self.busy = false;
                match result {
                    Ok(Some(())) => self.error = None,
                    Ok(None) => {}
                    Err(error) => self.error = Some(error),
                }
            }
            Message::Imported(result) => {
                self.busy = false;
                match result {
                    Ok(Some(saved)) => return self.update(Message::Written(Ok(saved))),
                    Ok(None) => {}
                    Err(error) => self.error = Some(error),
                }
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
                self.revision += 1;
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
                self.revision += 1;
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
                self.revision += 1;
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
                self.revision += 1;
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

    pub(super) fn profile_edit_active(&self) -> bool {
        self.profile_edit.is_some()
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
