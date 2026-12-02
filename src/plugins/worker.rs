//! 同一可执行文件的插件工作进程，私有通信通道独立于标准输入输出。

use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::time::Instant;

use padnorm_i18n::message;
use padnorm_platform::process::connect_worker;
use tokio::sync::mpsc;

use super::lua::Notification;
use super::lua::Session;
use super::protocol::ipc::Request;
use super::protocol::ipc::Response;
use super::protocol::ipc::WorkerEvent;
use super::protocol::ipc::receive_message;
use super::protocol::ipc::send_message;

pub(crate) fn run_if_requested() -> io::Result<bool> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new("--plugin-worker")) {
        return Ok(false);
    }
    let directory = args
        .next()
        .ok_or_else(|| io::Error::other(message::err_plugin_worker_directory()))?;
    let endpoint = args
        .next()
        .ok_or_else(|| io::Error::other(message::err_plugin_worker_endpoint()))?;
    run(Path::new(&directory), &endpoint)?;
    Ok(true)
}

pub(super) fn run(directory: &Path, endpoint: &OsStr) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    tokio::task::LocalSet::new().block_on(&runtime, async {
        let connection = connect_worker(endpoint)?;
        let (mut reader, mut writer) = tokio::io::split(connection);
        let (sender, mut commands) = mpsc::channel(256);
        // 独立读取任务保留半包；重算或任务完成不会取消正在解码的一条消息。
        let reading = tokio::task::spawn_local(async move {
            loop {
                let message = receive_message(&mut reader).await;
                let failed = message.is_err();
                if sender.send(message).await.is_err() || failed { break; }
            }
        });
        let result: Result<(), Box<dyn std::error::Error>> = async {
            let (manifest, mut configuration) = match commands.recv().await {
                Some(Ok(Request::Theme(manifest, configuration, language, id))) => {
                    crate::settings::set_language(language);
                    if !manifest.themes.iter().any(|theme| theme.id == id) {
                        return Err(message::err_theme_unavailable(&id).into());
                    }
                    let session = Session::load(directory)?;
                    let colors = session.theme(&id, &configuration, language).await?;
                    send_message(&mut writer, &Response::Event(WorkerEvent::Theme(Box::new(colors)))).await?;
                    return Ok(());
                }
                Some(Ok(Request::Start(manifest, configuration, language))) => {
                    crate::settings::set_language(language);
                    (manifest, configuration)
                }
                _ => return Err(message::err_plugin_missing_start().into()),
            };
            let mut session = Session::load(directory)?;
            loop {
                // Init 与重配共用执行入口，Lua 时钟从本次回调完成时起算。
                session.init(&manifest, &configuration, padnorm_i18n::language()).await?;
                let started = Instant::now();
                send_message(&mut writer, &Response::Event(WorkerEvent::Ready)).await?;
                configuration = loop {
                    let command = tokio::select! {
                        command = commands.recv() => command,
                        notification = session.notification() => {
                            let response = match notification? {
                                Notification::Warning(warning) => Response::Warning(warning),
                                Notification::UpdateRequested => Response::Event(WorkerEvent::UpdateRequested),
                            };
                            send_message(&mut writer, &response).await?;
                            continue;
                        }
                    };
                    match command {
                        Some(Ok(Request::Init(configuration))) => break configuration,
                        Some(Ok(Request::Language(language))) => {
                            crate::settings::set_language(language);
                            session.language_changed(language).await?;
                        }
                        Some(Ok(Request::Input { context, reset, input })) => {
                            if let Some(reason) = reset {
                                session.reset(&input, reason).await?;
                            }
                            let output = session.process(&input, started.elapsed().as_millis() as u64)?;
                            send_message(&mut writer, &Response::Event(WorkerEvent::Output {
                                context, output,
                            })).await?;
                        }
                        Some(Ok(Request::Stop)) | None => {
                            session.shutdown().await?;
                            return Ok(());
                        }
                        Some(Err(error)) => return Err(error.into()),
                        Some(Ok(Request::Start(..) | Request::Theme(..))) => {
                            return Err(message::err_plugin_duplicate_start().into());
                        }
                    }
                };
            }
        }.await;
        reading.abort();
        if let Err(error) = result {
            let error = error.to_string();
            let diagnostic = message::err_plugin_execution_failed(&error);
            let _ = send_message(&mut writer, &Response::Event(WorkerEvent::Error(error))).await;
            padnorm_platform::notification::diagnostic(diagnostic);
        }
        Ok(())
    })
}
