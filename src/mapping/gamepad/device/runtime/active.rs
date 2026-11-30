//! 活动会话的逐帧映射、原生输出与资源释放。

use std::io;
use std::time::Duration;
use std::time::Instant;

use super::super::models::DeviceDefinition;
use super::super::models::InputCapabilities;
use super::super::sdl::Sdl;
use super::super::session::Session;
use super::worker::INPUT_POLL_INTERVAL;
use crate::mapping::GamepadOutput;
use crate::mapping::Mapper;
use crate::mapping::gamepad::inputs::Sample;
use crate::mapping::keyboard::outputs::KeyboardOutput;
use crate::mapping::mouse::outputs::MouseOutput;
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
    sample: Sample,
}

impl Active {
    pub(super) fn new(
        id: String,
        model: &'static DeviceDefinition,
        device: Session,
        profile: Profile,
        capabilities: InputCapabilities,
        registry: std::sync::Arc<crate::plugins::Registry>,
        wake: padnorm_platform::wait::Wake,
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
            sample: Sample::default(),
        }
    }

    pub(super) fn forward(&mut self, next: Option<Sample>) -> io::Result<Duration> {
        // 配置替换后的释放不依赖下一份实体报告，也不能等待 HID 读取超时。
        self.keyboard.sync(self.mapping.keyboard_state())?;
        self.mouse.sync(self.mapping.mouse_state())?;
        let received = next.is_some();
        self.plugins
            .poll((!received).then_some(INPUT_POLL_INTERVAL));
        let started = Instant::now();
        let mut mapped = if let Some(sample) = next {
            self.sample = sample;
            self.mapping.apply(sample.input, self.plugins.outputs())
        } else {
            let Some(mapped) = self.mapping.reapply(self.plugins.outputs()) else {
                return Ok(Duration::ZERO);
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
        // 映射耗时截止于原生输出前，包含插件输入准备和贡献归并。
        let mapping_time = started.elapsed();
        if received || self.previous.as_ref() != Some(&mapped) {
            self.device.submit(&mapped, &self.sample)?;
            self.previous = Some(mapped);
        }
        self.keyboard.sync(self.mapping.keyboard_state())?;
        self.mouse.sync(self.mapping.mouse_state())?;
        Ok(mapping_time)
    }

    pub(super) fn release_outputs(&mut self) -> io::Result<()> {
        // 实体暂时无法采样或会话停止时，先撤销已提交的状态，再等待设备操作。
        self.previous = None;
        self.mapping.clear_output();
        let result = crate::with_cleanup(Ok(()), self.keyboard.release(), crate::Cleanup::Keyboard);
        let result = crate::with_cleanup(result, self.mouse.release(), crate::Cleanup::Mouse);
        if self.device.output_kind().is_some() {
            let gamepad = self
                .device
                .submit(&GamepadOutput::default(), &Sample::default());
            crate::with_cleanup(result, gamepad, crate::Cleanup::Device)
        } else {
            result
        }
    }

    pub(super) fn close(mut self, sdl: &Sdl) -> io::Result<()> {
        let released = self.release_outputs();
        let Self {
            keyboard,
            mouse,
            device,
            mut plugins,
            id,
            ..
        } = self;
        drop(keyboard);
        drop(mouse);
        let stopped = plugins.stop();
        let device_result = device.close(sdl, &id);
        for worker in stopped {
            let _ = worker.join();
        }
        crate::with_cleanup(released, device_result, crate::Cleanup::Device)
    }
}
