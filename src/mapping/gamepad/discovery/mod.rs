//! 实体枚举与型号识别，向运行时提供已定位的设备。

use std::{
    io,
    sync::mpsc::{self, Receiver, RecvTimeoutError, TrySendError},
    thread,
    time::Duration,
};

use super::device::{Transport, models::DeviceDefinition};

pub(super) mod dualsense;
pub(super) mod windows;
pub(super) mod xbox;

pub(super) struct DeviceInstance {
    pub id: String,
    pub arrival: u64,
    pub model: &'static DeviceDefinition,
    pub transport: Transport,
}

impl DeviceInstance {
    fn new(id: String, model: &'static DeviceDefinition, transport: Transport) -> io::Result<Self> {
        Ok(Self {
            arrival: windows::device_arrival(&id)?,
            id,
            model,
            transport,
        })
    }
}

pub(super) type Snapshot = io::Result<Vec<DeviceInstance>>;

fn discover() -> Snapshot {
    let mut devices = dualsense::discover()?;
    devices.extend(xbox::discover()?);
    Ok(devices)
}

/// 在会话之外扫描，使用单槽队列避免积压。消费结束后立即唤醒扫描线程退出。
pub(super) fn watch<T>(
    should_stop: fn() -> bool,
    consume: impl FnOnce(Receiver<Snapshot>) -> T,
) -> T {
    thread::scope(|scope| {
        let (_stop, stopped) = mpsc::channel::<()>();
        let (sender, snapshots) = mpsc::sync_channel(1);
        scope.spawn(move || {
            while !should_stop() {
                if let Err(TrySendError::Disconnected(_)) = sender.try_send(discover()) {
                    return;
                }
                for _ in 0..10 {
                    if should_stop()
                        || stopped.recv_timeout(Duration::from_millis(100))
                            != Err(RecvTimeoutError::Timeout)
                    {
                        return;
                    }
                }
            }
        });
        consume(snapshots)
    })
}
