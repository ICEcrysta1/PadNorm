//! 活动会话的逐帧映射、原生输出与资源释放。

use std::io;
use std::time::Duration;
use std::time::Instant;

use super::super::models::DeviceDefinition;
use super::super::models::InputCapabilities;
use super::super::sdl::Sdl;
use super::super::session::Session;
use super::SDL_UPDATE_INTERVAL;
use crate::mapping::GamepadOutput;
use crate::mapping::Input;
use crate::mapping::Mapper;
use crate::mapping::keyboard::outputs::KeyboardOutput;
use crate::mapping::mouse::outputs::MouseOutput;
use crate::plugins::runtime::REPORT_IDLE_INTERVAL;
use crate::plugins::runtime::Runtime as PluginRuntime;
use crate::settings::profile::Profile;

pub(super) struct Active {
    pub(super) id: String,
    pub(super) model: &'static DeviceDefinition,
    // 声明顺序确保异常退出时先释放键鼠输出，再释放手柄资源。
    keyboard: KeyboardOutput,
    mouse: MouseOutput,
    pub(super) device: Session,
    pub(super) mapping: Mapper,
    pub(super) plugins: PluginRuntime,
    previous: Option<GamepadOutput>,
    pub(super) last_submission_time: Duration,
}

impl Active {
    pub(super) fn new(
        id: String,
        model: &'static DeviceDefinition,
        device: Session,
        profile: Profile,
        capabilities: InputCapabilities,
        registry: std::sync::Arc<crate::plugins::Registry>,
        wake: crate::plugins::runtime::Wake,
    ) -> Self {
        Self {
            id,
            model,
            keyboard: KeyboardOutput::default(),
            mouse: MouseOutput::default(),
            device,
            mapping: Mapper::new(profile, capabilities, registry.clone()),
            plugins: PluginRuntime::new(&registry, wake),
            previous: None,
            last_submission_time: Duration::ZERO,
        }
    }

    pub(super) fn forward(&mut self, next: Option<Input>) -> io::Result<()> {
        // 配置替换后的释放不依赖下一份实体报告，也不能等待 HID 读取超时。
        self.keyboard.sync(self.mapping.keyboard_state())?;
        self.mouse.sync(self.mapping.mouse_state())?;
        let received = next.is_some();
        let repeat_interval = if self.model.is_xbox() {
            SDL_UPDATE_INTERVAL
        } else {
            REPORT_IDLE_INTERVAL
        };
        self.plugins.poll((!received).then_some(repeat_interval));
        // 包含映射、手柄提交和键鼠输出，不包含等待实体报告或系统消费队列的时间。
        let started = Instant::now();
        let mut mapped = if let Some(input) = next {
            self.mapping.apply(input, self.plugins.outputs())
        } else {
            let Some(mapped) = self.mapping.reapply(self.plugins.outputs()) else {
                return Ok(());
            };
            mapped
        };
        let invalidated = self.mapping.take_invalidated_plugins();
        if !invalidated.is_empty() {
            self.plugins.invalidate_outputs(&invalidated);
            mapped = self.mapping.remix(self.plugins.outputs());
        }
        let frames = self.mapping.plugin_inputs();
        if self.plugins.submit_input(frames, received) {
            mapped = self.mapping.remix(self.plugins.outputs());
        }
        if received || self.previous.as_ref() != Some(&mapped) {
            self.device.submit(&mapped)?;
            self.previous = Some(mapped);
        }
        self.keyboard.sync(self.mapping.keyboard_state())?;
        self.mouse.sync(self.mapping.mouse_state())?;
        self.last_submission_time = started.elapsed();
        Ok(())
    }

    pub(super) fn close(self, sdl: &Sdl) -> io::Result<()> {
        let Self {
            mut keyboard,
            mut mouse,
            device,
            mut plugins,
            id,
            ..
        } = self;
        let keyboard_result = keyboard.release();
        let mouse_result = mouse.release();
        drop(keyboard);
        drop(mouse);
        let stopped = plugins.stop();
        let device_result = device.close(sdl, &id);
        for worker in stopped {
            let _ = worker.join();
        }
        // 检查每个清理结果，多个失败时保留全部错误。
        let mut combined = Ok(());
        for (context, result) in [
            (crate::Cleanup::Keyboard, keyboard_result),
            (crate::Cleanup::Mouse, mouse_result),
            (crate::Cleanup::Device, device_result),
        ] {
            combined = crate::with_cleanup(combined, result, context);
        }
        combined
    }
}
