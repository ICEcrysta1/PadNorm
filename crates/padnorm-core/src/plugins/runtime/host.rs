//! 设备线程只投递和取回数据，通信等待、Lua 卡死与进程回收不占用设备线程。

use std::collections::VecDeque;
use std::io;
use std::process::Command;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::SyncSender;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use padnorm_message::Text;
use padnorm_message::message;
use padnorm_platform::process::WorkerListener;
use padnorm_platform::process::spawn_worker;
use padnorm_platform::wait::Wake;
use padnorm_plugin_api::ConfigValues;
use padnorm_plugin_api::Manifest;
use padnorm_plugin_api::OutputFrame;
use padnorm_plugin_api::ResetReason;
use padnorm_plugin_api::ThemeAppearance;
use tokio::sync::mpsc as async_mpsc;
use tokio::sync::oneshot;
use tokio::sync::watch;

use super::PluginInput;
use super::protocol::ipc::Request;
use super::protocol::ipc::Response;
use super::protocol::ipc::WorkerEvent;
use super::protocol::ipc::receive_message;
use super::protocol::ipc::send_message;
use crate::plugins::Diagnostic;
use crate::plugins::DiagnosticLevel;
use crate::plugins::PluginEntry;
use crate::plugins::PluginItemRef;
use crate::plugins::Registry;
use crate::plugins::package::manifest::name_text;
use crate::plugins::package::manifest::needs_input_session;

const TIMEOUT: Duration = Duration::from_secs(2);
const INITIALIZATION_TIMEOUT: Duration = Duration::from_secs(60);

enum Initialization {
    Pending(Instant),
    Ready,
}

struct Worker {
    directory: std::path::PathBuf,
    manifest: Arc<Manifest>,
    desired_config: ConfigValues,
    sent_config: ConfigValues,
    channel: WorkerChannel,
    warnings: Receiver<String>,
    stop: oneshot::Sender<()>,
    thread: thread::JoinHandle<()>,
    initialization: Initialization,
    last_sent: Option<Instant>,
    update_requested: bool,
    pending: VecDeque<Instant>,
    last_sources: std::collections::BTreeMap<String, String>,
    context: u64,
}

impl Worker {
    fn start(registry: &Registry, index: usize, wake: Wake) -> Self {
        let directory = registry.directories[index].clone();
        let manifest = registry.manifests[index].clone();
        let configuration = registry.global_values(&manifest.guid);
        let (warnings, notices) = mpsc::sync_channel(64);
        // 输入会话先订阅再取初值，主题会话随每次求值接收语言。
        let mut language = crate::settings::subscribe_language();
        let current = *language.borrow_and_update();
        let (channel, stop, thread) = launch(
            directory.clone(),
            Request::Start(manifest.clone(), configuration.clone(), current),
            Notifications::Input { wake, warnings },
            Some(language),
        );
        Self {
            directory,
            manifest,
            sent_config: configuration.clone(),
            desired_config: configuration,
            channel,
            warnings: notices,
            stop,
            thread,
            initialization: Initialization::Pending(Instant::now()),
            last_sent: None,
            update_requested: false,
            pending: VecDeque::new(),
            last_sources: Default::default(),
            context: 0,
        }
    }

    fn ready(&self) -> bool {
        matches!(self.initialization, Initialization::Ready)
    }

    fn send_init(&mut self, output: &mut OutputFrame) -> bool {
        if self
            .channel
            .requests
            .try_send(Request::Init(self.desired_config.clone()))
            .is_err()
        {
            return false;
        }
        self.sent_config.clone_from(&self.desired_config);
        self.initialization = Initialization::Pending(Instant::now());
        self.last_sources.clear();
        self.context += 1;
        self.last_sent = None;
        self.update_requested = false;
        self.pending.clear();
        *output = OutputFrame::default();
        true
    }

    fn diagnostic(&self, level: DiagnosticLevel, text: Text) -> Diagnostic {
        Diagnostic {
            plugin: Some(self.manifest.guid.clone()),
            level,
            message: message::message_context(&name_text(&self.manifest), &text),
        }
    }

