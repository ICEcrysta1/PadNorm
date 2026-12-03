//! 将 PadNorm 设备型号接入 VIIPER 的 DualSense 输出。

use std::io;
use std::path::Path;

use padnorm_viiper::Feedback;
use padnorm_viiper::dualsense::DeviceState;
use padnorm_viiper::dualsense::DualSense;
use padnorm_viiper::dualsense::Model;

use super::super::viiper;
use crate::integrations::output::Output;
use crate::mapping::gamepad::device::models::DeviceKind;

pub(crate) struct NativeDevice(DualSense);

impl NativeDevice {
    pub fn open(path: &Path, kind: DeviceKind, output: &Output) -> io::Result<Self> {
        let model = match kind {
            DeviceKind::DualSense5 => Model::Standard,
            DeviceKind::DualSenseEdge => Model::Edge,
            DeviceKind::Xbox360 => unreachable!("Xbox 使用独立的 VIIPER 状态接口"),
        };
        // 应用和测试传入随构建部署的 VIIPER 运行库。
        let output = output.clone();
        let cancel_reconnect = move |port, bus| viiper::cancel_reconnect(&output, port, bus);
        let device = unsafe { DualSense::open(path, model, cancel_reconnect) }
            .map(Self)
            .map_err(viiper::device_error)?;
        device.submit(DeviceState::default())?;
        Ok(device)
    }

    pub fn feedback(&self) -> Feedback {
        self.0.feedback()
    }

    pub fn submit(&self, state: DeviceState) -> io::Result<()> {
        self.0.submit(state).map_err(viiper::device_error)
    }
}
