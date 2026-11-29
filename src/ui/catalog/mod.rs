//! 共享配置目录：持各设备 Snapshot 内存基线，独立于页面生命周期。
//! 配置列表视图与配置操作迁自 button_mapping::Page，语义保持一致；
//! 草稿脏守卫由 main_page 协调，本模块只守 busy 与 profile_edit。

use super::Operation;
use crate::i18n::message;
use crate::settings::file::Background;
mod profile_menu;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use iced::Element;
use iced::Fill;
use iced::Subscription;
use iced::Task;
use iced::widget::Space;
use iced::widget::column;
use iced::widget::row;

use crate::assets::action;
use crate::assets::navigation;
use crate::assets::status;
use crate::mapping::gamepad::device::models;
use crate::messages::Category;
use crate::settings::Settings;
use crate::settings::catalog::CatalogFeed;
use crate::settings::catalog::Observations;
use crate::settings::catalog::Snapshot;
use crate::settings::is_default_profile;
use crate::ui::controls;
use crate::ui::next_retry_delay;
use crate::ui::theme::Palette;
use controls::caption;
use controls::label;

#[derive(Clone)]
pub(super) struct Catalog {
    directory: PathBuf,
    selected: Option<&'static str>,
    snapshots: BTreeMap<&'static str, Arc<Snapshot>>,
    observations: tokio::sync::watch::Receiver<Observations>,
    /// busy 期间到达的 Synced 不丢弃而是记入此集合：监视线程已推进指纹不会重发，
    /// 操作完成后对这些设备重新读盘补同步，避免文件对话框等长 busy 窗口丢失外部修改。
    pending: BTreeSet<&'static str>,
    synced_at: BTreeMap<&'static str, Instant>,
    profile_edit: Option<ProfileNameEdit>,
    operation: Operation<OperationKind>,
    /// 基线代际，与监视线程共享：配置操作发起与完成（Written）各递增一次。
    /// 监视读盘前读取并给 Synced 打标，过期/在途快照据此丢弃，不回退较新基线。
    revision: Arc<AtomicU64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OperationKind {
    Activate,
    Edit,
    Reorder,
}

#[derive(Clone)]
struct ProfileNameEdit {
    original: Option<String>,
    name: String,
}

struct WatchKey {
    observations: tokio::sync::watch::Receiver<Observations>,
    revision: Arc<AtomicU64>,
}

impl std::hash::Hash for WatchKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.revision).hash(state);
    }
}