    fn input(&mut self, input: &Arc<PluginInput>, output: &mut OutputFrame) -> Result<bool, Text> {
        if !self.ready() {
            return Ok(false);
        }
        // 未绑定帧保留最后一次有效来源。只有来源变化或首次出现时才复制字符串。
        let mut source_changed = false;
        for (id, source) in &input.sources {
            if let Some(before) = self.last_sources.get_mut(id) {
                if before != source {
                    before.clone_from(source);
                    source_changed = true;
                }
            } else {
                self.last_sources.insert(id.clone(), source.clone());
            }
        }
        let reset = if self.last_sent.is_none() {
            Some(ResetReason::Session)
        } else {
            source_changed.then_some(ResetReason::BindingSourceChanged)
        };
        let changed = reset == Some(ResetReason::BindingSourceChanged);
        if changed {
            // 来源交接撤销离散贡献，并让更早的在途结果失效。
            self.context += 1;
            output.buttons.clear();
            output.triggers.clear();
        }
        self.channel
            .requests
            .try_send(Request::Input {
                context: self.context,
                reset,
                input: input.clone(),
            })
            .map_err(|_| message::err_plugin_input_overload())?;
        let now = Instant::now();
        self.last_sent = Some(now);
        self.update_requested = false;
        self.pending.push_back(now);
        Ok(changed)
    }

    fn stop(self) -> thread::JoinHandle<()> {
        let _ = self.stop.send(());
        self.thread
    }
}

// 窗口释放请求通道即可异步退出。替换插件目录前还要等待正在退出的进程释放文件。
struct ThemeWorker {
    directory: std::path::PathBuf,
    stop: oneshot::Sender<()>,
    thread: thread::JoinHandle<()>,
}

static THEME_WORKERS: Mutex<Vec<ThemeWorker>> = Mutex::new(Vec::new());

pub(in crate::plugins) fn stop_themes(directory: &std::path::Path) -> io::Result<()> {
    let mut workers = THEME_WORKERS.lock().unwrap_or_else(PoisonError::into_inner);
    for worker in workers.extract_if(.., |worker| worker.directory == directory) {
        let _ = worker.stop.send(());
        worker
            .thread
            .join()
            .map_err(|_| io::Error::other(message::err_plugin_worker_exited()))?;
    }
    Ok(())
}

#[derive(Debug)]
struct WorkerChannel {
    requests: async_mpsc::Sender<Request>,
    responses: Receiver<WorkerEvent>,
}

/// 一次主题选择持有一个独立的 Lua 会话。通知只要求重算，完整结果由 refresh 取回。
#[derive(Debug)]
pub struct ThemeSession {
    manifest: Arc<Manifest>,
    id: String,
    configuration: ConfigValues,
    channel: Mutex<Option<WorkerChannel>>,
    updates: watch::Receiver<()>,
}

impl ThemeSession {
    /// 仅在界面接受并应用主题后调用。预校验和同一会话的刷新不计入使用。
    pub fn record_usage(&self, wake: &Wake, output: &crate::integrations::output::Output) {
        crate::plugins::manager::record_usage(vec![self.manifest.clone()], wake, output);
    }

    fn matches(&self, registry: &Registry, selection: &PluginItemRef) -> bool {
        self.id == selection.id
            && registry
                .theme_plugin(selection)
                .is_some_and(|index| Arc::ptr_eq(&registry.manifests[index], &self.manifest))
            && self.configuration == registry.global_values(&selection.plugin)
            && self.updates.has_changed().is_ok()
    }

    pub fn updates(&self) -> watch::Receiver<()> {
        self.updates.clone()
    }

    pub fn refresh(&self, language: crate::settings::Language) -> io::Result<ThemeAppearance> {
        self.evaluate(Some(language))
    }

    fn evaluate(&self, refresh: Option<crate::settings::Language>) -> io::Result<ThemeAppearance> {
        let exited = || io::Error::other(message::err_plugin_worker_exited());
        let mut channel = self.channel.lock().map_err(|_| exited())?;
        let connection = channel.as_ref().ok_or_else(exited)?;
        let timeout = if let Some(language) = refresh {
            // 进程退出时仍读取其最后发出的错误。
            let _ = connection
                .requests
                .try_send(Request::RefreshTheme(language));
            TIMEOUT
        } else {
            INITIALIZATION_TIMEOUT
        };
        let error = match connection.responses.recv_timeout(timeout) {
            Ok(WorkerEvent::Theme(result)) => {
                return result.map(|theme| *theme).map_err(io::Error::other);
            }
            Ok(WorkerEvent::Error(error)) => io::Error::other(error),
            Err(mpsc::RecvTimeoutError::Timeout) => io::Error::other(if refresh.is_some() {
                message::err_plugin_execution_timeout()
            } else {
                message::err_plugin_initialization_timeout()
            }),
            _ => exited(),
        };
        // 不让超时的旧响应被下一次刷新误用。
        *channel = None;
        Err(error)
    }
}

