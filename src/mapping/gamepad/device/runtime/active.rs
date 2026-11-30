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

    pub(super) fn replace_profile(&mut self, profile: Profile) -> io::Result<()> {
        if self.device.set_output(profile.output_kind(self.model))? {
            // 替换后首帧一定提交给新端点，即使当前所有控件状态相同。
            self.previous = None;
        }
        self.mapping.replace(profile);
        Ok(())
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
