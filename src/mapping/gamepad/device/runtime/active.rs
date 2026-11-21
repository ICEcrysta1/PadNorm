//! 活动会话的逐帧映射、原生输出与资源释放。

use std::{
    io,
    time::{Duration, Instant},
};

use super::super::{models::DeviceDefinition, sdl::Sdl, session::Session};
use super::SDL_UPDATE_INTERVAL;
use crate::{
    mapping::{
        GamepadOutput, Input, Mapper, keyboard::outputs::KeyboardOutput,
        mouse::outputs::MouseOutput,
    },
    plugins::runtime::{REPORT_IDLE_INTERVAL, Runtime as PluginRuntime},
    settings::profile::Profile,
};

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
        registry: std::sync::Arc<crate::plugins::Registry>,
        wake: crate::plugins::runtime::Wake,
    ) -> Self {
        let mapping = Mapper::new(profile);
        let configs = mapping.init_configs(&registry);
        Self {
            id,
            model,
            keyboard: KeyboardOutput::default(),
            mouse: MouseOutput::default(),
            device,
            mapping,
            plugins: PluginRuntime::new_with_configs(&registry, configs, wake),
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
        if self.mapping.take_plugin_reinit() {
            let registry = self.mapping.plugin_registry().clone();
            let configs = self.mapping.init_configs(&registry);
            self.plugins.set_init_configs(configs);
        }
        // 包含映射、手柄提交和键鼠输出，不包含等待实体报告或系统消费队列的时间。
        let started = Instant::now();
        self.mapping.set_plugin_outputs(self.plugins.outputs());
        let mut mapped = if let Some(input) = next {
            self.mapping.apply(input)
        } else {
            let Some(mapped) = self.mapping.reapply() else {
                return Ok(());
            };
            mapped
        };
        let registry = self.mapping.plugin_registry().clone();
        let frames = self.mapping.plugin_inputs(&registry);
        if self.plugins.submit_input(frames, received) {
            self.mapping.set_plugin_outputs(self.plugins.outputs());
            mapped = self.mapping.remix();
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
        let mut failure = None;
        for (context, result) in [
            (i18n!(err_device_release_keyboard), keyboard_result),
            (i18n!(err_device_release_mouse), mouse_result),
            (i18n!(err_device_restore), device_result),
        ] {
            if let Err(error) = result {
                failure = Some(match failure {
                    Some(previous) => io::Error::other(i18n!(
                        err_device_cleanup,
                        previous = previous,
                        context = context,
                        error = error
                    )),
                    None => error,
                });
            }
        }
        failure.map_or(Ok(()), Err)
    }
}
