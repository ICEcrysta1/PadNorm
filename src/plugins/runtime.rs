//! 设备线程只投递和取回数据；管道等待、Lua 卡死与进程回收不占用设备线程。

use super::{PluginInput, Registry, Request, Response, receive_message, send_message};
#[cfg(test)]
use padnorm_plugin_api::InputFrame;
use padnorm_plugin_api::{Diagnostic, DiagnosticLevel, OutputFrame, ResetReason};
use std::{
    collections::VecDeque,
    io,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Command, Stdio},
    ptr::null,
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::{
    net::windows::named_pipe::ServerOptions,
    sync::{mpsc as async_mpsc, oneshot},
};
use windows_sys::Win32::System::{
    JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    },
    Threading::{CreateEventW, ResetEvent, SetEvent},
};

const TIMEOUT: Duration = Duration::from_secs(2);
const INITIALIZATION_TIMEOUT: Duration = Duration::from_secs(60);
pub(crate) const REPORT_IDLE_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Clone)]
pub(crate) struct Wake(Arc<OwnedHandle>);

impl Wake {
    pub(crate) fn new() -> io::Result<Self> {
        let handle = unsafe { CreateEventW(null(), 1, 0, null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(Arc::new(unsafe {
            OwnedHandle::from_raw_handle(handle)
        })))
    }
    pub(crate) fn signal(&self) {
        unsafe {
            SetEvent(self.0.as_raw_handle());
        }
    }
    pub(crate) fn clear(&self) {
        unsafe {
            ResetEvent(self.0.as_raw_handle());
        }
    }
    pub(crate) fn handle(&self) -> windows_sys::Win32::Foundation::HANDLE {
        self.0.as_raw_handle()
    }
}

struct Worker {
    guid: String,
    name: padnorm_plugin_api::LocalizedText,
    default_language: Option<String>,
    directory: std::path::PathBuf,
    manifest: super::Manifest,
    configuration: padnorm_plugin_api::Configuration,
    init: padnorm_plugin_api::Configuration,
    requests: async_mpsc::Sender<Request>,
    responses: Receiver<Response>,
    warnings: Receiver<String>,
    stop: oneshot::Sender<()>,
    thread: thread::JoinHandle<()>,
    init_started: Instant,
    last_sent: Instant,
    pending: VecDeque<Instant>,
    ready: bool,
    initializing: bool,
    pending_reset: Option<ResetReason>,
    last_sources: std::collections::BTreeMap<String, String>,
    generation: Option<u64>,
    context: u64,
}

impl Worker {
    fn start(
        registry: &Registry,
        index: usize,
        configuration: padnorm_plugin_api::Configuration,
        wake: Wake,
        theme: Option<(&str, crate::settings::Language)>,
    ) -> Self {
        let directory = registry.directories[index].clone();
        let manifest = registry.manifests[index].clone();
        let guid = manifest.guid.clone();
        let name = manifest.name.clone();
        let default_language = manifest.default_language.clone();
        let (requests, receiver) = async_mpsc::channel(256);
        let (sender, responses) = mpsc::sync_channel(256);
        let (warnings, notices) = mpsc::sync_channel(64);
        let (stop, stopping) = oneshot::channel();
        let worker_directory = directory.clone();
        let worker_manifest = manifest.clone();
        let worker_configuration = configuration.clone();
        // 先订阅再取初值；启动期间的后续变化会由 watch 通知补发。
        let mut language = crate::i18n::subscribe();
        let worker_language = *language.borrow_and_update();
        let start = (
            manifest,
            configuration,
            worker_language,
            theme.map(|(id, language)| (id.to_owned(), language)),
        );
        let thread = thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .and_then(|runtime| {
                    runtime.block_on(supervise(
                        directory, start, language, receiver, &sender, &warnings, &wake, stopping,
                    ))
                });
            if let Err(error) = result {
                let _ = sender.try_send(Response::Error(error.to_string()));
                wake.signal();
            }
        });
        Self {
            guid,
            name,
            default_language,
            directory: worker_directory,
            manifest: worker_manifest,
            configuration: worker_configuration.clone(),
            init: worker_configuration,
            requests,
            responses,
            warnings: notices,
            stop,
            thread,
            init_started: Instant::now(),
            last_sent: Instant::now(),
            pending: VecDeque::new(),
            ready: false,
            initializing: false,
            pending_reset: None,
            last_sources: Default::default(),
            generation: None,
            context: 0,
        }
    }

    fn send_init(
        &mut self,
        init: padnorm_plugin_api::Configuration,
        output: &mut OutputFrame,
    ) -> bool {
        if self
            .requests
            .try_send(Request::Init(self.manifest.clone(), init.clone()))
            .is_err()
        {
            return false;
        }
        self.init = init;
        self.ready = false;
        self.initializing = true;
        self.pending_reset = Some(ResetReason::Session);
        self.last_sources.clear();
        self.context += 1;
        self.init_started = Instant::now();
        self.generation = None;
        self.pending.clear();
        *output = OutputFrame::default();
        true
    }

    fn input(&mut self, generation: u64, reset: Option<ResetReason>, input: PluginInput) -> bool {
        // generation 只表示完整会话基线；context 失效不会进入 Session 分支。
        let reset = match self.generation {
            None => Some(ResetReason::Session),
            Some(previous) if previous != generation => Some(ResetReason::Session),
            Some(_) => reset,
        };
        if self
            .requests
            .try_send(Request::Input {
                generation,
                context: self.context,
                reset,
                input,
            })
            .is_err()
        {
            return false;
        }
        self.generation = Some(generation);
        let now = Instant::now();
        self.last_sent = now;
        self.pending.push_back(now);
        true
    }

    fn stop(self) -> thread::JoinHandle<()> {
        let _ = self.stop.send(());
        self.thread
    }
}

