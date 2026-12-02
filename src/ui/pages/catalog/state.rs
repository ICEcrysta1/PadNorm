//! 共享配置目录的设备快照、选区与后台写入状态。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use iced_controls::runtime::Subscription;
use iced_controls::runtime::Task;
use padnorm_i18n::message;
use padnorm_message::Text;

use crate::files::background::Background;
use crate::files::catalog::Snapshot;
use crate::files::catalog::watch::CatalogFeed;
use crate::files::catalog::watch::Observations;
use crate::mapping::gamepad::device::models;
use crate::messages::Category;
use crate::settings::Settings;
use crate::settings::is_default_profile;
use crate::ui::dialog;
use crate::ui::task::Operation;
use crate::ui::task::background_task;
use crate::ui::task::next_retry_delay;

#[derive(Clone)]
pub(in crate::ui) struct Catalog {
    directory: PathBuf,
    selected: Option<&'static str>,
    snapshots: BTreeMap<&'static str, Arc<Snapshot>>,
    observations: tokio::sync::watch::Receiver<Observations>,
    /// busy 期间到达的 Synced 不丢弃而是记入此集合：监视线程已推进指纹不会重发，
    /// 操作完成后对这些设备重新读盘补同步，避免文件对话框等长 busy 窗口丢失外部修改。
    pending: BTreeSet<&'static str>,
    synced_at: BTreeMap<&'static str, Instant>,
    pub(super) profile_edit: Option<ProfileNameEdit>,
    pub(super) operation: Operation<OperationKind>,
    /// 基线代际，与监视线程共享：配置操作发起与完成（Written）各递增一次。
    /// 监视读盘前读取并给 Synced 打标，过期/在途快照据此丢弃，不回退较新基线。
    revision: Arc<AtomicU64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum OperationKind {
    Activate,
    Edit,
    Reorder,
}

#[derive(Clone)]
pub(super) struct ProfileNameEdit {
    pub(super) original: Option<String>,
    pub(super) name: String,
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

#[derive(Debug, Clone, Copy)]
pub(in crate::ui) enum Action {
    Rename,
    Copy,
    Export,
    Reset,
    Delete,
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    /// 监视同步快照，携带读盘前读到的基线代际；代际落后即丢弃，busy 时记入 pending
    /// 待操作完成后重读补同步（不丢外部修改）。
    Synced(&'static str, u64, Instant, Arc<Snapshot>),
    RetrySync(&'static str, Duration),
    Activate(String),
    MoveProfile(&'static str, String, String),
    ProfileAction(String, Action),
    NewProfile,
    ImportProfile,
    ProfileName(String),
    CancelProfile,
    SubmitProfileName,
    Written(Result<Box<Snapshot>, Text>),
    Exported,
    Imported(Result<Option<Box<Snapshot>>, Text>),
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Observed {
    Profile(Message),
    Settings(Arc<Settings>),
}

impl Catalog {
    pub(in crate::ui) fn new(directory: PathBuf, feed: CatalogFeed) -> Self {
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
    pub(in crate::ui) fn new_test(directory: PathBuf) -> Self {
        Self::new(directory, CatalogFeed::channel().1)
    }

    /// 设备与界面共用设置侧的目录监视结果，订阅建立时先接收最新基线。
    pub(in crate::ui) fn subscription(&self) -> Subscription<Observed> {
        let key = WatchKey {
            observations: self.observations.clone(),
            revision: self.revision.clone(),
        };
        Subscription::run_with(key, |key| {
            let mut receiver = key.observations.clone();
            iced_controls::runtime::stream::channel(1, async move |mut output| {
                use iced_controls::runtime::futures::SinkExt;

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
    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        self.apply(message, false, |_, _| {})
    }

    pub(in crate::ui) fn apply(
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
                // 外部修改刷新内存基线；草稿同步由主页面协调。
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
                    // 主页面负责同步草稿，这里只更新基线。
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
                if matches!(action, Action::Rename) {
                    if !is_default_profile(&name) {
                        self.profile_edit = Some(ProfileNameEdit {
                            name: profile_name(&name).to_owned(),
                            original: Some(name),
                        });
                        return iced_controls::interaction::operation::focus("profile-name-editor")
                            .chain(iced_controls::interaction::operation::select_all(
                                "profile-name-editor",
                            ));
                    }
                    return Task::none();
                }
                if matches!(action, Action::Export) {
                    return self.operation(
                        OperationKind::Edit,
                        None,
                        move |directory| {
                            if let Some(path) = dialog::export_profile(&name)? {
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
                            Action::Copy => {
                                saved.copy(&directory, &name, message::profile_copy_name)
                            }
                            Action::Reset => saved.reset(&directory, &name),
                            Action::Delete => saved.delete(&directory, &name),
                            Action::Rename | Action::Export => {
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
                return iced_controls::interaction::operation::focus("profile-name-editor");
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
                        let Some(path) = dialog::import_profile()? else {
                            return Ok(None);
                        };
                        saved
                            .import(&directory, &path)
                            .map(|snapshot| Some(Box::new(snapshot)))
                    },
                    Message::Imported,
                );
            }
            Message::ProfileName(name) => {
                if let Some(edit) = &mut self.profile_edit {
                    edit.name = name;
                }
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
    pub(in crate::ui) fn select(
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

    pub(in crate::ui) fn snapshot(&self, device: &str) -> Option<&Snapshot> {
        self.snapshots.get(device).map(Arc::as_ref)
    }

    pub(in crate::ui) fn selected(&self) -> Option<&'static str> {
        self.selected
    }

    pub(in crate::ui) fn busy(&self) -> bool {
        self.operation.running()
    }

    /// 排序只占用写入槽位，仍可编辑映射草稿。
    pub(in crate::ui) fn mapping_busy(&self) -> bool {
        matches!(
            self.operation.active(),
            Some(OperationKind::Activate | OperationKind::Edit)
        )
    }

    pub(in crate::ui) fn operation<T: Send + 'static, M: Send + 'static>(
        &mut self,
        kind: OperationKind,
        reconcile: Option<&'static str>,
        work: impl FnOnce(PathBuf) -> std::io::Result<T> + Send + 'static,
        done: impl FnOnce(Result<T, Text>) -> M + Send + 'static,
    ) -> Task<M> {
        self.operation.run(kind, || {
            self.revision.fetch_add(1, Ordering::Relaxed);
            // 保存映射的写入通知可能与外部编辑合并，完成后核对该型号的最终磁盘状态。
            self.pending.extend(reconcile);
            let directory = self.directory.clone();
            background_task(
                Background::Save(Category::Mapping),
                move |_| work(directory),
                done,
            )
        })
    }

    /// 当前基线代际，供跨模块测试构造与监视线程同代际的 Synced。
    #[cfg(test)]
    pub(in crate::ui) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(in crate::ui) fn profile_edit_active(&self) -> bool {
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
        background_task(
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

pub(in crate::ui) fn profile_name(filename: &str) -> &str {
    if is_default_profile(filename) {
        message::profile_default()
    } else {
        filename.strip_suffix(".yaml").unwrap_or(filename)
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/catalog/state_test.rs"]
mod tests;
