//! 同一 EXE 的隐藏工作进程；私有管道不占用插件标准输入输出。

use super::Request;
use super::Response;
use super::WorkerEvent;
use super::lua::Session;
use super::receive_message;
use super::send_message;
use crate::i18n::message;
use std::io;
use std::path::Path;
use std::time::Instant;
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::sync::mpsc;

pub(crate) fn run_if_requested() -> io::Result<bool> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--plugin-worker")) {
        return Ok(false);
    }
    let directory = args
        .next()
        .ok_or_else(|| io::Error::other(message::err_plugin_worker_directory()))?;
    let pipe = args
        .next()
        .ok_or_else(|| io::Error::other(message::err_plugin_worker_pipe()))?;
    run(Path::new(&directory), Path::new(&pipe))?;
    Ok(true)
}

pub(super) fn run(directory: &Path, pipe: &Path) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    tokio::task::LocalSet::new().block_on(&runtime, async {
        let connection = ClientOptions::new().open(pipe)?;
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
        let result = async {
            let (updates, mut requested) = mpsc::channel(1);
            let mut session = match commands.recv().await {
                Some(Ok(Request::Theme(manifest, configuration, language, id))) => {
                    crate::i18n::set_language(language);
                    if !manifest.themes.iter().any(|theme| theme.id == id) {
                        return Err(mlua::Error::external(message::err_theme_unavailable(&id)));
                    }
                    let session = Session::load(directory, updates)?;
                    let colors = session.theme(&id, &configuration, language).await?;
                    send_message(&mut writer, &Response::Event(WorkerEvent::Theme(colors))).await.map_err(mlua::Error::external)?;
                    return Ok(());
                }
                Some(Ok(Request::Load(language))) => {
                    crate::i18n::set_language(language);
                    Session::load(directory, updates)?
                }
                _ => return Err(mlua::Error::external(message::err_plugin_missing_start())),
            };
            let mut started: Option<Instant> = None;
            let mut last = None;
            loop {
                let command = tokio::select! {
                    command = commands.recv() => command,
                    warning = session.diagnostic() => {
                        send_message(&mut writer, &Response::Warning(warning?)).await.map_err(mlua::Error::external)?;
                        continue;
                    }
                    update = requested.recv(), if last.is_some() => {
                        if update.is_none() { break; }
                        let (generation, context, input) = last.as_ref().unwrap();
                        let output = session.process(input, started.expect("输入快照在初始化后建立").elapsed().as_millis() as u64)?;
                        send_message(&mut writer, &Response::Event(WorkerEvent::Output {
                            generation: *generation, context: *context, acknowledges_input: false, output,
                        })).await.map_err(mlua::Error::external)?;
                        continue;
                    }
                };
                match command {
                    Some(Ok(Request::Init(manifest, init))) => {
                        // 语言可能已由先到的 Language 消息更新，Init 不再使用过期快照覆盖。
                        let language = crate::i18n::language();
                        session.init(&manifest, &init, language).await?;
                        send_message(&mut writer, &Response::Event(WorkerEvent::Ready)).await.map_err(mlua::Error::external)?;
                        started = Some(Instant::now());
                        last = None;
                        while requested.try_recv().is_ok() {}
                    }
                    Some(Ok(Request::Language(language))) => {
                        crate::i18n::set_language(language);
                        if started.is_some() {
                            session.language_changed(language).await?;
                        } else {
                            session.set_language(language)?;
                        }
                    }
                    Some(Ok(Request::Input {
                        generation,
                        context,
                        reset,
                        input,
                    })) => {
                        let Some(started) = started else {
                            return Err(mlua::Error::external(message::err_plugin_missing_start()));
                        };
                        if let Some(reason) = reset {
                            session.reset(&input, reason).await?;
                            while requested.try_recv().is_ok() {}
                        }
                        let output = session.process(&input, started.elapsed().as_millis() as u64)?;
                        send_message(&mut writer, &Response::Event(WorkerEvent::Output {
                            generation, context, acknowledges_input: true, output,
                        })).await.map_err(mlua::Error::external)?;
                        last = Some((generation, context, input));
                    }
                    Some(Ok(Request::Stop)) | None => {
                        if started.is_some() {
                            session.shutdown().await?;
                        }
                        break;
                    }
                    Some(Err(error)) => return Err(mlua::Error::external(error)),
                    Some(Ok(Request::Load(..) | Request::Theme(..))) => return Err(mlua::Error::external(message::err_plugin_duplicate_start())),
                }
            }
            Ok(())
        }.await;
        reading.abort();
        if let Err(error) = result {
            let _ = send_message(&mut writer, &Response::Event(WorkerEvent::Error(error.to_string()))).await;
            crate::messages::diagnostic(message::err_plugin_execution_failed(&error));
        }
        Ok(())
    })
}