/// 主题回调复用插件工作进程和超时回收，不占用窗口线程或依赖手柄连接。
pub(crate) fn load_theme(
    registry: &Registry,
    selection: &padnorm_plugin_api::ControlId,
    language: crate::settings::Language,
) -> io::Result<padnorm_plugin_api::ThemeColors> {
    let index = registry
        .theme_plugin(selection)
        .ok_or_else(|| io::Error::other(i18n!(err_theme_unavailable, selection.id)))?;
    let manifest = &registry.manifests()[index];
    let configuration = registry.configuration(&manifest.guid);
    let worker = Worker::start(
        registry,
        index,
        configuration,
        Wake::new()?,
        Some((&selection.id, language)),
    );
    let result = match worker.responses.recv_timeout(INITIALIZATION_TIMEOUT) {
        Ok(Response::Theme(colors)) => Ok(colors),
        Ok(Response::Error(error)) => Err(io::Error::other(error)),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            Err(io::Error::other(i18n!(err_plugin_initialization_timeout)))
        }
        _ => Err(io::Error::other(i18n!(err_plugin_worker_exited))),
    };
    worker
        .stop()
        .join()
        .map_err(|_| io::Error::other(i18n!(err_plugin_worker_exited)))?;
    result
}

// Job 的关闭仅回收本会话；宿主异常退出时 Windows 同样关闭句柄并终止工作进程。
async fn supervise(
    directory: std::path::PathBuf,
    start: (
        super::Manifest,
        padnorm_plugin_api::Configuration,
        crate::settings::Language,
        Option<(String, crate::settings::Language)>,
    ),
    mut language: tokio::sync::watch::Receiver<crate::settings::Language>,
    mut requests: async_mpsc::Receiver<Request>,
    sender: &SyncSender<Response>,
    warnings: &SyncSender<String>,
    wake: &Wake,
    mut stop: oneshot::Receiver<()>,
) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let pipe = format!(
        r"\\.\pipe\padnorm-plugin-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let server = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&pipe)?;
    let raw_job = unsafe { CreateJobObjectW(null(), null()) };
    if raw_job.is_null() {
        return Err(io::Error::last_os_error());
    }
    let _job = unsafe { OwnedHandle::from_raw_handle(raw_job) };
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if unsafe {
        SetInformationJobObject(
            raw_job,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut command = Command::new(std::env::current_exe()?);
    #[cfg(not(test))]
    command.arg("--plugin-worker").arg(&directory).arg(&pipe);
    #[cfg(test)]
    tests::configure_worker(&mut command, &directory, &pipe);
    let mut child = command
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()?;
    if unsafe { AssignProcessToJobObject(raw_job, child.as_raw_handle()) } == 0 {
        let error = io::Error::last_os_error();
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let result = async {
        tokio::select! {
            result = server.connect() => result?,
            _ = &mut stop => return Ok(()),
            _ = tokio::time::sleep(TIMEOUT) => return Err(io::Error::other(i18n!(err_plugin_pipe_timeout))),
        }
        let (mut reader, mut writer) = tokio::io::split(server);
        let (manifest, init, worker_language, theme) = start;
        if let Some((id, language)) = theme {
            let request = Request::Theme(manifest, init, language, id);
            tokio::time::timeout(TIMEOUT, send_message(&mut writer, &request))
                .await.map_err(io::Error::other)??;
        } else {
            let request = Request::Load(worker_language);
            tokio::time::timeout(TIMEOUT, send_message(&mut writer, &request))
                .await.map_err(io::Error::other)??;
        }
        let (incoming, mut messages) = async_mpsc::channel(256);
        let reading = tokio::spawn(async move {
            loop {
                let response = receive_message::<Response>(&mut reader).await;
                let failed = response.is_err();
                if incoming.send(response).await.is_err() || failed { break; }
            }
        });
        let result = async {
            loop {
                let request = tokio::select! {
                    _ = &mut stop => break,
                    request = requests.recv() => {
                        let Some(request) = request else { break; };
                        request
                    }
                    changed = language.changed() => {
                        changed.map_err(io::Error::other)?;
                        Request::Language(*language.borrow_and_update())
                    }
                    response = messages.recv() => {
                        let response = response.ok_or_else(|| io::Error::other(i18n!(err_plugin_communication_closed)))??;
                        if let Response::Warning(message) = response {
                            // 警告不占用贡献结果队列，过量提示不能挤掉有效输出。
                            if warnings.try_send(message).is_ok() { wake.signal(); }
                        } else {
                            if sender.try_send(response).is_err() { return Err(io::Error::other(i18n!(err_plugin_output_overload))); }
                            wake.signal();
                        }
                        continue;
                    }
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PluginPhase {
    Starting,
    Running,
    Failed(String),
}

pub(crate) struct Runtime {
    pub(crate) wake: Wake,
    workers: Vec<Option<Worker>>,
    /// 输出帧与 workers 同序持有；归并直接借用，不再逐帧克隆。
    /// 无工作进程的槽位恒为默认值。
    outputs: Vec<OutputFrame>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    generation: u64,
    previous: Vec<PluginInput>,
    configuration: Vec<(super::Manifest, std::path::PathBuf, bool)>,
    failures: std::collections::BTreeMap<String, String>,
    dirty: bool,
    started: Vec<String>,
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
            generation: 0,
            previous: Vec::new(),
            configuration: Vec::new(),
            failures: Default::default(),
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

    /// 以 GUID 和目录重用工作进程；全局配置变化只对实际变化的插件重新 Init。
    pub(crate) fn configure(&mut self, registry: &Registry) {
        self.phases_dirty = true;
        let next: Vec<_> = registry
            .manifests
            .iter()
            .enumerate()
            .map(|(index, item)| {
                (
                    item.clone(),
                    registry.directories[index].clone(),
                    registry.enabled(&item.guid)
                        && (!item.buttons.is_empty()
                            || !item.sticks.is_empty()
                            || !item.triggers.is_empty()
                            || item.themes.is_empty()),
                )
            })
            .collect();
        if self.configuration == next
            && self.workers.iter().enumerate().all(|(index, worker)| {
                worker.is_some()
                    || !next[index].2
                    || self.failures.contains_key(&next[index].0.guid)
            })
        {
            self.reconcile_configs(registry);
            return;
        }
        let previous_inputs = std::mem::take(&mut self.previous);
        self.previous = if previous_inputs.is_empty() {
            Vec::new()
        } else {
            next.iter()
                .map(|config| {
                    self.configuration
                        .iter()
                        .position(|item| item.0.guid == config.0.guid)
                        .and_then(|index| previous_inputs.get(index).cloned())
                        .unwrap_or_default()
                })
                .collect()
        };
        let mut previous = std::mem::take(&mut self.workers);
        self.workers = next
            .iter()
            .enumerate()
            .map(|(index, config)| {
                let old = self.configuration.iter().position(|item| item == config);
                if let Some(old) = old {
                    if let Some(worker) = previous[old].take() {
                        return Some(worker);
                    }
                    if self.failures.contains_key(&config.0.guid) {
                        return None;
                    }
                }
                self.failures.remove(&config.0.guid);
                config.2.then(|| {
                    Worker::start(
                        registry,
                        index,
                        registry.configuration(&config.0.guid),
                        self.wake.clone(),
                        None,
                    )
                })
            })
            .collect();
        for worker in previous.into_iter().flatten() {
            self.retiring
                .push((worker.directory.clone(), worker.stop()));
        }
        let previous_outputs = std::mem::take(&mut self.outputs);
        self.outputs = next
            .iter()
            .enumerate()
            .map(|(index, config)| {
                if self.workers[index].is_none() {
                    return OutputFrame::default();
                }
                self.configuration
                    .iter()
                    .position(|item| item.0.guid == config.0.guid)
                    .and_then(|old| previous_outputs.get(old).cloned())
                    .unwrap_or_default()
            })
            .collect();
        self.configuration = next;
        self.failures.retain(|id, _| {
            self.configuration
                .iter()
                .any(|item| &item.0.guid == id && item.2)
        });
        self.reconcile_configs(registry);
        self.dirty = true;
        self.needs_input = true;
    }

    fn reconcile_configs(&mut self, registry: &Registry) {
        let mut changed = false;
        let mut failures = Vec::new();
        for index in 0..self.workers.len() {
            let Some(worker) = self.workers[index].as_mut() else {
                continue;
            };
            let configuration = registry.configuration(&worker.manifest.guid);
            if worker.configuration != configuration {
                worker.configuration = configuration;
                changed = true;
            }
            if !worker.ready && !worker.initializing {
                let init = worker.configuration.clone();
                if worker.send_init(init, &mut self.outputs[index]) {
                    changed = true;
                } else {
                    failures.push(index);
                }
            } else if worker.ready && worker.init != worker.configuration {
                let init = worker.configuration.clone();
                if worker.send_init(init, &mut self.outputs[index]) {
                    changed = true;
                } else {
                    failures.push(index);
                }
            }
        }
        for index in failures {
            self.fail(index, i18n!(err_plugin_input_overload).into());
            changed = true;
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
                .configuration
                .iter()
                .enumerate()
                .filter_map(|(index, (manifest, _, enabled))| {
                    let id = &manifest.guid;
                    if !enabled {
                        return None;
                    }
                    let phase = if let Some(error) = self.failures.get(id) {
                        PluginPhase::Failed(error.clone())
                    } else if self.workers[index]
                        .as_ref()
                        .is_some_and(|worker| worker.ready)
                    {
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

    pub(crate) fn take_started(&mut self) -> Vec<String> {
        std::mem::take(&mut self.started)
    }

    pub(crate) fn stop_directory(
        &mut self,
        directory: &std::path::Path,
    ) -> Vec<thread::JoinHandle<()>> {
        if let Some(index) = self.workers.iter().position(|worker| {
            worker
                .as_ref()
                .is_some_and(|worker| worker.directory == directory)
        }) {
            let worker = self.workers[index].take().expect("已有工作进程");
            self.outputs[index] = OutputFrame::default();
            self.retiring
                .push((worker.directory.clone(), worker.stop()));
            self.dirty = true;
            self.phases_dirty = true;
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

    #[cfg(test)]
    pub(crate) fn reset(&mut self) {
        self.generation += 1;
        self.previous.clear();
        self.outputs.fill(OutputFrame::default());
        for worker in self.workers.iter_mut().flatten() {
            worker.last_sources.clear();
            worker.pending_reset = Some(ResetReason::Session);
        }
    }

    #[cfg(test)]
    pub(crate) fn input(&mut self, frames: Vec<InputFrame>) -> bool {
        self.submit_input(
            frames
                .into_iter()
                .map(|frame| PluginInput {
                    frame,
                    ..PluginInput::default()
                })
                .collect(),
            true,
        )
    }

    pub(crate) fn submit_input(&mut self, frames: Vec<PluginInput>, sampled: bool) -> bool {
        if !sampled && !self.needs_input() && frames == self.previous {
            return false;
        }
        self.needs_input = false;
        let first = self.previous.is_empty();
        // 新帧直接成为下一轮比较的基准；只有就绪插件在发送时才克隆一份。
        self.previous = frames;
        let mut recompute = false;
        for index in 0..self.workers.len() {
            let Some(worker) = self.workers[index].as_mut() else {
                continue;
            };
            let input = &self.previous[index];
            // 未绑定帧不擦除来源；重新绑定时仍能按最后一次有效来源判断交接。
            let source_changed = !first
                && worker.last_sources.iter().any(|(id, previous)| {
                    input
                        .sources
                        .get(id)
                        .is_some_and(|current| current != previous)
                });
            worker.last_sources.extend(
                input
                    .sources
                    .iter()
                    .map(|(id, source)| (id.clone(), source.clone())),
            );
            let reset = if first {
                Some(ResetReason::Session)
            } else {
                source_changed.then_some(ResetReason::InputChanged)
            };
            // Init 只由配置入口投递；就绪前保留首帧需要的 Reset。
            if !worker.ready {
                if worker.pending_reset.is_none() {
                    worker.pending_reset = reset;
                }
                continue;
            }
            let reset = worker.pending_reset.take().or(reset);
            if reset == Some(ResetReason::InputChanged) {
                // 绑定来源交接撤销离散贡献，并让更早的在途结果失效。
                worker.context += 1;
                self.outputs[index].buttons.clear();
                self.outputs[index].triggers.clear();
                recompute = true;
            }
            if !worker.input(self.generation, reset, input.clone()) {
                self.fail(index, i18n!(err_plugin_input_overload).into());
                recompute = true;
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
            for message in worker.warnings.try_iter().take(64) {
                self.diagnostics.push(Diagnostic {
                    plugin: Some(worker.guid.clone()),
                    level: DiagnosticLevel::Warning,
                    message: format!(
                        "{}：{message}",
                        super::localized_text(&worker.name, worker.default_language.as_deref())
                    ),
                });
            }
            // 每轮最多消费一个队列容量，连续补入的结果不能饿死实体输入和停止命令。
            for _ in 0..256 {
                let response = match worker.responses.try_recv() {
                    Ok(response) => response,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        failure = Some(i18n!(err_plugin_worker_exited).into());
                        break;
                    }
                };
                match response {
                    Response::Theme(_) => {
                        failure = Some(i18n!(err_plugin_unexpected_theme).into());
                        break;
                    }
                    Response::Ready => {
                        self.phases_dirty = true;
                        if worker.init != worker.configuration {
                            let init = worker.configuration.clone();
                            if !worker.send_init(init, &mut self.outputs[index]) {
                                failure = Some(i18n!(err_plugin_input_overload).into());
                                break;
                            }
                        } else {
                            worker.ready = true;
                            worker.initializing = false;
                            self.started.push(worker.guid.clone());
                            changed = true;
                        }
                    }
                    Response::Output {
                        generation,
                        context,
                        output,
                    } => {
                        worker.pending.pop_front();
                        if worker.ready
                            && generation == self.generation
                            && context == worker.context
                        {
                            changed |= self.outputs[index] != output;
                            self.outputs[index] = output;
                        }
                    }
                    Response::Update {
                        generation,
                        context,
                        output,
                    } => {
                        if worker.ready
                            && generation == self.generation
                            && context == worker.context
                        {
                            changed |= self.outputs[index] != output;
                            self.outputs[index] = output;
                        }
                    }
                    Response::Error(error) => {
                        failure = Some(error);
                        break;
                    }
                    Response::Warning(message) => self.diagnostics.push(Diagnostic {
                        plugin: Some(worker.guid.clone()),
                        level: DiagnosticLevel::Warning,
                        message: format!(
                            "{}：{message}",
                            super::localized_text(&worker.name, worker.default_language.as_deref())
                        ),
                    }),
                }
            }
            if failure.is_none()
                && ((worker.initializing && worker.init_started.elapsed() > INITIALIZATION_TIMEOUT)
                    || worker
                        .pending
                        .front()
                        .is_some_and(|started| started.elapsed() > TIMEOUT))
            {
                failure = Some(
                    if worker.ready {
                        i18n!(err_plugin_execution_timeout)
                    } else {
                        i18n!(err_plugin_initialization_timeout)
                    }
                    .into(),
                );
            }
            // 无新样本时，每个插件按各自上次发送时间推进，至多保留一份重复输入。
            let replay = (failure.is_none()
                && worker.ready
                && worker.pending.is_empty()
                && repeat_interval.is_some_and(|interval| {
                    worker.generation.is_none() || worker.last_sent.elapsed() >= interval
                }))
            .then(|| self.previous.get(index).cloned())
            .flatten();
            if let Some(input) = replay {
                let reset = worker.pending_reset.take();
                if !worker.input(self.generation, reset, input) {
                    failure = Some(i18n!(err_plugin_input_overload).into());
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

    fn fail(&mut self, index: usize, error: String) {
        if let Some(worker) = self.workers[index].take() {
            self.outputs[index] = OutputFrame::default();
            self.phases_dirty = true;
            self.failures.insert(worker.guid.clone(), error.clone());
            self.diagnostics.push(Diagnostic {
                plugin: Some(worker.guid.clone()),
                level: DiagnosticLevel::Error,
                message: format!(
                    "{}：{error}",
                    super::localized_text(&worker.name, worker.default_language.as_deref())
                ),
            });
            self.retiring
                .push((worker.directory.clone(), worker.stop()));
        }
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
#[path = "../../tests/src/plugins/runtime_test.rs"]
mod tests;
