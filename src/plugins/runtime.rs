//! 设备线程只投递和取回数据；管道等待、Lua 卡死与进程回收不占用设备线程。

use super::{Registry, Request, Response, receive_message, send_message};
use padnorm_plugin_api::{Diagnostic, DiagnosticLevel, InputFrame, OutputFrame, ResetReason};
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

    fn input(&mut self, generation: u64, reset: Option<ResetReason>, input: InputFrame) -> bool {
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
    command.arg("--plugin-worker").arg(&directory).arg(&pipe);
    #[cfg(test)]
    {
        // 真实子进程运行同一执行入口；测试构建由 libtest 的单个测试转交内部入口。
        command = Command::new(std::env::current_exe()?);
        command
            .args([
                "--exact",
                "plugins::runtime::tests::worker_entry",
                "--nocapture",
            ])
            .env("PADNORM_TEST_PLUGIN_DIRECTORY", &directory)
            .env("PADNORM_TEST_PLUGIN_PIPE", &pipe);
    }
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
    previous: Vec<InputFrame>,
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

    pub(crate) fn input(&mut self, frames: Vec<InputFrame>) -> bool {
        self.needs_input = false;
        // 一个代次使按键边沿前的迟到结果失效，模拟摇杆采样不逐帧作废结果。
        let changed = self.previous.iter().zip(&frames).any(|(a, b)| {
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
            })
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
                // 按键边沿只撤销离散贡献，连续摇杆输出保持到新的有效结果到达。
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

    pub(crate) fn poll(&mut self) -> bool {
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
            // 每个插件独立推进停报处理，其他插件的挂起请求不影响本插件的到期时间。
            if failure.is_none()
                && worker.ready
                && worker.pending.is_empty()
                && (worker.generation.is_none()
                    || worker.last_sent.elapsed() >= Duration::from_millis(100))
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
mod tests {
    use super::*;
    use padnorm_plugin_api::{
        ButtonState, ControlDeclaration, Manifest, StickContribution, StickInput,
    };

    #[test]
    fn theme_callbacks_run_without_input_sessions_and_require_a_declared_theme() {
        let (mut registry, directory) = fixture(
            "theme-only",
            r#"
            return { theme = function(id, host)
                assert(id == 'violet')
                assert(host.language == 'ja')
                assert(host.config.dark == true)
                return { background = 0x14151b, blue = 0x919bcc }
            end }
        "#,
        );
        let manifest = &mut registry.manifests[0];
        manifest.buttons.clear();
        manifest.sticks.clear();
        manifest.triggers.clear();
        manifest.themes.push(padnorm_plugin_api::ThemeDeclaration {
            id: "violet".into(),
            name: padnorm_plugin_api::LocalizedText([("en".into(), "Violet".into())].into()),
        });
        let selection = padnorm_plugin_api::ControlId {
            plugin: manifest.guid.clone(),
            id: "violet".into(),
        };
        registry.configurations.insert(
            selection.plugin.clone(),
            padnorm_plugin_api::Configuration {
                fields: vec![padnorm_plugin_api::ConfigField {
                    id: "dark".into(),
                    name: Default::default(),
                    description: Default::default(),
                    control: padnorm_plugin_api::ConfigControl::Toggle { value: true },
                }],
            },
        );
        assert_eq!(registry.themes().count(), 1);
        let runtime = Runtime::new(&registry, Wake::new().unwrap());
        assert!(runtime.workers.iter().all(Option::is_none));
        let colors = load_theme(&registry, &selection, crate::settings::Language::Ja).unwrap();
        assert_eq!(colors.background, Some(0x14151b));
        assert_eq!(colors.blue, Some(0x919bcc));
        assert_eq!(colors.danger, None);
        assert_eq!(colors.success_foreground, None);
        assert_eq!(colors.mapping_icon_foreground, None);
        assert_eq!(colors.controller_foreground, None);
        registry.preferences.insert(
            selection.plugin.clone(),
            crate::plugins::manager::Preference {
                enabled: false,
                last_used: 0,
            },
        );
        assert_eq!(registry.themes().count(), 0);
        assert!(load_theme(&registry, &selection, crate::settings::Language::Ja).is_err());
        registry
            .preferences
            .get_mut(&selection.plugin)
            .unwrap()
            .enabled = true;
        assert_eq!(registry.themes().count(), 1);
        let missing = padnorm_plugin_api::ControlId {
            id: "missing".into(),
            ..selection.clone()
        };
        assert!(load_theme(&registry, &missing, crate::settings::Language::Ja).is_err());
        std::fs::write(
            directory.join("main.lua"),
            "return {theme=function() return {unknown=1} end}",
        )
        .unwrap();
        assert!(load_theme(&registry, &selection, crate::settings::Language::Ja).is_err());
        drop(runtime);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn language_changes_reach_idle_plugin_without_restarting() {
        // 独立进程修改显示语言，避免影响并行测试中的全局文案。
        const ISOLATED: &str = "PADNORM_TEST_LANGUAGE_UPDATES";
        if std::env::var_os(ISOLATED).is_none() {
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "plugins::runtime::tests::language_changes_reach_idle_plugin_without_restarting", "--nocapture"])
                .env(ISOLATED, "1")
                .creation_flags(0x08000000)
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        crate::i18n::set_language(crate::settings::Language::Fr);
        let (mut registry, directory) = fixture(
            "language-updates",
            r#"
            local context
            return {
                init = function(_, host)
                    assert(host.language == 'fr')
                    context = host
                    host.warn('initial:' .. host.language)
                    host.spawn(function()
                        while host.language ~= 'de' do host.sleep(1) end
                        host.warn('task:de')
                    end)
                end,
                language_changed = function(language, host)
                    assert(host == context and host.language == language)
                    host.sleep(1)
                    host.warn('changed:' .. language)
                end,
                reset = function() error('unexpected reset') end,
                process = function() error('unexpected input') end,
                shutdown = function() end,
            }
        "#,
        );
        registry.manifests[0].name =
            serde_saphyr::from_str("{zh-hans: 默认名称, en: English name, fr: Nom français}")
                .unwrap();
        registry.manifests[0].default_language = Some("zh-hans".into());
        registry.manifests[0].buttons[0].name =
            serde_saphyr::from_str("{zh-hans: 默认按钮, fr: Bouton français}").unwrap();
        registry.manifests[0].sticks[0]
            .name
            .0
            .insert("zh-hans".into(), "默认摇杆".into());
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        wait(&mut runtime, |runtime| {
            runtime
                .diagnostics
                .iter()
                .any(|item| item.message.ends_with("initial:fr"))
        });
        assert!(
            runtime
                .diagnostics
                .iter()
                .any(|item| item.message.starts_with("Nom français："))
        );
        let worker = runtime.workers[0].as_ref().unwrap().thread.thread().id();
        crate::i18n::set_language(crate::settings::Language::De);
        wait(&mut runtime, |runtime| {
            ["changed:de", "task:de"].iter().all(|message| {
                runtime
                    .diagnostics
                    .iter()
                    .any(|item| item.message.ends_with(message))
            })
        });
        assert!(
            runtime
                .diagnostics
                .iter()
                .any(|item| item.message == "默认名称：changed:de")
        );
        assert_eq!(
            super::super::localized_text(&registry.manifests[0].name, Some("zh-hans")),
            "默认名称"
        );
        crate::i18n::set_language(crate::settings::Language::Ko);
        wait(&mut runtime, |runtime| {
            runtime
                .diagnostics
                .iter()
                .any(|item| item.message == "默认名称：changed:ko")
        });
        assert_eq!(
            super::super::localized_text(&registry.manifests[0].buttons[0].name, Some("zh-hans")),
            "默认按钮"
        );
        crate::i18n::set_language(crate::settings::Language::En);
        wait(&mut runtime, |runtime| {
            runtime
                .diagnostics
                .iter()
                .any(|item| item.message.ends_with("changed:en"))
        });
        assert_eq!(
            runtime.workers[0].as_ref().unwrap().thread.thread().id(),
            worker
        );
        assert!(
            runtime
                .diagnostics
                .iter()
                .all(|item| item.level == DiagnosticLevel::Warning)
        );
        // 切换后的工作进程必须使用宿主语言产生自身诊断。
        runtime.workers[0]
            .as_ref()
            .unwrap()
            .requests
            .try_send(Request::Start(
                registry.manifests[0].clone(),
                Default::default(),
                crate::settings::Language::ZhHans,
            ))
            .unwrap();
        wait(&mut runtime, |runtime| runtime.workers[0].is_none());
        assert!(
            runtime
                .diagnostics
                .iter()
                .any(|item| item.message.ends_with(i18n!(err_plugin_duplicate_start)))
        );
        drop(runtime);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn reconfiguration_reuses_healthy_workers_and_revokes_disabled_outputs() {
        let script = "local n=0; return {init=function() end,reset=function() n=n+1 end,shutdown=function() end,process=function() return {buttons={action={pressed=true,value=255}},sticks={aim={position={n,0}}}} end}";
        let (mut registry, first) = fixture("managed-first", script);
        let (mut second_registry, second) = fixture("managed-second", script);
        second_registry.manifests[0].id = registry.manifests[0].id.clone();
        second_registry.manifests[0].guid = "00000000-0000-4000-8000-000000000001".into();
        registry
            .register(second_registry.manifests[0].clone())
            .unwrap();
        registry.directories[1] = second.clone();
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        runtime.input(vec![InputFrame::default(); 2]);
        wait(&mut runtime, |runtime| {
            runtime
                .outputs()
                .iter()
                .all(|output| output.buttons.contains_key("action"))
        });
        let survivor = runtime.workers[1].as_ref().unwrap().thread.thread().id();
        assert_eq!(runtime.phases().len(), 2);
        assert_eq!(
            runtime
                .take_started()
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>(),
            registry
                .manifests
                .iter()
                .map(|item| item.guid.clone())
                .collect()
        );
        let original_generation = runtime.generation;
        registry
            .preferences
            .entry("019b6bae-8fc4-49c9-aef2-2e392d022e7e".into())
            .or_default()
            .enabled = false;
        runtime.configure(&registry);
        assert!(runtime.poll());
        assert_eq!(runtime.outputs()[0], OutputFrame::default());
        assert_eq!(
            runtime.workers[1].as_ref().unwrap().thread.thread().id(),
            survivor
        );
        assert!(runtime.needs_input());
        runtime.input(vec![InputFrame::default(); 2]);
        wait(&mut runtime, |runtime| {
            runtime.workers[1].as_ref().unwrap().pending.is_empty()
        });
        assert!(!runtime.needs_input());
        assert_eq!(runtime.generation, original_generation);
        assert_eq!(runtime.outputs()[1].sticks["aim"].position[0], 1.0);
        registry
            .preferences
            .entry("019b6bae-8fc4-49c9-aef2-2e392d022e7e".into())
            .or_default()
            .enabled = true;
        runtime.configure(&registry);
        assert!(runtime.workers[0].is_some());
        assert_eq!(
            runtime.workers[1].as_ref().unwrap().thread.thread().id(),
            survivor
        );
        runtime.input(vec![InputFrame::default(); 2]);
        wait(&mut runtime, |runtime| {
            runtime.outputs()[0].buttons.contains_key("action")
        });
        // 仅更新时间不推进代次、不重启，已就绪状态保持。
        let generation = runtime.generation;
        registry
            .preferences
            .entry("00000000-0000-4000-8000-000000000001".into())
            .or_default()
            .last_used = 1;
        runtime.configure(&registry);
        assert_eq!(runtime.generation, generation);
        // 配置值变化只重建所属插件，其他健康会话保持原线程。
        let previous = runtime.workers[0].as_ref().unwrap().thread.thread().id();
        registry.configurations.insert(
            registry.manifests[0].guid.clone(),
            serde_saphyr::from_str(
                "fields: [{id: enabled, name: {en: 启用}, type: toggle, value: true}]\n",
            )
            .unwrap(),
        );
        runtime.configure(&registry);
        assert_ne!(
            runtime.workers[0].as_ref().unwrap().thread.thread().id(),
            previous
        );
        assert_eq!(
            runtime.workers[1].as_ref().unwrap().thread.thread().id(),
            survivor
        );
        let waiting = runtime.stop_directory(&first);
        assert!(!waiting.is_empty());
        assert_eq!(runtime.outputs()[0], OutputFrame::default());
        assert_eq!(
            runtime.workers[1].as_ref().unwrap().thread.thread().id(),
            survivor
        );
        for worker in waiting {
            worker.join().unwrap();
        }
        std::fs::write(first.join("main.lua"), "return {init=function() error('same-id failure') end,reset=function() end,process=function() return {} end,shutdown=function() end}").unwrap();
        registry.manifests[0]
            .name
            .0
            .insert("en".into(), "初始化失败的同ID插件".into());
        runtime.configure(&registry);
        wait(&mut runtime, |runtime| runtime.workers[0].is_none());
        assert_eq!(
            runtime.workers[1].as_ref().unwrap().thread.thread().id(),
            survivor
        );
        assert!(matches!(
            runtime.phases()[&registry.manifests[0].guid],
            PluginPhase::Failed(_)
        ));
        assert_eq!(
            runtime.phases()[&registry.manifests[1].guid],
            PluginPhase::Running
        );
        assert!(runtime.diagnostics.iter().any(|item| {
            item.plugin.as_ref() == Some(&registry.manifests[0].guid)
                && item.level == DiagnosticLevel::Error
                && item.message.contains("same-id failure")
        }));
        runtime.configure(&registry);
        assert!(runtime.workers[0].is_none());
        drop(runtime);
        std::fs::remove_dir_all(first).unwrap();
        std::fs::remove_dir_all(second).unwrap();
    }

    #[test]
    fn duplicate_source_keeps_running_owner_but_cold_start_rejects_both() {
        let script = "return {init=function() end,reset=function() end,shutdown=function() end,process=function() return {buttons={action={pressed=true,value=255}}} end}";
        for (original_source, new_source) in [("offline", "online"), ("online", "offline")] {
            let (fixture, root) = fixture("duplicate-source", script);
            let library = root.join("plugins");
            let original = library.join(original_source).join("original");
            std::fs::create_dir_all(&original).unwrap();
            let manifest = serde_saphyr::to_string(&fixture.manifests[0]).unwrap();
            std::fs::write(original.join("manifest.yaml"), &manifest).unwrap();
            std::fs::copy(root.join("main.lua"), original.join("main.lua")).unwrap();
            let registry = Registry::load(&library).unwrap();
            let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
            runtime.input(vec![InputFrame::default()]);
            wait(&mut runtime, |runtime| {
                runtime.outputs()[0].buttons.contains_key("action")
            });
            let owner = runtime.workers[0].as_ref().unwrap().thread.thread().id();
            let duplicate = library.join(new_source).join("new");
            std::fs::create_dir_all(&duplicate).unwrap();
            std::fs::write(duplicate.join("manifest.yaml"), &manifest).unwrap();
            std::fs::copy(root.join("main.lua"), duplicate.join("main.lua")).unwrap();
            let refreshed = registry.reload(&library).unwrap();
            assert_eq!(refreshed.manifests().len(), 1);
            assert_eq!(refreshed.directories[0], original);
            assert!(
                !refreshed
                    .entries()
                    .iter()
                    .find(|entry| entry.directory == duplicate)
                    .unwrap()
                    .is_registered()
            );
            runtime.configure(&refreshed);
            assert_eq!(
                runtime.workers[0].as_ref().unwrap().thread.thread().id(),
                owner
            );
            assert!(runtime.outputs()[0].buttons["action"].pressed);
            let cold_start = Registry::load(&library).unwrap();
            assert!(cold_start.manifests().is_empty());
            assert!(
                cold_start
                    .entries()
                    .iter()
                    .all(|entry| !entry.is_registered())
            );
            assert!(
                Runtime::new(&cold_start, Wake::new().unwrap())
                    .workers
                    .is_empty()
            );
            drop(runtime);
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn worker_entry() {
        if let (Some(directory), Some(pipe)) = (
            std::env::var_os("PADNORM_TEST_PLUGIN_DIRECTORY"),
            std::env::var_os("PADNORM_TEST_PLUGIN_PIPE"),
        ) {
            super::super::worker::run(
                std::path::Path::new(&directory),
                std::path::Path::new(&pipe),
            )
            .unwrap();
        }
    }

    #[test]
    fn external_passthrough_example_registers_and_preserves_input_states() {
        use padnorm_plugin_api::{Button, ControlId, TriggerContribution};
        let source =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/passthrough_example");
        let root = std::env::temp_dir().join(format!("padnorm-example-{}", std::process::id()));
        let directory = root.join("offline/installed-example");
        std::fs::create_dir_all(&directory).unwrap();
        for file in ["manifest.yaml", "config.yaml", "main.lua", "icon.png"] {
            std::fs::copy(source.join(file), directory.join(file)).unwrap();
        }
        let mut registry = Registry::load(&root).unwrap();
        assert_eq!(registry.manifests().len(), 1);
        assert_eq!(
            registry.manifests()[0].name.get("zh-hans", "en"),
            "直通示例"
        );
        assert_eq!(
            registry.entries()[0].manifest.as_ref().unwrap().version,
            "0.1.0"
        );
        assert!(
            !registry.entries()[0]
                .manifest
                .as_ref()
                .unwrap()
                .description
                .is_empty()
        );
        let key = ControlId {
            plugin: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
            id: "passthrough".into(),
        };
        let button = registry.resolve_button(&key).unwrap();
        assert_eq!(button.key(&registry), key);
        assert_eq!(
            registry.manifests()[0].buttons[0].name.get("zh-hans", "en"),
            "直通按钮"
        );
        assert!(
            registry
                .resolve_stick(&ControlId {
                    plugin: key.plugin.clone(),
                    id: "stick".into()
                })
                .is_some()
        );
        assert!(
            registry
                .resolve_trigger(&ControlId {
                    plugin: key.plugin.clone(),
                    id: "trigger".into()
                })
                .is_some()
        );

        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        for (pressed, value) in [(false, 0), (true, 255), (true, 73), (false, 73), (false, 0)] {
            let expected = ButtonState { pressed, value };
            let mut input = InputFrame::default();
            input
                .controls
                .buttons
                .insert("passthrough".into(), expected);
            input.controls.sticks.insert(
                "stick".into(),
                StickInput {
                    position: [0.123456789012345, -1.0],
                },
            );
            input.controls.triggers.insert("trigger".into(), expected);
            // 原始快照故意使用不同的状态，确认示例直通的是实际绑定输入。
            input.raw.buttons.insert(
                Button::North,
                ButtonState {
                    pressed: !pressed,
                    value: 201,
                },
            );
            runtime.input(vec![input]);
            wait(&mut runtime, |runtime| {
                runtime.outputs()[0].buttons.get("passthrough") == Some(&expected)
            });
            assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
            assert_eq!(runtime.outputs()[0].buttons.len(), 1);
            assert_eq!(runtime.outputs()[0].sticks["stick"].position, [0.0, 0.0]);
            assert_eq!(
                runtime.outputs()[0].triggers["trigger"],
                TriggerContribution {
                    pressed,
                    value,
                    delta: 0.0
                }
            );
        }
        // 实际示例覆盖配置传入 Lua、按钮门控以及数值配置生效。
        let guid = registry.manifests[0].guid.clone();
        let mut configuration = registry.configuration(&guid);
        assert_eq!(configuration.fields.len(), 4);
        assert_eq!(
            serde_saphyr::from_str::<padnorm_plugin_api::Configuration>(
                &serde_saphyr::to_string(&configuration).unwrap()
            )
            .unwrap(),
            configuration
        );
        configuration.fields[1].control = padnorm_plugin_api::ConfigControl::Toggle { value: true };
        if let padnorm_plugin_api::ConfigControl::Slider { value, .. } =
            &mut configuration.fields[2].control
        {
            *value = 50.0;
        }
        registry
            .configurations
            .insert(guid.clone(), configuration.clone());
        runtime.configure(&registry);
        let mut input = InputFrame::default();
        input.controls.triggers.insert(
            "trigger".into(),
            ButtonState {
                pressed: true,
                value: 200,
            },
        );
        input.raw.buttons.insert(
            Button::South,
            ButtonState {
                pressed: false,
                value: 0,
            },
        );
        runtime.input(vec![input.clone()]);
        wait(&mut runtime, |runtime| {
            runtime.workers[0]
                .as_ref()
                .is_some_and(|worker| worker.ready && worker.pending.is_empty())
        });
        assert_eq!(runtime.outputs()[0], OutputFrame::default());
        input.raw.buttons.insert(
            Button::South,
            ButtonState {
                pressed: true,
                value: 255,
            },
        );
        runtime.input(vec![input]);
        wait(&mut runtime, |runtime| {
            runtime.outputs()[0].triggers.contains_key("trigger")
        });
        assert_eq!(runtime.outputs()[0].triggers["trigger"].delta, -100.0);
        // 可选按钮未设置时仍保持会话运行，并拒绝产生门控贡献。
        configuration.fields[3].control = padnorm_plugin_api::ConfigControl::Button { value: None };
        registry
            .configurations
            .insert(guid.clone(), configuration.clone());
        runtime.configure(&registry);
        runtime.input(vec![InputFrame::default()]);
        wait(&mut runtime, |runtime| {
            runtime.workers[0].is_none()
                || runtime.workers[0]
                    .as_ref()
                    .is_some_and(|worker| worker.ready && worker.pending.is_empty())
        });
        assert!(runtime.workers[0].is_some(), "{:?}", runtime.diagnostics);
        assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
        assert_eq!(runtime.outputs()[0], OutputFrame::default());
        configuration.fields[0].control =
            padnorm_plugin_api::ConfigControl::Toggle { value: false };
        registry.configurations.insert(guid, configuration);
        runtime.configure(&registry);
        runtime.input(vec![InputFrame::default()]);
        wait(&mut runtime, |runtime| {
            runtime.workers[0]
                .as_ref()
                .is_some_and(|worker| worker.ready && worker.pending.is_empty())
        });
        assert_eq!(runtime.outputs()[0], OutputFrame::default());
        drop(runtime);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn job_owner_entry() {
        let Some(directory) = std::env::var_os("PADNORM_TEST_JOB_DIRECTORY") else {
            return;
        };
        let directory = std::path::PathBuf::from(directory);
        let mut registry = Registry::default();
        registry
            .register(
                serde_saphyr::from_str(
                    &std::fs::read_to_string(directory.join("manifest.yaml")).unwrap(),
                )
                .unwrap(),
            )
            .unwrap();
        registry.directories[0] = directory.clone();
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        runtime.input(vec![InputFrame::default()]);
        wait(&mut runtime, |runtime| {
            runtime.workers[0]
                .as_ref()
                .is_some_and(|worker| worker.ready)
        });
        std::fs::write(directory.join("owner-ready"), "ready").unwrap();
        loop {
            runtime.poll();
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn parent_termination_closes_job_and_reaps_worker() {
        use windows_sys::Win32::{
            Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
            System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        };
        let (registry, directory) = fixture(
            "job",
            r#"
            local ffi = require('ffi')
            ffi.cdef('unsigned long GetCurrentProcessId(void);')
            local kernel = ffi.load('kernel32')
            return {
                init = function()
                    local file = assert(io.open(os.getenv('PADNORM_TEST_JOB_DIRECTORY') .. '/worker-pid', 'w'))
                    file:write(tostring(tonumber(kernel.GetCurrentProcessId()))); file:close()
                end,
                reset = function() end,
                process = function() return {} end,
                shutdown = function() end,
            }
        "#,
        );
        std::fs::write(
            directory.join("manifest.yaml"),
            serde_saphyr::to_string(&registry.manifests[0]).unwrap(),
        )
        .unwrap();
        let owner = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "plugins::runtime::tests::job_owner_entry",
                "--nocapture",
            ])
            .env("PADNORM_TEST_JOB_DIRECTORY", &directory)
            .creation_flags(0x08000000)
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        struct Owner(std::process::Child);
        impl Drop for Owner {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut owner = Owner(owner);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !directory.join("owner-ready").exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(directory.join("owner-ready").exists());
        let pid = std::fs::read_to_string(directory.join("worker-pid"))
            .unwrap()
            .parse::<u32>()
            .unwrap();
        let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!raw.is_null());
        let worker = unsafe { OwnedHandle::from_raw_handle(raw) };
        assert_eq!(
            unsafe { WaitForSingleObject(worker.as_raw_handle(), 0) },
            WAIT_TIMEOUT
        );
        owner.0.kill().unwrap();
        owner.0.wait().unwrap();
        assert_eq!(
            unsafe { WaitForSingleObject(worker.as_raw_handle(), 1000) },
            WAIT_OBJECT_0
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn background_native_hang_and_script_errors_revoke_cached_outputs() {
        use windows_sys::Win32::{
            Foundation::WAIT_OBJECT_0,
            System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        };
        let (registry, directory) = fixture(
            "native-hang",
            r#"
            local ffi = require('ffi')
            ffi.cdef('void Sleep(unsigned long); unsigned long GetCurrentProcessId(void);')
            local kernel = ffi.load('kernel32')
            return {
                init = function()
                    local f = assert(io.open(os.getenv('PADNORM_TEST_PLUGIN_DIRECTORY') .. '/pid', 'w'))
                    f:write(tostring(tonumber(kernel.GetCurrentProcessId()))); f:close()
                end,
                reset = function(_, host) host.spawn(function() host.sleep(20); kernel.Sleep(10000) end) end,
                process = function() return { buttons = { action = { pressed = true, value = 255 } } } end,
                shutdown = function() end,
            }
        "#,
        );
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        runtime.input(vec![InputFrame::default()]);
        wait(&mut runtime, |runtime| {
            runtime.outputs()[0]
                .buttons
                .get("action")
                .is_some_and(|button| button.pressed)
        });
        let pid = std::fs::read_to_string(directory.join("pid"))
            .unwrap()
            .parse::<u32>()
            .unwrap();
        let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!raw.is_null());
        let process = unsafe { OwnedHandle::from_raw_handle(raw) };
        wait(&mut runtime, |runtime| runtime.workers[0].is_none());
        assert_eq!(
            unsafe { WaitForSingleObject(process.as_raw_handle(), 1000) },
            WAIT_OBJECT_0
        );
        assert_eq!(runtime.outputs()[0], OutputFrame::default());
        assert!(
            runtime
                .diagnostics
                .iter()
                .any(|error| error.message.contains("执行超时"))
        );
        drop(runtime);
        thread::sleep(Duration::from_millis(250));
        for script in [
            "return {init=function() error('init failure') end, reset=function() end, process=function() return {} end, shutdown=function() end}",
            "return {init=function() end, reset=function() end, process=function() return {sticks={aim={position='invalid'}}} end, shutdown=function() end}",
            "return {init=function() end, reset=function(_,h) h.spawn(function() h.sleep(10); error('task failure') end) end, process=function() return {} end, shutdown=function() end}",
        ] {
            std::fs::write(directory.join("main.lua"), script).unwrap();
            let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
            runtime.input(vec![InputFrame::default()]);
            wait(&mut runtime, |runtime| runtime.workers[0].is_none());
            assert!(!runtime.diagnostics.is_empty());
            assert_eq!(runtime.outputs()[0], OutputFrame::default());
            drop(runtime);
            thread::sleep(Duration::from_millis(250));
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    fn fixture(name: &str, script: &str) -> (Registry, std::path::PathBuf) {
        let directory =
            std::env::temp_dir().join(format!("padnorm-process-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("main.lua"), script).unwrap();
        let mut registry = Registry::default();
        registry
            .register(Manifest {
                id: name.into(),
                guid: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
                name: padnorm_plugin_api::LocalizedText([("en".into(), name.into())].into()),
                version: String::new(),
                author: String::new(),
                description: Default::default(),
                default_language: None,
                files: Vec::new(),
                logo: None,
                config: None,
                buttons: vec![ControlDeclaration {
                    id: "action".into(),
                    name: padnorm_plugin_api::LocalizedText([("en".into(), "按钮".into())].into()),
                    icon: None,
                }],
                sticks: vec![ControlDeclaration {
                    id: "aim".into(),
                    name: padnorm_plugin_api::LocalizedText([("en".into(), "摇杆".into())].into()),
                    icon: None,
                }],
                triggers: vec![],
                themes: vec![],
            })
            .unwrap();
        registry.directories[0] = directory.clone();
        (registry, directory)
    }

    #[test]
    fn slow_initialization_uses_latest_input_without_filling_queues() {
        let (registry, directory) = fixture(
            "slow-init",
            r#"
            local ffi = require('ffi')
            ffi.cdef('void Sleep(unsigned long);')
            local kernel = ffi.load('kernel32')
            local baseline, calls = 0, 0
            return {
                init = function(_, host)
                    local f = assert(io.open(host.directory .. '/loading', 'w'))
                    f:close()
                    kernel.Sleep(2500)
                end,
                reset = function(input, _, reason)
                    assert(reason == 'session')
                    baseline = input.controls.sticks.aim.position[1]
                end,
                process = function(input)
                    calls = calls + 1
                    return {
                        buttons = {action = input.controls.buttons.action},
                        sticks = {aim = {position = {baseline, calls}}},
                    }
                end,
                shutdown = function() end,
            }
            "#,
        );
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        wait(&mut runtime, |_| directory.join("loading").exists());
        for index in 0..2048 {
            let mut input = InputFrame::default();
            input.controls.buttons.insert(
                "action".into(),
                ButtonState {
                    pressed: index % 2 == 0,
                    value: if index % 2 == 0 { 255 } else { 0 },
                },
            );
            input.controls.sticks.insert(
                "aim".into(),
                StickInput {
                    position: [index as f64 / 2048.0, 0.0],
                },
            );
            if index == 1024 {
                runtime.reset();
            }
            runtime.input(vec![input]);
            runtime.poll();
            assert!(runtime.workers[0].is_some(), "{:?}", runtime.diagnostics);
        }
        let worker = runtime.workers[0].as_ref().unwrap();
        assert!(!worker.ready);
        assert!(worker.pending.is_empty());
        assert!(worker.generation.is_none());
        wait(&mut runtime, |runtime| {
            runtime.outputs()[0].sticks.contains_key("aim")
        });
        let output = &runtime.outputs()[0];
        assert_eq!(output.sticks["aim"].position, [2047.0 / 2048.0, 1.0]);
        assert!(!output.buttons["action"].pressed);
        assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
        drop(runtime);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn warnings_keep_plugin_output_and_initialization_errors_reject_it() {
        let (registry, directory) = fixture(
            "diagnostics",
            r#"
            return {
                init=function(_, host)
                    for i = 1, 512 do host.warn('init warning') end
                end,
                reset=function(_, host)
                    host.spawn(function() host.sleep(10); host.warn('async warning') end)
                end,
                process=function() return {sticks={aim={position={0.5, 0.0}}}} end,
                shutdown=function() end,
            }
        "#,
        );
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        runtime.input(vec![InputFrame::default()]);
        wait(&mut runtime, |runtime| {
            runtime.diagnostics.len() >= 2 && runtime.outputs()[0].sticks.contains_key("aim")
        });
        assert!(
            runtime.diagnostics.iter().all(|diagnostic| diagnostic.level
                == DiagnosticLevel::Warning
                && diagnostic.plugin.as_deref() == Some("019b6bae-8fc4-49c9-aef2-2e392d022e7e"))
        );
        assert_eq!(runtime.outputs()[0].sticks["aim"].position, [0.5, 0.0]);
        assert!(runtime.workers[0].is_some());
        drop(runtime);
        std::fs::write(directory.join("main.lua"), "return {init=function(_, host) host.error('init rejected') end, reset=function() end, process=function() return {} end, shutdown=function() end}").unwrap();
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        runtime.input(vec![InputFrame::default()]);
        wait(&mut runtime, |runtime| runtime.workers[0].is_none());
        assert!(
            runtime
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.level == DiagnosticLevel::Error
                    && diagnostic.plugin.as_deref()
                        == Some("019b6bae-8fc4-49c9-aef2-2e392d022e7e")
                    && diagnostic.message.contains("init rejected"))
        );
        assert_eq!(runtime.outputs()[0], OutputFrame::default());
        drop(runtime);
        std::fs::remove_dir_all(directory).unwrap();
    }

    fn wait(runtime: &mut Runtime, condition: impl Fn(&Runtime) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            runtime.wake.clear();
            runtime.poll();
            if condition(runtime) {
                return;
            }
            thread::sleep(Duration::from_millis(2));
        }
        panic!("插件测试等待超时：{:?}", runtime.diagnostics);
    }

    #[test]
    fn stalled_plugin_does_not_delay_another_plugins_idle_release() {
        let (mut registry, slow_directory) = fixture(
            "heartbeat-slow",
            r#"
            local ffi = require('ffi')
            ffi.cdef('void Sleep(unsigned long);')
            local kernel = ffi.load('kernel32')
            local release
            return {
                init = function(_, host) release = host.directory .. '/release' end,
                reset = function() end,
                process = function()
                    while true do
                        local file = io.open(release, 'r')
                        if file then file:close(); break end
                        kernel.Sleep(5)
                    end
                    return {}
                end,
                shutdown = function() end,
            }
        "#,
        );
        let (mut fast, fast_directory) = fixture(
            "heartbeat-fast",
            r#"
            local first
            return {
                init = function() end,
                reset = function() first = nil end,
                process = function(_, now_ms)
                    first = first or now_ms
                    local down = now_ms - first < 150
                    return {buttons = {action = {pressed = down, value = down and 255 or 0}}}
                end,
                shutdown = function() end,
            }
        "#,
        );
        fast.manifests[0].guid = "00000000-0000-4000-8000-000000000001".into();
        fast.manifests[0].id = registry.manifests[0].id.clone();
        registry.register(fast.manifests[0].clone()).unwrap();
        registry.directories[1] = fast_directory.clone();
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        wait(&mut runtime, |runtime| {
            runtime
                .workers
                .iter()
                .all(|worker| worker.as_ref().is_some_and(|worker| worker.ready))
        });
        runtime.input(vec![InputFrame::default(); 2]);
        wait(&mut runtime, |runtime| {
            runtime.outputs()[1]
                .buttons
                .get("action")
                .is_some_and(|state| state.pressed)
        });
        let started = Instant::now();
        wait(&mut runtime, |runtime| {
            runtime.outputs()[1]
                .buttons
                .get("action")
                .is_some_and(|state| !state.pressed)
        });
        assert!(
            runtime.diagnostics.is_empty(),
            "正常插件应在慢插件仍阻塞时撤销输出：{:?}",
            runtime.diagnostics
        );
        assert!(
            runtime.workers[0]
                .as_ref()
                .is_some_and(|worker| !worker.pending.is_empty())
        );
        assert_eq!(runtime.outputs()[0], OutputFrame::default());
        eprintln!(
            "慢插件保持阻塞时，正常插件在 {:?} 后通过心跳释放",
            started.elapsed()
        );
        std::fs::write(slow_directory.join("release"), "release").unwrap();
        wait(&mut runtime, |runtime| {
            runtime.workers[0]
                .as_ref()
                .is_some_and(|worker| worker.pending.is_empty())
        });
        drop(runtime);
        std::fs::remove_dir_all(slow_directory).unwrap();
        std::fs::remove_dir_all(fast_directory).unwrap();
    }

    #[test]
    fn input_edges_preserve_sticks_and_distinguish_session_resets() {
        use padnorm_plugin_api::{Button, StickMix};
        let (mut registry, directory) = fixture(
            "reset-reasons",
            r#"
            local baseline, changes
            return {
                init = function() end,
                reset = function(input, host, reason)
                    if reason == 'session' then
                        baseline = input.controls.sticks.aim.position[1]
                        changes = 0
                    else
                        assert(reason == 'input_changed')
                        changes = changes + 1
                    end
                end,
                process = function(input)
                    return { sticks = { aim = { position = {baseline, changes / 10}, mix = 'replace' } } }
                end,
                shutdown = function() end,
            }
        "#,
        );
        registry
            .preferences
            .entry("019b6bae-8fc4-49c9-aef2-2e392d022e7e".into())
            .or_default()
            .enabled = false;
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        let mut input = InputFrame::default();
        input.controls.sticks.insert(
            "aim".into(),
            StickInput {
                position: [0.25, 0.0],
            },
        );
        input
            .raw
            .buttons
            .insert(Button::South, ButtonState::default());
        input
            .controls
            .triggers
            .insert("trigger".into(), ButtonState::default());
        runtime.input(vec![input.clone()]);
        // 运行中启用插件，首帧同时出现按键边沿，仍必须先建立会话基线。
        registry
            .preferences
            .get_mut("019b6bae-8fc4-49c9-aef2-2e392d022e7e")
            .unwrap()
            .enabled = true;
        runtime.configure(&registry);
        input.raw.buttons.get_mut(&Button::South).unwrap().pressed = true;
        runtime.input(vec![input.clone()]);
        wait(&mut runtime, |runtime| {
            runtime.outputs()[0].sticks.contains_key("aim")
        });
        let first = runtime.outputs()[0].sticks["aim"];
        assert_eq!(first.mix, StickMix::Replace);
        assert_eq!(first.position, [0.25, 0.0]);

        input.controls.sticks.get_mut("aim").unwrap().position[0] = 0.8;
        runtime.input(vec![input.clone()]);
        wait(&mut runtime, |runtime| {
            runtime.workers[0].as_ref().unwrap().pending.is_empty()
        });
        assert_eq!(runtime.outputs()[0].sticks["aim"], first);
        input.raw.buttons.get_mut(&Button::South).unwrap().pressed = false;
        assert!(runtime.input(vec![input.clone()]));
        assert_eq!(
            runtime.outputs()[0].sticks["aim"],
            first,
            "输入边沿不得先撤销连续轴贡献"
        );
        wait(&mut runtime, |runtime| {
            runtime.outputs()[0].sticks["aim"].position == [0.25, 0.1]
        });
        input.controls.triggers.get_mut("trigger").unwrap().pressed = true;
        runtime.input(vec![input.clone()]);
        wait(&mut runtime, |runtime| {
            runtime.outputs()[0].sticks["aim"].position == [0.25, 0.2]
        });

        runtime.reset();
        assert_eq!(runtime.outputs()[0], OutputFrame::default());
        runtime.input(vec![input]);
        wait(&mut runtime, |runtime| {
            runtime.outputs()[0]
                .sticks
                .get("aim")
                .is_some_and(|stick| stick.position == [0.8, 0.0])
        });
        assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
        drop(runtime);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn process_async_reset_and_complete_frames() {
        let (registry, directory) = fixture(
            "async",
            r#"
            assert(jit.status())
            local ready = false
            return {
                init = function() end,
                reset = function(input, host)
                    ready = false
                    if input.controls.buttons.action.pressed then
                        host.spawn(function()
                            host.sleep(30)
                            ready = true
                            host.request_update()
                        end)
                    end
                end,
                process = function(input)
                    return { buttons = { action = { pressed = ready, value = ready and 255 or 0 } }, sticks = { aim = { position = { 0.123456789012345, -0.876543210987654 } } } }
                end,
                shutdown = function()
                    local f = assert(io.open(os.getenv('PADNORM_TEST_PLUGIN_DIRECTORY') .. '/shutdown', 'w'))
                    f:write('done'); f:close()
                end,
            }
        "#,
        );
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        wait(&mut runtime, |runtime| {
            runtime.workers[0]
                .as_ref()
                .is_some_and(|worker| worker.ready)
        });
        let mut input = InputFrame::default();
        input.controls.buttons.insert(
            "action".into(),
            ButtonState {
                pressed: true,
                value: 255,
            },
        );
        runtime.input(vec![input.clone()]);
        let generation = runtime.generation;
        input.controls.buttons.get_mut("action").unwrap().value = 100;
        assert!(!runtime.input(vec![input.clone()]));
        assert_eq!(runtime.generation, generation, "仅模拟行程变化不得取消任务");
        wait(&mut runtime, |runtime| {
            runtime.outputs()[0]
                .buttons
                .get("action")
                .is_some_and(|state| state.pressed)
        });
        assert_eq!(
            runtime.outputs()[0].sticks["aim"],
            StickContribution {
                position: [0.123456789012345, -0.876543210987654],
                ..Default::default()
            }
        );
        input
            .controls
            .buttons
            .insert("action".into(), ButtonState::default());
        assert!(runtime.input(vec![input.clone()]));
        assert!(runtime.outputs()[0].buttons.is_empty());
        wait(&mut runtime, |runtime| {
            runtime.workers[0]
                .as_ref()
                .is_some_and(|worker| worker.pending.is_empty())
        });
        assert!(!runtime.outputs()[0].buttons["action"].pressed);
        // 按下后立即释放，旧定时任务不能再次恢复输出。
        input.controls.buttons.get_mut("action").unwrap().pressed = true;
        runtime.input(vec![input.clone()]);
        input.controls.buttons.get_mut("action").unwrap().pressed = false;
        runtime.input(vec![input]);
        wait(&mut runtime, |runtime| {
            runtime.workers[0]
                .as_ref()
                .is_some_and(|worker| worker.pending.is_empty())
        });
        thread::sleep(Duration::from_millis(60));
        runtime.poll();
        assert!(!runtime.outputs()[0].buttons["action"].pressed);
        assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
        drop(runtime);
        let deadline = Instant::now() + Duration::from_secs(1);
        while !directory.join("shutdown").exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            std::fs::read_to_string(directory.join("shutdown")).unwrap(),
            "done"
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn jit_infinite_loop_and_overload_revoke_without_blocking_host() {
        let (registry, directory) = fixture(
            "hang",
            "return { init=function() end, reset=function() end, process=function() local x=0; while true do x=x+1 end end, shutdown=function() end }",
        );
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        wait(&mut runtime, |runtime| {
            runtime.workers[0]
                .as_ref()
                .is_some_and(|worker| worker.ready)
        });
        let started = Instant::now();
        runtime.input(vec![InputFrame::default()]);
        assert!(started.elapsed() < Duration::from_millis(100));
        wait(&mut runtime, |runtime| runtime.workers[0].is_none());
        assert!(
            runtime
                .diagnostics
                .iter()
                .any(|error| error.message.contains("执行超时")),
            "{:?}",
            runtime.diagnostics
        );
        assert_eq!(runtime.outputs()[0], OutputFrame::default());
        drop(runtime);
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        wait(&mut runtime, |runtime| {
            runtime.workers[0]
                .as_ref()
                .is_some_and(|worker| worker.ready)
        });
        for _ in 0..2048 {
            let recompute = runtime.input(vec![InputFrame::default()]);
            if runtime.workers[0].is_none() {
                assert!(recompute, "投递过载也必须通知设备撤销旧输出");
                break;
            }
        }
        assert!(runtime.workers[0].is_none());
        assert!(
            runtime
                .diagnostics
                .iter()
                .any(|error| error.message.contains("过载"))
        );
        drop(runtime);
        thread::sleep(Duration::from_millis(250));
        std::fs::remove_dir_all(directory).unwrap();
    }
}
