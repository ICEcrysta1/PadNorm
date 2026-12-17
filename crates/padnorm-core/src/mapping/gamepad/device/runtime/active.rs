//! 活动会话的逐帧映射、原生输出与资源释放。

use std::io;
use std::time::Duration;
use std::time::Instant;

use padnorm_gamepad::discovery::DeviceInfo;
use padnorm_gamepad::inputs::RawInput;
use padnorm_gamepad::models::DeviceDefinition;
use padnorm_platform::gamepad::Gamepads;

use super::super::session::Session;
use super::worker::INPUT_POLL_INTERVAL;
use crate::mapping::GamepadOutput;
use crate::mapping::Mapper;
use crate::plugins::runtime::Runtime as PluginRuntime;
use crate::settings::profile::Profile;

pub(super) struct Active {
    pub(super) id: String,
    pub(super) model: &'static DeviceDefinition,
    pub(super) device: Session,
    pub(super) mapping: Mapper,
    pub(super) plugins: PluginRuntime,
    previous: Option<GamepadOutput>,
}

impl Active {
    pub(super) fn new(
        input: &DeviceInfo,
        device: Session,
        profile: Profile,
        registry: std::sync::Arc<crate::plugins::Registry>,
        wake: padnorm_platform::wait::Wake,
    ) -> Self {
        Self {
            id: input.id.clone(),
            model: input.model,
            device,
            mapping: Mapper::new(profile, input.capabilities, registry.clone()),
            plugins: PluginRuntime::new(&registry, wake),
            previous: None,
        }
    }

    pub(super) fn forward(&mut self, next: Option<RawInput>) -> io::Result<Duration> {
        // 配置替换后的释放不依赖下一份实体报告，也不能等待 HID 读取超时。
        self.device.sync_inputs(&self.mapping)?;
        let received = next.is_some();
        self.plugins
            .poll((!received).then_some(INPUT_POLL_INTERVAL));
        self.mapping.detach_plugins(self.plugins.take_detached());
        let started = Instant::now();
        let mut mapped = if let Some(sample) = next {
            self.mapping.apply(sample, self.plugins.outputs())
        } else {
            self.mapping.reapply(self.plugins.outputs())
        };
        let invalidated = self.mapping.take_invalidated_plugins();
        self.plugins.invalidate_outputs(&invalidated);
        let frames = self.mapping.plugin_inputs();
        let changed = self.plugins.submit_input(frames, received);
        if changed {
            self.mapping.detach_plugins(self.plugins.take_detached());
        }
        // 切层失效和输入提交引起的贡献变化合在同一次归并中处理。
        if changed || !invalidated.is_empty() {
            mapped = self.mapping.remix(self.plugins.outputs());
        }
        // 映射耗时截止于原生输出前，包含插件输入准备和贡献归并。
        let mapping_time = started.elapsed();
        if received || self.previous.as_ref() != Some(&mapped) {
            let complete = self.device.submit(&mapped)?;
            self.previous = complete.then_some(mapped);
        }
        self.device.sync_inputs(&self.mapping)?;
        Ok(mapping_time)
    }

    pub(super) fn release_inputs(&mut self) -> io::Result<()> {
        // 清空上一帧缓存，恢复时按新采样重新提交手柄和键鼠状态。
        self.previous = None;
        self.mapping.clear_output();
        #[cfg(padnorm_uinput)]
        return self.device.release_inputs();
        #[cfg(not(padnorm_uinput))]
        self.device.sync_inputs(&self.mapping)
    }

    pub(super) fn close(self, pads: &mut Gamepads) -> io::Result<()> {
        let Self {
            device,
            mut plugins,
            ..
        } = self;
        let stopped = plugins.stop();
        let device_result = device.close(pads);
        for worker in stopped {
            let _ = worker.join();
        }
        device_result
    }
}