#[derive(Debug, Clone)]
pub(super) enum Message {
    /// 监视同步快照，携带读盘前读到的基线代际；代际落后即丢弃，busy 时记入 pending
    /// 待操作完成后重读补同步（不丢外部修改）。
    Synced(&'static str, u64, Instant, Arc<Snapshot>),
    RetrySync(&'static str, Duration),
    Activate(String),
    MoveProfile(&'static str, String, String),
    ProfileAction(String, profile_menu::Action),
    NewProfile,
    ImportProfile,
    ProfileName(String),
    CancelProfile,
    SubmitProfileName,
    Written(Result<Box<Snapshot>, String>),
    Exported,
    Imported(Result<Option<Box<Snapshot>>, String>),
}

#[derive(Debug, Clone)]
pub(super) enum Observed {
    Profile(Message),
    Settings(Arc<Settings>),
}

impl Catalog {
    pub(super) fn new(directory: PathBuf, feed: CatalogFeed) -> Self {
        Self {
            directory,
            selected: None,
            snapshots: BTreeMap::new(),
            observations: feed.updates,
            pending: BTreeSet::new(),
            synced_at: BTreeMap::new(),
            profile_edit: None,
            operation: Operation::default(),
            revision: feed.revision,
        }
    }

    #[cfg(test)]
    pub(super) fn new_test(directory: PathBuf) -> Self {
        Self::new(directory, CatalogFeed::channel().1)
    }

    /// 设备与界面共用设置侧的目录监视结果，订阅建立时先接收最新基线。
    pub(super) fn subscription(&self) -> Subscription<Observed> {
        let key = WatchKey {
            observations: self.observations.clone(),
            revision: self.revision.clone(),
        };
        Subscription::run_with(key, |key| {
            let mut receiver = key.observations.clone();
            iced::stream::channel(1, async move |mut output| {
                use iced::futures::SinkExt;

                let mut previous = Observations::default();
                loop {
                    let next = receiver.borrow_and_update().clone();
                    if let Some(settings) = &next.settings
                        && previous
                            .settings
                            .as_ref()
                            .is_none_or(|old| !Arc::ptr_eq(old, settings))
                        && output
                            .send(Observed::Settings(settings.clone()))
                            .await
                            .is_err()
                    {
                        return;
                    }
                    for (&id, observed) in &next.profiles {
                        if previous
                            .profiles
                            .get(id)
                            .is_none_or(|old| !Arc::ptr_eq(&old.snapshot, &observed.snapshot))
                            && output
                                .send(Observed::Profile(Message::Synced(
                                    id,
                                    observed.revision,
                                    observed.started,
                                    observed.snapshot.clone(),
                                )))
                                .await
                                .is_err()
                        {
                            return;
                        }
                    }
                    previous = next;
                    if receiver.changed().await.is_err() {
                        return;
                    }
                }
            })
        })
    }

    #[cfg(test)]
    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        self.apply(message, false, |_, _| {})
    }

    pub(super) fn apply(
        &mut self,
        message: Message,
        draft_dirty: bool,
        mut changed: impl FnMut(Option<&Snapshot>, &Snapshot),
    ) -> Task<Message> {
        match message {
            Message::Synced(id, revision, started, snapshot) => {
                // busy 期间基线以即将到达的 Written 为权威，此刻不应用；但监视线程已推进
                // 指纹不会重发，故记入 pending，操作完成后重读补同步，避免外部修改丢失。
                // 先于代际判断：重读结果在途时若又发起新操作，同样记 pending 待下次完成补同步。
                if self.busy() {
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
                self.synced_at.insert(id, started);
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
                self.replace_snapshot(snapshot, &mut changed);
            }
            Message::RetrySync(id, delay) => {
                if self.busy() {
                    self.pending.insert(id);
                } else {
                    return self.read_pending(id, delay);
                }
            }
            Message::Written(result) => {
                self.operation.finish();
                // 完成再递增代际：读盘早于本次写盘、送达却晚于 Written 的过期 Synced
                // 据此丢弃，不得把基线回退到写盘前（失败回滚后的中间态同样丢弃）。
                self.revision.fetch_add(1, Ordering::Relaxed);
                if let Ok(saved) = result {
                    // 草稿同步由 main_page 调 sync_baseline 完成，这里只更新基线。
                    self.replace_snapshot(Arc::from(saved), &mut changed);
                    self.profile_edit = None;
                }
                return self.flush_pending();
            }
            Message::Imported(Ok(Some(saved))) => {
                return self.apply(Message::Written(Ok(saved)), draft_dirty, changed);
            }
            Message::Exported | Message::Imported(_) => {
                self.operation.finish();
                return self.flush_pending();
            }
            _ if self.busy() => {}
            Message::Activate(name) if !draft_dirty => {
                let Some((_, saved)) = self.selected_snapshot() else {
                    return Task::none();
                };
                let saved = saved.clone();
                if name == saved.settings.devices[saved.device.id].active {
                    return Task::none();
                }
                return self.operation(
                    OperationKind::Activate,
                    None,
                    move |directory| saved.activate(&directory, &name).map(Box::new),
                    Message::Written,
                );
            }
            Message::MoveProfile(id, source, target)
                if !draft_dirty && self.profile_edit.is_none() =>
            {
                let Some((_, saved)) = self.selected_snapshot().filter(|(device, _)| *device == id)
                else {
                    return Task::none();
                };
                let saved = saved.clone();
                return self.operation(
                    OperationKind::Reorder,
                    Some(id),
                    move |directory| {
                        saved
                            .move_profile(&directory, &source, &target)
                            .map(Box::new)
                    },
                    Message::Written,
                );
            }
            Message::ProfileAction(name, action) if !draft_dirty && self.profile_edit.is_none() => {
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
                    if !is_default_profile(&name) {
                        self.profile_edit = Some(ProfileNameEdit {
                            name: profile_name(&name).to_owned(),
                            original: Some(name),
                        });
                        return iced::widget::operation::focus("profile-name-editor")
                            .chain(iced::widget::operation::select_all("profile-name-editor"));
                    }
                    return Task::none();
                }
                if matches!(action, profile_menu::Action::Export) {
                    return self.operation(
                        OperationKind::Edit,
                        None,
                        move |directory| {
                            if let Some(path) = profile_menu::export_path(&name)? {
                                saved.export(&directory, &name, &path)?;
                            }
                            Ok(())
                        },
                        |_| Message::Exported,
                    );
                }
                return self.operation(
                    OperationKind::Edit,
                    None,
                    move |directory| {
                        match action {
                            profile_menu::Action::Copy => saved.copy(&directory, &name),
                            profile_menu::Action::Reset => saved.reset(&directory, &name),
                            profile_menu::Action::Delete => saved.delete(&directory, &name),
                            profile_menu::Action::Rename | profile_menu::Action::Export => {
                                unreachable!()
                            }
                        }
                        .map(Box::new)
                    },
                    Message::Written,
                );
            }
            Message::NewProfile if !draft_dirty && self.profile_edit.is_none() => {
                self.profile_edit = Some(ProfileNameEdit {
                    original: None,
                    name: String::new(),
                });
                return iced::widget::operation::focus("profile-name-editor");
            }
            Message::ImportProfile if !draft_dirty && self.profile_edit.is_none() => {
                let Some((_, saved)) = self.selected_snapshot() else {
                    return Task::none();
                };
                let saved = saved.clone();
                return self.operation(
                    OperationKind::Edit,
                    None,
                    move |directory| {
                        let Some(path) = profile_menu::import_path()? else {
                            return Ok(None);
                        };
                        saved
                            .import(&directory, &path)
                            .map(|snapshot| Some(Box::new(snapshot)))
                    },
                    Message::Imported,
                );
            }
            Message::ProfileName(name) if self.profile_edit.is_some() => {
                self.profile_edit.as_mut().unwrap().name = name;
            }
            Message::CancelProfile => self.profile_edit = None,
            Message::SubmitProfileName if !draft_dirty => {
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
                return self.operation(
                    OperationKind::Edit,
                    None,
                    move |directory| {
                        match edit.original {
                            Some(original) => saved.rename(&directory, &original, &edit.name),
                            None => saved.create(&directory, &edit.name),
                        }
                        .map(Box::new)
                    },
                    Message::Written,
                );
            }
            _ => {}
        }
        Task::none()
    }

    fn replace_snapshot(
        &mut self,
        snapshot: Arc<Snapshot>,
        changed: &mut impl FnMut(Option<&Snapshot>, &Snapshot),
    ) {
        let id = snapshot.device.id;
        let old = self.snapshots.insert(id, snapshot.clone());
        // 已写入的配置也会被监视器看到，等价的基线无需再推动草稿同步。
        // 保存会校验型号目录索引，即使仍激活同一份映射，也要同步新索引。
        if old.as_ref().is_none_or(|old| {
            old.path != snapshot.path
                || old.profile != snapshot.profile
                || old.settings.devices.get(id) != snapshot.settings.devices.get(id)
        }) {
            changed(old.as_deref(), &snapshot);
        }
    }

    /// 选中设备并加载其基线；已加载或正在加载则不重复读盘。
    pub(super) fn select(
        &mut self,
        device: Option<&'static models::DeviceDefinition>,
    ) -> Task<Message> {
        let selected = device.map(|device| device.id);
        if self.selected != selected {
            self.selected = selected;
            // 名称编辑归属旧设备，切换设备即取消，避免提交到错误设备或残留禁用态。
            self.profile_edit = None;
        }
        Task::none()
    }

    pub(super) fn snapshot(&self, device: &str) -> Option<&Snapshot> {
        self.snapshots.get(device).map(Arc::as_ref)
    }

    /// 配置列表视图。enabled 由 main_page 综合 busy/dirty/profile_edit 计算传入；
    /// dirty 单独传入用于脏草稿提示，编辑器交互另需排除 busy。
    pub(super) fn profiles(
        &self,
        palette: Palette,
        device: &str,
        enabled: bool,
        dirty: bool,
    ) -> Element<'_, Message> {
        let Some(snapshot) = self.snapshots.get(device) else {
            // 无快照（首载在途/失败）不内联报错，错误经 messages 原生弹窗投递。
            return Space::new().into();
        };
        let catalog = &snapshot.settings.devices[snapshot.device.id];
        let device = snapshot.device.id;
        let pinned = usize::from(
            catalog
                .profiles
                .first()
                .is_some_and(|name| is_default_profile(name)),
        );
        let reordering = self.operation.active() == Some(&OperationKind::Reorder);
        let enabled = enabled && !reordering;
        let editable = enabled || (self.profile_edit.is_some() && !self.controls_busy());
        let add = profile_menu::add(palette, enabled);
        let mut content = column![
            row![
                caption(palette, message::profile_list_title()),
                Space::new().width(Fill),
                add
            ]
            .align_y(iced::Center),
        ]
        .spacing(14)
        .width(Fill);
        let entries = catalog.profiles.iter().map(|name| {
            let key = (device, name.clone());
            if let Some(edit) = &self.profile_edit
                && edit.original.as_ref() == Some(name)
            {
                return (
                    key,
                    profile_menu::editor(palette, &edit.name, editable, self.controls_busy()),
                );
            }
            let active = name == &catalog.active;
            let entry = controls::button(
                palette,
                row![
                    profile_icon(palette, active),
                    label(palette, profile_name(name))
                        .color(if active {
                            palette.text_primary
                        } else {
                            palette.text
                        })
                        .width(Fill),
                ]
                .spacing(8)
                .align_y(iced::Center),
                controls::ButtonTone::Text,
            )
            .width(Fill)
            .on_press_maybe((enabled && !active).then(|| Message::Activate(name.clone())));
            let item = row![
                entry,
                profile_menu::view(palette, name, enabled, catalog.profiles.len() > 1)
            ]
            .spacing(8)
            .align_y(iced::Center);
            (key, item.into())
        });
        let drag = if reordering {
            controls::ReorderDrag::Saving
        } else if enabled && !self.busy() && catalog.profiles.len() > pinned + 1 {
            controls::ReorderDrag::Enabled {
                pinned,
                on_drop: |(device, source): &(&'static str, String), (_, target)| {
                    Message::MoveProfile(device, source.clone(), target.clone())
                },
            }
        } else {
            controls::ReorderDrag::Disabled
        };
        content = content.push(controls::reorder_column(entries, 14.0, drag));
        if let Some(edit) = &self.profile_edit
            && edit.original.is_none()
        {
            content = content.push(profile_menu::editor(
                palette,
                &edit.name,
                editable,
                self.controls_busy(),
            ));
        }
        // 有未保存草稿时提示先保存或撤销（迁自原映射页 profiles 的 dirty 提示）。
        if dirty {
            content = content.push(caption(palette, message::profile_actions_hint()));
        }
        content.into()
    }

    pub(super) fn selected(&self) -> Option<&'static str> {
        self.selected
    }