/// 首次求值和后续刷新都不依赖手柄连接。
pub fn load_theme(
    selection: &PluginItemRef,
    language: crate::settings::Language,
    current: Option<&Arc<ThemeSession>>,
) -> io::Result<(Arc<ThemeSession>, ThemeAppearance)> {
    // 与安装和卸载串行取得快照并登记进程，等待 Lua 时不占用插件管理锁。
    let operation = crate::plugins::manager::begin_operation()?;
    let registry = crate::plugins::registry()?;
    if let Some(session) = current.filter(|session| session.matches(&registry, selection)) {
        drop(operation);
        return Ok((session.clone(), session.refresh(language)?));
    }
    let session = start_theme(&registry, selection, language)?;
    drop(operation);
    let appearance = session.evaluate(None)?;
    Ok((session, appearance))
}

fn start_theme(
    registry: &Registry,
    selection: &PluginItemRef,
    language: crate::settings::Language,
) -> io::Result<Arc<ThemeSession>> {
    let index = registry
        .theme_plugin(selection)
        .ok_or_else(|| io::Error::other(message::err_theme_unavailable(&selection.id)))?;
    let directory = registry.directories[index].clone();
    let manifest = registry.manifests[index].clone();
    let configuration = registry.global_values(&manifest.guid);
    let (notify, updates) = watch::channel(());
    let (channel, stop, thread) = launch(
        directory.clone(),
        Request::Theme(
            manifest.clone(),
            configuration.clone(),
            language,
            selection.id.clone(),
        ),
        Notifications::Theme(notify),
        None,
    );
    {
        let mut workers = THEME_WORKERS.lock().unwrap_or_else(PoisonError::into_inner);
        workers.retain(|worker| !worker.thread.is_finished());
        workers.push(ThemeWorker {
            directory,
            stop,
            thread,
        });
    }
    Ok(Arc::new(ThemeSession {
        manifest,
        id: selection.id.clone(),
        configuration,
        channel: Mutex::new(Some(channel)),
        updates,
    }))
}

fn worker_command(directory: &std::path::Path, endpoint: &std::ffi::OsStr) -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    #[cfg(test)]
    tests::configure_worker(&mut command, directory, endpoint);
    #[cfg(not(test))]
    command.arg("--plugin-worker").arg(directory).arg(endpoint);
    Ok(command)
}

#[derive(Clone)]
enum Notifications {
    Input {
        wake: Wake,
        warnings: SyncSender<String>,
    },
    Theme(watch::Sender<()>),
}

fn launch(
    directory: std::path::PathBuf,
    start: Request,
    notifications: Notifications,
    language: Option<watch::Receiver<crate::settings::Language>>,
) -> (WorkerChannel, oneshot::Sender<()>, thread::JoinHandle<()>) {
    // 主题按次串行求值，只需容纳一次响应和可能紧随其后的终止错误。
    let capacity = match notifications {
        Notifications::Input { .. } => 256,
        Notifications::Theme(_) => 2,
    };
    let (requests, receiver) = async_mpsc::channel(capacity);
    let (sender, responses) = mpsc::sync_channel(capacity);
    let (stop, stopping) = oneshot::channel();
    let thread = thread::spawn(move || {
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .and_then(|runtime| {
                runtime.block_on(supervise(
                    directory,
                    start,
                    language,
                    receiver,
                    sender.clone(),
                    notifications.clone(),
                    stopping,
                ))
            });
        if let Err(error) = result {
            let _ = sender.try_send(WorkerEvent::Error(Text::from(error)));
            match notifications {
                Notifications::Input { wake, .. } => wake.signal(),
                Notifications::Theme(updates) => updates.send_replace(()),
            }
        }
    });
    (
        WorkerChannel {
            requests,
            responses,
        },
        stop,
        thread,
    )
}

