//! 共享配置目录的设备快照、选区与后台写入状态。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use iced_controls::interaction::operation;
use iced_controls::layout::Expansion;
use iced_controls::runtime::Task;
use padnorm_core::files::background::Background;
use padnorm_core::files::catalog::Snapshot;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::gamepad::models;
use padnorm_core::settings::is_default_profile;
use padnorm_core::settings::profile_stem;
use padnorm_i18n::message;

use super::menu::EDITOR_ID;
use crate::ui::app::dialog;
use crate::ui::app::task::Operation;
use crate::ui::app::task::background_task;
use crate::ui::app::task::next_retry_delay;
use crate::ui::window::SIDEBAR_SCROLL;

#[derive(Clone)]
pub(in crate::ui) struct Catalog {
    output: Output,
    directory: PathBuf,
    selected: Option<&'static str>,
    snapshots: BTreeMap<&'static str, Arc<Snapshot>>,
    /// 操作完成后需要重新核对磁盘内容的型号。
    pending: BTreeSet<&'static str>,
    synced_at: BTreeMap<&'static str, Instant>,
    pub(super) profile_section: Expansion,
    pub(super) profile_edit: Option<ProfileNameEdit>,
    operation: Operation<OperationKind>,
    /// 与监视线程共享的基线代际，配置操作发起与完成各递增一次。
    revision: Arc<AtomicU64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum OperationKind {
    Exclusive,
    Reorder(&'static str),
    Save(&'static str),
}

#[derive(Clone)]
pub(super) struct ProfileNameEdit {
    pub(super) original: Option<String>,
    pub(super) name: String,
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
    /// 监视快照携带读盘前的基线代际和开始时间。
    Synced(u64, Instant, Arc<Snapshot>),
    RetrySync(&'static str, Duration),
    Activate(String),
    MoveProfile(&'static str, String, String),
    ProfileAction(String, Action),
    ToggleProfiles,
    NewProfile,
    ImportProfile,
    ProfileName(String),
    CancelProfile,
    SubmitProfileName,
    Finished(Option<Arc<Snapshot>>),
}

impl Catalog {
    pub(in crate::ui) fn new(directory: PathBuf, revision: Arc<AtomicU64>, output: Output) -> Self {
        Self {
            output,
            directory,
            selected: None,
            snapshots: BTreeMap::new(),
            pending: BTreeSet::new(),
            synced_at: BTreeMap::new(),
            profile_section: Expansion::default(),
            profile_edit: None,
            operation: Operation::default(),
            revision,
        }
    }

    pub(in crate::ui) fn apply(
        &mut self,
        message: Message,
        draft_dirty: bool,
        changed: impl FnOnce(Option<&Snapshot>, &Snapshot),
    ) -> Task<Message> {
        match message {
            Message::Synced(revision, started, snapshot) => {
                let id = snapshot.device.id;
                // 监视器已推进指纹，过期快照也需补读。写入期间统一等操作完成再读。
                if self.busy()
                    || revision < self.revision.load(Ordering::Relaxed)
                    || self.synced_at.get(id).is_some_and(|last| started < *last)
                {
                    self.pending.insert(id);
                    return self.flush_pending();
                }
                self.synced_at.insert(id, started);
                // 正在重命名的目标若已不存在，关闭编辑器。
                if self.selected == Some(id)
                    && let Some(edit) = &self.profile_edit
                    && let Some(original) = &edit.original
                    && !snapshot.catalog.profiles.contains(original)
                {
                    self.profile_edit = None;
                }
                self.replace_snapshot(snapshot, changed);
            }
            Message::RetrySync(id, delay) => {
                if self.busy() {
                    self.pending.insert(id);
                } else {
                    return self.read_pending(id, delay);
                }
            }
            Message::Finished(saved) => {
                // 保存错误由后台任务报告，失败、取消和导出都不替换基线。
                if let Some(snapshot) = saved {
                    self.replace_snapshot(snapshot, changed);
                    self.profile_edit = None;
                }
                self.operation.finish();
                self.revision.fetch_add(1, Ordering::Relaxed);
                return self.flush_pending();
            }
            Message::ToggleProfiles => self.profile_section.toggle(),
            _ if self.busy() => {}
            Message::Activate(name) if !draft_dirty => {
                let Some(saved) = self.selected_snapshot() else {
                    return Task::none();
                };
                if name == saved.catalog.active || !saved.catalog.profiles.contains(&name) {
                    return Task::none();
                }
                // 点击后目标可能已被移走，操作结束后核对实际目录。
                self.pending.insert(saved.device.id);
                return self.run_operation(OperationKind::Exclusive, move |directory| {
                    saved.activate(&directory, &name).map(Some)
                });
            }
            Message::MoveProfile(id, source, target)
                if !draft_dirty && self.profile_edit.is_none() =>
            {
                let Some(saved) = self
                    .selected_snapshot()
                    .filter(|saved| saved.device.id == id)
                else {
                    return Task::none();
                };
                return self.run_operation(OperationKind::Reorder(id), move |directory| {
                    saved.move_profile(&directory, &source, &target).map(Some)
                });
            }
            Message::ProfileAction(name, action) if !draft_dirty && self.profile_edit.is_none() => {
                let Some(saved) = self.selected_snapshot() else {
                    return Task::none();
                };
                if !saved.catalog.profiles.contains(&name) {
                    return Task::none();
                }
                let apply: fn(&Snapshot, &Path, &str) -> io::Result<Snapshot> = match action {
                    Action::Rename => {
                        if is_default_profile(&name) {
                            return Task::none();
                        }
                        self.profile_edit = Some(ProfileNameEdit {
                            name: profile_name(&name).to_owned(),
                            original: Some(name),
                        });
                        return operation::focus(EDITOR_ID).chain(operation::select_all(EDITOR_ID));
                    }
                    Action::Export => {
                        return self.run_operation(OperationKind::Exclusive, move |directory| {
                            if let Some(path) = dialog::export_profile(&name)? {
                                saved.export(&directory, &name, &path)?;
                            }
                            Ok(None)
                        });
                    }
                    Action::Reset => Snapshot::reset,
                    Action::Delete => Snapshot::delete,
                    Action::Copy => |snapshot, directory, name| {
                        snapshot.copy(directory, name, message::profile_copy_name)
                    },
                };
                return self.run_operation(OperationKind::Exclusive, move |directory| {
                    apply(&saved, &directory, &name).map(Some)
                });
            }
            Message::NewProfile if !draft_dirty && self.profile_edit.is_none() => {
                self.profile_section.expand();
                self.profile_edit = Some(ProfileNameEdit {
                    original: None,
                    name: String::new(),
                });
                // 新建输入框在侧栏末尾，按相对位置滚动可跟随配置组展开动画。
                return operation::snap_to_end(SIDEBAR_SCROLL).chain(operation::focus(EDITOR_ID));
            }
            Message::ImportProfile if !draft_dirty && self.profile_edit.is_none() => {
                let Some(saved) = self.selected_snapshot() else {
                    return Task::none();
                };
                return self.run_operation(OperationKind::Exclusive, move |directory| {
                    dialog::import_profile()?
                        .map(|path| saved.import(&directory, &path))
                        .transpose()
                });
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
                let Some(saved) = self.selected_snapshot() else {
                    return Task::none();
                };
                return self.run_operation(OperationKind::Exclusive, move |directory| {
                    match edit.original {
                        Some(original) => saved.rename(&directory, &original, &edit.name),
                        None => saved.create(&directory, &edit.name),
                    }
                    .map(Some)
                });
            }
            _ => {}
        }
        Task::none()
    }

    fn replace_snapshot(
        &mut self,
        snapshot: Arc<Snapshot>,
        changed: impl FnOnce(Option<&Snapshot>, &Snapshot),
    ) {
        let old = self.snapshots.insert(snapshot.device.id, snapshot.clone());
        // 保存成功要接纳合并结果。重复通知和未改变配置的目录操作保留编辑历史。
        if self.saving()
            || old.as_ref().is_none_or(|old| {
                old.path != snapshot.path
                    || old.catalog != snapshot.catalog
                    || old.profile != snapshot.profile
            })
        {
            changed(old.as_deref(), &snapshot);
        }
    }

    pub(in crate::ui) fn select(&mut self, device: Option<&'static models::DeviceDefinition>) {
        let selected = device.map(|device| device.id);
        if self.selected != selected {
            self.selected = selected;
            // 名称编辑归属旧设备，切换设备即取消，避免提交到错误设备或残留禁用态。
            self.profile_edit = None;
        }
    }

    pub(in crate::ui) fn snapshot(&self, device: &str) -> Option<&Snapshot> {
        self.snapshots.get(device).map(Arc::as_ref)
    }

    pub(in crate::ui) fn selected(&self) -> Option<&'static str> {
        self.selected
    }

    pub(super) fn busy(&self) -> bool {
        self.operation.running()
    }

    /// 排序只占用写入槽位，仍可编辑映射草稿。
    pub(in crate::ui) fn reordering(&self) -> bool {
        matches!(self.operation.active(), Some(OperationKind::Reorder(_)))
    }

    pub(in crate::ui) fn saving(&self) -> bool {
        matches!(self.operation.active(), Some(OperationKind::Save(_)))
    }

    pub(in crate::ui) fn locks_mapping(&self) -> bool {
        self.busy() && !self.reordering()
    }

    pub(in crate::ui) fn run_operation(
        &mut self,
        kind: OperationKind,
        work: impl FnOnce(PathBuf) -> io::Result<Option<Snapshot>> + Send + 'static,
    ) -> Task<Message> {
        self.operation.run(kind, || {
            self.revision.fetch_add(1, Ordering::Relaxed);
            // 保存映射的写入通知可能与外部编辑合并，完成后核对该型号的最终磁盘状态。
            if let OperationKind::Save(id) | OperationKind::Reorder(id) = kind {
                self.pending.insert(id);
            }
            let directory = self.directory.clone();
            background_task(
                Background::Save(Category::Mapping, self.output.clone()),
                move || work(directory),
                |result| Message::Finished(result.ok().flatten().map(Arc::new)),
            )
        })
    }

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
        // 补读可能沿用缓存中的映射，代际和时间必须与捕获的快照一致。
        let revision = self.revision.load(Ordering::Relaxed);
        let started = Instant::now();
        let current = self.snapshots.get(id).cloned();
        background_task(
            Background::Refresh(delay),
            move || {
                let snapshot = match current {
                    Some(current) => current.refresh(&directory)?,
                    None => Snapshot::read(&directory, device)?,
                };
                Ok((revision, started, Arc::new(snapshot)))
            },
            move |result| match result {
                Ok((revision, started, snapshot)) => Message::Synced(revision, started, snapshot),
                Err(_) => Message::RetrySync(id, next_retry_delay(delay)),
            },
        )
    }

    fn selected_snapshot(&self) -> Option<Arc<Snapshot>> {
        self.snapshots.get(self.selected?).cloned()
    }
}

pub(in crate::ui) fn profile_name(filename: &str) -> &str {
    if is_default_profile(filename) {
        message::profile_default()
    } else {
        profile_stem(filename).unwrap_or(filename)
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/catalog/state_test.rs"]
mod tests;
