//! 设备线程收集 SDL 输入和配置状态，界面按固定节奏接收最新快照。

mod status;

use std::{
    io,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

use super::sdl::Sdl;
use crate::settings::{Settings, catalog::Update};

pub(crate) use status::{Connection, DeviceStatus, Status};

#[derive(Clone, Debug)]
pub(crate) enum Command {
    PluginsChanged {
        complete: Sender<()>,
    },
    StopPlugin {
        directory: std::path::PathBuf,
        complete: Sender<Result<(), String>>,
    },
}

pub(crate) fn run(
    commands: Receiver<Command>,
    updates: Sender<Status>,
    mapping_updates: Receiver<Update>,
    should_stop: fn() -> bool,
) -> io::Result<()> {
    let library = std::env::current_exe()?.with_file_name("SDL3.dll");
    let mut sdl = Sdl::open(&library)?;
    let settings_path = crate::settings::directory()?.join("settings.yaml");
    let mut status = Status::default();
    apply_update(&mut status, &settings_path, Update::Persistence);
    let mut last_poll_error = None;
    let mut next_snapshot = Instant::now();
    let mut dirty = true;
    while !should_stop() {
        for message in mapping_updates.try_iter() {
            apply_update(&mut status, &settings_path, message);
            dirty = true;
        }
        // SDL 每次转换一条事件。界面显示最新状态，采样频率独立于实体事件频率。
        let poll_error = sdl
            .poll(|_| {
                dirty = true;
            })
            .err()
            .map(|error| error.to_string());
        let error = poll_error.or_else(|| sdl.discovery_error().map(str::to_owned));
        dirty |= error != last_poll_error
            || sdl
                .devices()
                .map(|device| device.id)
                .ne(status.devices.iter().map(|device| device.id));
        last_poll_error = error;
        if dirty && Instant::now() >= next_snapshot {
            status.devices = sdl.devices().cloned().collect();
            status.discovery_error.clone_from(&last_poll_error);
            if updates.send(status.clone()).is_err() {
                break;
            }
            dirty = false;
            next_snapshot = Instant::now() + Duration::from_millis(33);
        }
        let timeout = Duration::from_millis(if status.devices.is_empty() { 16 } else { 4 });
        match commands.recv_timeout(timeout) {
            Ok(Command::PluginsChanged { complete }) => {
                let _ = complete.send(());
            }
            Ok(Command::StopPlugin {
                directory,
                complete,
            }) => {
                // 输入阶段无活动映射会话，因此设备线程没有待停止的插件进程。
                drop(directory);
                let _ = complete.send(Ok(()));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    Ok(())
}

fn apply_update(status: &mut Status, settings_path: &std::path::Path, message: Update) {
    match message {
        Update::Persistence => match Settings::current_at(settings_path) {
            Ok(settings) => {
                status.remembered_devices = settings.controller_state.remembered_devices();
                status.mapping_errors.remove(&None);
            }
            Err(error) => {
                status.mapping_errors.insert(None, error.to_string());
            }
        },
        Update::Profile(profile) => {
            status.mapping_errors.remove(&Some(profile.device.id));
        }
        Update::Error {
            device,
            error: Some(error),
        } => {
            status.mapping_errors.insert(device, error);
        }
        Update::Error {
            device,
            error: None,
        } => {
            status.mapping_errors.remove(&device);
        }
    }
}