async fn supervise(
    directory: std::path::PathBuf,
    start: Request,
    mut language: Option<watch::Receiver<crate::settings::Language>>,
    mut requests: async_mpsc::Receiver<Request>,
    sender: SyncSender<WorkerEvent>,
    notifications: Notifications,
    mut stop: oneshot::Receiver<()>,
) -> io::Result<()> {
    let listener = WorkerListener::bind()?;
    let mut command = worker_command(&directory, listener.endpoint())?;
    let (mut child, _guard) = spawn_worker(&mut command)?;
    let result = async {
        let connection = tokio::select! {
            result = listener.accept() => result?,
            _ = &mut stop => return Ok(()),
            _ = tokio::time::sleep(TIMEOUT) => return Err(io::Error::other(message::err_plugin_connection_timeout())),
        };
        let (mut reader, mut writer) = tokio::io::split(connection);
        tokio::time::timeout(TIMEOUT, send_message(&mut writer, &start))
            .await.map_err(io::Error::other)??;
        // 独立读取，避免写入或语言事件取消半包。
        let mut reading = tokio::spawn(async move {
            loop {
                let response = receive_message::<Response>(&mut reader).await?;
                match (&notifications, response) {
                    (Notifications::Input { wake, warnings }, Response::Warning(message)) => {
                        if warnings.try_send(message).is_ok() { wake.signal(); }
                    }
                    (Notifications::Theme(updates), Response::Event(WorkerEvent::UpdateRequested)) => {
                        updates.send_replace(());
                    }
                    (_, Response::Event(event)) => {
                        sender.try_send(event)
                            .map_err(|_| io::Error::other(message::err_plugin_output_overload()))?;
                        if let Notifications::Input { wake, .. } = &notifications {
                            wake.signal();
                        }
                    }
                    (Notifications::Theme(_), Response::Warning(_)) => {}
                }
            }
        });
        let result = async {
            loop {
                let request = tokio::select! {
                    _ = &mut stop => break,
                    result = &mut reading => return result.map_err(io::Error::other)?,
                    request = requests.recv() => {
                        let Some(request) = request else { break; };
                        request
                    }
                    changed = async {
                        let Some(language) = &mut language else {
                            return std::future::pending().await;
                        };
                        language.changed().await.map(|()| *language.borrow_and_update())
                    } => Request::Language(changed.map_err(io::Error::other)?),
                };
                tokio::select! {
                    _ = &mut stop => break,
                    result = tokio::time::timeout(TIMEOUT, send_message(&mut writer, &request)) => result.map_err(io::Error::other)??,
                }
            }
            // 宽限期内保持管道存活，让工作进程真正读到 Stop 并完成 shutdown。
            let _ = tokio::time::timeout(Duration::from_millis(200), async {
                send_message(&mut writer, &Request::Stop).await?;
                while child.try_wait()?.is_none() { tokio::time::sleep(Duration::from_millis(5)).await; }
                Ok::<(), io::Error>(())
            }).await;
            Ok(())
        }.await;
        reading.abort();
        result
    }.await;
    if child.try_wait()?.is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginPhase {
    Disabled,
    WaitingForGamepad,
    Starting,
    Running,
    Failed,
}

impl Registry {
    /// 将当前注册和启用状态与设备线程的会话快照合并，纯主题或未注册条目没有会话阶段。
    pub fn plugin_phase(
        &self,
        entry: &PluginEntry,
        phases: &std::collections::BTreeMap<String, PluginPhase>,
    ) -> Option<PluginPhase> {
        let manifest = entry.manifest.as_ref()?;
        if !entry.is_registered() || !needs_input_session(manifest) {
            return None;
        }
        Some(if self.enabled(&manifest.guid) {
            phases
                .get(&manifest.guid)
                .copied()
                .unwrap_or(PluginPhase::WaitingForGamepad)
        } else {
            PluginPhase::Disabled
        })
    }

    /// 清单只在目录未被替换且内容未变时复用，重装同一 GUID 也要开启新会话。
    pub(crate) fn retains_session(&self, previous: &Self, guid: &str) -> bool {
        self.manifests
            .iter()
            .find(|m| m.guid == guid)
            .is_some_and(|manifest| {
                self.needs_session(manifest)
                    && previous.enabled(guid)
                    && previous
                        .manifests
                        .iter()
                        .any(|old| Arc::ptr_eq(old, manifest))
            })
    }
}

pub(crate) struct Runtime {
    pub(crate) wake: Wake,
    workers: Vec<Option<Worker>>,
    /// 输出帧与 workers 同序持有；归并直接借用，不再逐帧克隆。
    /// 无工作进程的槽位恒为默认值。
    outputs: Vec<OutputFrame>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    previous: Vec<Arc<PluginInput>>,
    sessions: Vec<Option<Arc<Manifest>>>,
    failures: std::collections::BTreeSet<String>,
    /// 尚未通知映射器的退出槽位。注册表变化时按新索引重新收集。
    detached: Vec<usize>,
    dirty: bool,
    started: Vec<Arc<Manifest>>,
    needs_input: bool,
    retiring: Vec<(std::path::PathBuf, thread::JoinHandle<()>)>,
    /// 相位只在会话状态变化时重建，设备循环逐帧取引用比较。
    phases: std::collections::BTreeMap<String, PluginPhase>,
    phases_dirty: bool,
}

impl Runtime {
    pub(crate) fn new(registry: &Registry, wake: Wake) -> Self {
        let mut runtime = Self {
            wake,
            workers: Vec::new(),
            outputs: Vec::new(),
            diagnostics: Vec::new(),
            previous: Vec::new(),
            sessions: Vec::new(),
            failures: Default::default(),
            detached: Vec::new(),
            dirty: false,
            started: Vec::new(),
            needs_input: false,
            retiring: Vec::new(),
            phases: Default::default(),
            phases_dirty: true,
        };
        runtime.configure(registry);
        runtime
    }

    /// 全局配置变化仅重新初始化受影响的插件，原注册实例的输入与输出随索引一起迁移。
    pub(crate) fn configure(&mut self, registry: &Registry) {
        self.phases_dirty = true;
        let next: Vec<_> = registry
            .manifests
            .iter()
            .map(|manifest| registry.needs_session(manifest).then(|| manifest.clone()))
            .collect();
        if self.sessions.len() == next.len()
            && self
                .sessions
                .iter()
                .zip(&next)
                .enumerate()
                .all(|(index, (old, new))| match (old, new) {
                    (Some(old), Some(new)) => {
                        Arc::ptr_eq(old, new)
                            && (self.workers[index].is_some() || self.failures.contains(&new.guid))
                    }
                    (None, None) => true,
                    _ => false,
                })
        {
            self.reconcile_configs(registry);
            return;
        }
        let previous_inputs = std::mem::take(&mut self.previous);
        let mut previous = std::mem::take(&mut self.workers);
        let mut previous_outputs = std::mem::take(&mut self.outputs);
        let previous_sessions = std::mem::replace(&mut self.sessions, next);
        let retained: std::collections::BTreeMap<_, _> = self
            .sessions
            .iter()
            .flatten()
            .filter_map(|manifest| {
                previous_sessions
                    .iter()
                    .position(|old| old.as_ref().is_some_and(|old| Arc::ptr_eq(old, manifest)))
                    .map(|index| (manifest.guid.as_str(), index))
            })
            .collect();
        self.failures
            .retain(|guid| retained.contains_key(guid.as_str()));
        self.started
            .retain(|manifest| retained.contains_key(manifest.guid.as_str()));
        self.diagnostics.retain(|item| {
            item.plugin
                .as_deref()
                .is_some_and(|id| retained.contains_key(id))
        });
        (self.workers, self.outputs) = self
            .sessions
            .iter()
            .enumerate()
            .map(|(index, session)| {
                let old = session
                    .as_ref()
                    .and_then(|m| retained.get(m.guid.as_str()).copied());
                if !previous_inputs.is_empty() {
                    self.previous.push(
                        old.and_then(|i| previous_inputs.get(i).cloned())
                            .unwrap_or_default(),
                    );
                }
                let Some(manifest) = session else {
                    return (None, OutputFrame::default());
                };
                if let Some(old) = old
                    && let Some(worker) = previous[old].take()
                {
                    return (Some(worker), std::mem::take(&mut previous_outputs[old]));
                }
                let worker = (!self.failures.contains(&manifest.guid))
                    .then(|| Worker::start(registry, index, self.wake.clone()));
                (worker, OutputFrame::default())
            })
            .unzip();
        for worker in previous.into_iter().flatten() {
            self.retiring
                .push((worker.directory.clone(), worker.stop()));
        }
        self.reconcile_configs(registry);
        self.dirty = true;
        self.needs_input = true;
    }

    fn reconcile_configs(&mut self, registry: &Registry) {
        let mut changed = false;
        self.detached.clear();
        for index in 0..self.workers.len() {
            let Some(worker) = self.workers[index].as_mut() else {
                if self.sessions[index].is_some() {
                    self.detached.push(index);
                }
                continue;
            };
            let configuration = registry.global_values(&worker.manifest.guid);
            if worker.desired_config != configuration {
                worker.desired_config = configuration;
                changed = true;
            }
            if worker.ready() && worker.sent_config != worker.desired_config {
                if !worker.send_init(&mut self.outputs[index]) {
                    self.fail(index, message::err_plugin_input_overload());
                }
                changed = true;
            }
        }
        if changed {
            self.dirty = true;
            self.needs_input = true;
            self.phases_dirty = true;
        }
    }

    /// 切层后仅撤销受影响插件的旧贡献，不重置插件会话。
    pub(crate) fn invalidate_outputs(&mut self, plugins: &std::collections::BTreeSet<usize>) {
        for &index in plugins {
            if let Some(worker) = self.workers.get_mut(index).and_then(Option::as_mut) {
                worker.context += 1;
                self.outputs[index] = OutputFrame::default();
                self.dirty = true;
            }
        }
    }

    pub(crate) fn needs_input(&self) -> bool {
        self.needs_input
    }

    pub(crate) fn phases(&mut self) -> &std::collections::BTreeMap<String, PluginPhase> {
        if self.phases_dirty {
            self.phases = self
                .sessions
                .iter()
                .enumerate()
                .filter_map(|(index, session)| {
                    let id = &session.as_ref()?.guid;
                    let phase = if self.failures.contains(id) {
                        PluginPhase::Failed
                    } else if self.workers[index].as_ref().is_some_and(Worker::ready) {
                        PluginPhase::Running
                    } else {
                        PluginPhase::Starting
                    };
                    Some((id.clone(), phase))
                })
                .collect();
            self.phases_dirty = false;
        }
        &self.phases
    }

    pub(crate) fn take_started(&mut self) -> Vec<Arc<Manifest>> {
        std::mem::take(&mut self.started)
    }

    pub(crate) fn stop_directory(
        &mut self,
        directory: &std::path::Path,
    ) -> Vec<thread::JoinHandle<()>> {
        if let Some((index, worker)) =
            self.workers
                .iter_mut()
                .enumerate()
                .find_map(|(index, slot)| {
                    slot.take_if(|worker| worker.directory == directory)
                        .map(|worker| (index, worker))
                })
        {
            self.detach(index, worker);
            self.dirty = true;
        }
        let mut pending = Vec::new();
        let mut waiting = Vec::new();
        for (path, handle) in self.retiring.drain(..) {
            if path == directory {
                waiting.push(handle);
            } else {
                pending.push((path, handle));
            }
        }
        self.retiring = pending;
        waiting
    }

    pub(crate) fn submit_input(&mut self, frames: Vec<PluginInput>, sampled: bool) -> bool {
        if !sampled
            && !self.needs_input()
            && frames.iter().eq(self.previous.iter().map(Arc::as_ref))
        {
            return false;
        }
        self.needs_input = false;
        // 工作队列与心跳重放共用同一份输入，发送只增加引用计数。
        self.previous.clear();
        self.previous.extend(frames.into_iter().map(Arc::new));
        let mut recompute = false;
        for index in 0..self.workers.len() {
            let Some(worker) = self.workers[index].as_mut() else {
                continue;
            };
            match worker.input(&self.previous[index], &mut self.outputs[index]) {
                Ok(changed) => recompute |= changed,
                Err(error) => {
                    self.fail(index, error);
                    recompute = true;
                }
            }
        }
        recompute
    }

    pub(crate) fn poll(&mut self, repeat_interval: Option<Duration>) -> bool {
        self.retiring.retain(|(_, handle)| !handle.is_finished());
        let mut changed = std::mem::take(&mut self.dirty);
        for index in 0..self.workers.len() {
            let Some(worker) = self.workers[index].as_mut() else {
                continue;
            };
            let mut failure = None;
            self.diagnostics.extend(
                worker
                    .warnings
                    .try_iter()
                    .take(64)
                    .map(|message| worker.diagnostic(DiagnosticLevel::Warning, message.into())),
            );
            // 每轮最多消费一个队列容量，连续补入的结果不能饿死实体输入和停止命令。
            for _ in 0..256 {
                let response = match worker.channel.responses.try_recv() {
                    Ok(response) => response,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        failure = Some(message::err_plugin_worker_exited());
                        break;
                    }
                };
                match response {
                    WorkerEvent::Theme(_) => {
                        failure = Some(message::err_plugin_unexpected_theme());
                        break;
                    }
                    WorkerEvent::Ready => {
                        self.phases_dirty = true;
                        if worker.sent_config != worker.desired_config {
                            if !worker.send_init(&mut self.outputs[index]) {
                                failure = Some(message::err_plugin_input_overload());
                                break;
                            }
                        } else {
                            worker.initialization = Initialization::Ready;
                            self.started.push(worker.manifest.clone());
                            changed = true;
                        }
                    }
                    WorkerEvent::UpdateRequested => {
                        if worker.ready() && worker.last_sent.is_some() {
                            worker.update_requested = true;
                        }
                    }
                    WorkerEvent::Output { context, output } => {
                        worker.pending.pop_front();
                        if worker.ready() && context == worker.context {
                            // 管道有序，后续输入应答表示已在重算通知之后执行。
                            worker.update_requested = false;
                            changed |= self.outputs[index] != output;
                            self.outputs[index] = output;
                        }
                    }
                    WorkerEvent::Error(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            }
            if failure.is_none()
                && (matches!(worker.initialization, Initialization::Pending(started) if started.elapsed() > INITIALIZATION_TIMEOUT)
                    || worker
                        .pending
                        .front()
                        .is_some_and(|started| started.elapsed() > TIMEOUT))
            {
                failure = Some(if worker.ready() {
                    message::err_plugin_execution_timeout()
                } else {
                    message::err_plugin_initialization_timeout()
                });
            }
            // 主动重算与定期续帧都重用宿主的最近输入，且让已在途的实体报告先完成。
            let replay = (failure.is_none()
                && worker.ready()
                && worker.pending.is_empty()
                && (worker.update_requested
                    || repeat_interval.is_some_and(|interval| {
                        worker
                            .last_sent
                            .is_none_or(|sent| sent.elapsed() >= interval)
                    })))
            .then(|| self.previous.get(index))
            .flatten();
            if let Some(input) = replay {
                match worker.input(input, &mut self.outputs[index]) {
                    Ok(source_changed) => changed |= source_changed,
                    Err(error) => failure = Some(error),
                }
            }
            if let Some(error) = failure {
                self.fail(index, error);
                changed = true;
            }
        }
        if changed {
            self.wake.signal();
        }
        changed
    }

    fn fail(&mut self, index: usize, error: Text) {
        if let Some(worker) = self.workers[index].take() {
            self.failures.insert(worker.manifest.guid.clone());
            self.diagnostics
                .push(worker.diagnostic(DiagnosticLevel::Error, error));
            self.detach(index, worker);
        }
    }

    fn detach(&mut self, index: usize, worker: Worker) {
        self.outputs[index] = OutputFrame::default();
        self.detached.push(index);
        self.phases_dirty = true;
        self.retiring
            .push((worker.directory.clone(), worker.stop()));
    }

    pub(crate) fn take_detached(&mut self) -> impl Iterator<Item = usize> {
        self.detached.drain(..)
    }

    pub(crate) fn outputs(&self) -> &[OutputFrame] {
        &self.outputs
    }

    pub(crate) fn stop(&mut self) -> Vec<thread::JoinHandle<()>> {
        let mut waiting: Vec<_> = self.retiring.drain(..).map(|(_, handle)| handle).collect();
        waiting.extend(
            self.workers
                .iter_mut()
                .filter_map(Option::take)
                .map(Worker::stop),
        );
        waiting
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        for worker in self.stop() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/src/plugins/runtime/host_test.rs"]
mod tests;
