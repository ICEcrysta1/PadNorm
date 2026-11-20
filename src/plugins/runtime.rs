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
    requests: async_mpsc::Sender<Request>,
    responses: Receiver<Response>,
    warnings: Receiver<String>,
    stop: oneshot::Sender<()>,
    thread: thread::JoinHandle<()>,
    started: Instant,
    last_sent: Instant,
    pending: VecDeque<Instant>,
    ready: bool,
    generation: Option<u64>,
    output: OutputFrame,
}

impl Worker {
    fn start(
        registry: &Registry,
        index: usize,
        wake: Wake,
        theme: Option<(&str, crate::settings::Language)>,
    ) -> Self {
        let directory = registry.directories[index].clone();
        let manifest = registry.manifests[index].clone();
        let configuration = registry.configuration(&manifest.guid);
        let guid = manifest.guid.clone();
        let name = manifest.name.clone();
        let default_language = manifest.default_language.clone();
        let (requests, receiver) = async_mpsc::channel(256);
        let (sender, responses) = mpsc::sync_channel(256);
        let (warnings, notices) = mpsc::sync_channel(64);
        let (stop, stopping) = oneshot::channel();
        let worker_directory = directory.clone();
        let theme = theme.map(|(id, language)| (id.to_owned(), language));
        let thread = thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .and_then(|runtime| {
                    runtime.block_on(supervise(
                        directory,
                        (manifest, configuration, theme),
                        receiver,
                        &sender,
                        &warnings,
                        &wake,
                        stopping,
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
            requests,
            responses,
            warnings: notices,
            stop,
            thread,
            started: Instant::now(),
            last_sent: Instant::now(),
            pending: VecDeque::new(),
            ready: false,
            generation: None,
            output: OutputFrame::default(),
        }
    }

    fn input(&mut self, generation: u64, reset: Option<ResetReason>, input: PluginInput) -> bool {
        if self
            .requests
            .try_send(Request::Input {
                generation,
                reset: match self.generation {
                    None => Some(ResetReason::Session),
                    Some(previous) => {
                        reset.or_else(|| (previous != generation).then_some(ResetReason::Session))
                    }
                },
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
    let worker = Worker::start(
        registry,
        index,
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
        Option<(String, crate::settings::Language)>,
    ),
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
        // 先订阅再取得初值；启动消息始终先发送，期间发生的变化由通知补齐。
        let mut language = crate::i18n::subscribe();
        let current_language = *language.borrow_and_update();
        let start = match start.2 {
            Some((id, language)) => Request::Theme(start.0, start.1, language, id),
            None => Request::Start(start.0, start.1, current_language),
        };
        tokio::time::timeout(TIMEOUT, send_message(&mut writer, &start))
            .await.map_err(io::Error::other)??;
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
    pub(crate) diagnostics: Vec<Diagnostic>,
    generation: u64,
    previous: Vec<PluginInput>,
    configuration: Vec<(
        super::Manifest,
        std::path::PathBuf,
        bool,
        padnorm_plugin_api::Configuration,
    )>,
    failures: std::collections::BTreeMap<String, String>,
    dirty: bool,
    started: Vec<String>,
    needs_input: bool,
    retiring: Vec<(std::path::PathBuf, thread::JoinHandle<()>)>,
}

impl Runtime {
    pub(crate) fn new(registry: &Registry, wake: Wake) -> Self {
        let mut runtime = Self {
            wake,
            workers: Vec::new(),
            diagnostics: Vec::new(),
            generation: 0,
            previous: Vec::new(),
            configuration: Vec::new(),
            failures: Default::default(),
            dirty: false,
            started: Vec::new(),
            needs_input: false,
            retiring: Vec::new(),
        };
        runtime.configure(registry);
        runtime
    }

    /// 以 GUID 和目录重用工作进程；偏好时间更新不会重启脚本，失效脚本也不会自动循环重试。
    pub(crate) fn configure(&mut self, registry: &Registry) {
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
                    registry.configuration(&item.guid),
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
                config
                    .2
                    .then(|| Worker::start(registry, index, self.wake.clone(), None))
            })
            .collect();
        for worker in previous.into_iter().flatten() {
            self.retiring
                .push((worker.directory.clone(), worker.stop()));
        }
        self.configuration = next;
        self.failures.retain(|id, _| {
            self.configuration
                .iter()
                .any(|item| &item.0.guid == id && item.2)
        });
        self.dirty = true;
        self.needs_input = true;
    }

    pub(crate) fn needs_input(&self) -> bool {
        self.needs_input
    }

    pub(crate) fn phases(&self) -> std::collections::BTreeMap<String, PluginPhase> {
        self.configuration
            .iter()
            .enumerate()
            .filter_map(|(index, (manifest, _, enabled, _))| {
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
            .collect()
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
            self.retiring
                .push((worker.directory.clone(), worker.stop()));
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

    pub(crate) fn reset(&mut self) {
        self.generation += 1;
        self.previous.clear();
        for worker in self.workers.iter_mut().flatten() {
            worker.output = OutputFrame::default();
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
        // 按键边沿或绑定来源交接会使迟到结果失效，同一来源的连续采样沿用代次。
        let changed = self.previous.iter().zip(&frames).any(|(a, b)| {
            let (a, b) = (&a.frame, &b.frame);
            a.raw.buttons.iter().any(|(key, a)| {
                b.raw
                    .buttons
                    .get(key)
                    .is_some_and(|b| a.pressed != b.pressed)
            }) || a.controls.buttons.iter().any(|(key, a)| {
                b.controls
                    .buttons
                    .get(key)
                    .is_some_and(|b| a.pressed != b.pressed)
            }) || a.controls.triggers.iter().any(|(key, a)| {
                b.controls
                    .triggers
                    .get(key)
                    .is_some_and(|b| a.pressed != b.pressed)
            }) || a.raw.triggers.iter().any(|(key, a)| {
                b.raw
                    .triggers
                    .get(key)
                    .is_some_and(|b| a.pressed != b.pressed)
            }) || !a
                .binding_config
                .iter()
                .map(|(id, config)| (id, &config.source))
                .eq(b
                    .binding_config
                    .iter()
                    .map(|(id, config)| (id, &config.source)))
        });
        if changed {
            self.generation += 1;
        }
        let reset = if self.previous.is_empty() {
            Some(ResetReason::Session)
        } else if changed {
            Some(ResetReason::InputChanged)
        } else {
            None
        };
        self.previous = frames.clone();
        let mut recompute = changed;
        for (index, input) in frames.into_iter().enumerate() {
            let Some(worker) = self.workers[index].as_mut() else {
                continue;
            };
            // 初始化期间只保留 previous 中的最新快照，不向尚未就绪的会话积压报告。
            if !worker.ready {
                continue;
            }
            if changed {
                // 输入边沿撤销离散贡献，连续摇杆输出等到新结果后替换。
                worker.output.buttons.clear();
                worker.output.triggers.clear();
            }
            if !worker.input(self.generation, reset, input) {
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
                        worker.ready = true;
                        self.started.push(worker.guid.clone());
                    }
                    Response::Output { generation, output } => {
                        worker.pending.pop_front();
                        if generation == self.generation {
                            changed |= worker.output != output;
                            worker.output = output;
                        }
                    }
                    Response::Update { generation, output } => {
                        if generation == self.generation {
                            changed |= worker.output != output;
                            worker.output = output;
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
                && ((!worker.ready && worker.started.elapsed() > INITIALIZATION_TIMEOUT)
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
            if failure.is_none()
                && worker.ready
                && worker.pending.is_empty()
                && repeat_interval.is_some_and(|interval| {
                    worker.generation.is_none() || worker.last_sent.elapsed() >= interval
                })
                && let Some(input) = self.previous.get(index)
                && !worker.input(self.generation, None, input.clone())
            {
                failure = Some(i18n!(err_plugin_input_overload).into());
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

    pub(crate) fn outputs(&self) -> Vec<OutputFrame> {
        self.workers
            .iter()
            .map(|worker| {
                worker
                    .as_ref()
                    .map(|worker| worker.output.clone())
                    .unwrap_or_default()
            })
            .collect()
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
