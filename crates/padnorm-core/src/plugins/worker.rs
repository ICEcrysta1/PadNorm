//! 同一可执行文件的插件工作进程，私有通信通道独立于标准输入输出。

use std::error::Error;
use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::time::Instant;

use padnorm_message::Text;
use padnorm_message::message;
use padnorm_platform::process::connect_worker;
use tokio::sync::mpsc;

use super::lua::Notification;
use super::lua::Session;
use super::protocol::ipc::Request;
use super::protocol::ipc::Response;
use super::protocol::ipc::WorkerEvent;
use super::protocol::ipc::receive_message;
use super::protocol::ipc::send_message;
use crate::integrations::errors::to_text;
use crate::integrations::output::Event;
use crate::integrations::output::Output;

pub(crate) fn run_if_requested(output: &Output) -> io::Result<bool> {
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
    run(Path::new(&directory), &endpoint, output)?;
    Ok(true)
}

pub(crate) fn run(directory: &Path, endpoint: &OsStr, output: &Output) -> io::Result<()> {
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
        let mut language = crate::settings::language();
        let result: Result<(), Box<dyn Error>> = async {
            let (manifest, mut configuration) = match commands.recv().await {
                Some(Ok(Request::Theme(manifest, configuration, initial_language, id))) => {
                    language = initial_language;
                    if !manifest.themes.iter().any(|theme| theme.id == id) {
                        return Err(message::err_theme_unavailable(&id).into());
                    }
                    let mut session = Session::load(directory, output, "request_theme_update")?;
                    loop {
                        // 主题求值失败不清空脚本状态，后台任务仍可通知宿主重试。
                        let appearance = session.theme(&id, &configuration, language).await
                            .map(Box::new)
                            .map_err(|error| worker_error(&error));
                        send_message(&mut writer, &Response::Event(WorkerEvent::Theme(appearance))).await?;
                        loop {
                            tokio::select! {
                                command = commands.recv() => match command {
                                    Some(Ok(Request::RefreshTheme(next))) => {
                                        language = next;
                                        break;
                                    }
                                    Some(Ok(Request::Stop)) | None => {
                                        session.cancel().await;
                                        return Ok(());
                                    }
                                    Some(Err(error)) => return Err(error.into()),
                                    Some(Ok(_)) => return Err(message::err_plugin_duplicate_start().into()),
                                },
                                notification = session.notification() => {
                                    if let Notification::UpdateRequested = notification? {
                                        send_message(&mut writer, &Response::Event(WorkerEvent::UpdateRequested)).await?;
                                    }
                                }
                            }
                        }
                    }
                }
                Some(Ok(Request::Start(manifest, configuration, initial_language))) => {
                    language = initial_language;
                    (manifest, configuration)
                }
                _ => return Err(message::err_plugin_missing_start().into()),
            };
            let mut session = Session::load(directory, output, "request_update")?;
            loop {
                // Init 与重配共用执行入口，Lua 时钟从本次回调完成时起算。
                session.init(&manifest, &configuration, language).await?;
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
                        Some(Ok(Request::Language(next))) => {
                            language = next;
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
                        Some(Ok(Request::Start(..) | Request::Theme(..) | Request::RefreshTheme(_))) => {
                            return Err(message::err_plugin_duplicate_start().into());
                        }
                    }
                };
            }
        }.await;
        reading.abort();
        if let Err(error) = result {
            let error = worker_error(error.as_ref());
            let diagnostic = message::err_plugin_execution_failed(&error);
            let _ = send_message(&mut writer, &Response::Event(WorkerEvent::Error(error))).await;
            output.emit(Event::Diagnostic {
                language: Some(language),
                text: diagnostic,
            });
        }
        Ok(())
    })
}

fn worker_error(error: &(dyn Error + 'static)) -> Text {
    if let Some(text) = carried_text(error) {
        return text;
    }
    let detail = error.to_string();
    // Lua 包装宿主错误时仍保留栈追踪，只将嵌入的宿主错误留到显示时翻译。
    if let Some(source) = error
        .downcast_ref::<mlua::Error>()
        .and_then(|error| error.chain().last())
        && let Some(text) = carried_text(source)
        && let Some((before, after)) = detail.split_once(&source.to_string())
    {
        return Text::segments(vec![before.into(), text, after.into()]);
    }
    detail.into()
}

fn carried_text(error: &(dyn Error + 'static)) -> Option<Text> {
    error
        .downcast_ref::<Text>()
        .cloned()
        .or_else(|| error.downcast_ref::<io::Error>().map(to_text))
}