    pub(super) fn busy(&self) -> bool {
        self.operation.running()
    }

    /// 激活期间继续显示并保留旧配置的控件，输入消息仍由操作门控拦截。
    pub(super) fn controls_busy(&self) -> bool {
        self.operation.active() == Some(&OperationKind::Edit)
    }

    /// 排序只占用写入槽位，仍可编辑映射草稿。
    pub(super) fn mapping_busy(&self) -> bool {
        matches!(
            self.operation.active(),
            Some(OperationKind::Activate | OperationKind::Edit)
        )
    }

    pub(super) fn operation<T: Send + 'static, M: Send + 'static>(
        &mut self,
        kind: OperationKind,
        reconcile: Option<&'static str>,
        work: impl FnOnce(PathBuf) -> std::io::Result<T> + Send + 'static,
        done: impl FnOnce(Result<T, String>) -> M + Send + 'static,
    ) -> Task<M> {
        self.operation.run(kind, || {
            self.revision.fetch_add(1, Ordering::Relaxed);
            // 保存映射的写入通知可能与外部编辑合并，完成后核对该型号的最终磁盘状态。
            self.pending.extend(reconcile);
            let directory = self.directory.clone();
            super::background_task(
                Background::Save(Category::Mapping),
                move |_| work(directory),
                done,
            )
        })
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
        if self.busy() {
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
        crate::ui::background_task(
            Background::Refresh(delay),
            move |_| {
                let revision = revision.load(Ordering::Relaxed);
                let started = Instant::now();
                let snapshot = Snapshot::read(&directory, device)?;
                Ok((revision, started, Arc::new(snapshot)))
            },
            move |result| match result {
                Ok((revision, started, snapshot)) => {
                    Message::Synced(id, revision, started, snapshot)
                }
                Err(_) => Message::RetrySync(id, next_retry_delay(delay)),
            },
        )
    }

    fn selected_snapshot(&self) -> Option<(&'static str, &Snapshot)> {
        let id = self.selected?;
        Some((id, self.snapshot(id)?))
    }
}

pub(super) fn check_icon(size: u32, color: iced::Color) -> controls::Graphic {
    controls::operation_icon(action::CHECK, size, color)
}

pub(super) fn profile_name(filename: &str) -> &str {
    if is_default_profile(filename) {
        message::profile_default()
    } else {
        filename.strip_suffix(".yaml").unwrap_or(filename)
    }
}

pub(super) fn profile_icon(palette: Palette, active: bool) -> controls::Graphic {
    let (icon, color) = if active {
        (status::CIRCLE_DOT, palette.curve)
    } else {
        (navigation::FILE, palette.axis)
    };
    controls::operation_icon(icon, 14, color)
}

#[cfg(test)]
#[path = "../../../tests/src/ui/catalog/mod_test.rs"]
mod tests;
