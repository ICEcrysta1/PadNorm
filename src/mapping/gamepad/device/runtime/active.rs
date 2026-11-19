//! 活动会话的逐帧映射、原生输出与资源释放。

use std::{
    io,
    time::{Duration, Instant},
};

use super::super::{models::DeviceDefinition, session::Session};
use crate::{
    mapping::{Mapper, keyboard::outputs::KeyboardOutput, mouse::outputs::MouseOutput},
    plugins::runtime::Runtime as PluginRuntime,
    settings::profile::Profile,
};

pub(super) struct Active {
    pub(super) id: String,
    pub(super) model: &'static DeviceDefinition,
    // 声明顺序确保异常退出时先释放键鼠输出，再释放手柄资源。
    keyboard: KeyboardOutput,
    mouse: MouseOutput,
    device: Session,
    pub(super) mapping: Mapper,
    pub(super) plugins: PluginRuntime,
    pub(super) last_submission_time: Duration,
}

impl Active {
    pub(super) fn new(
        id: String,
        model: &'static DeviceDefinition,
        device: Session,
        profile: Profile,
        plugins: PluginRuntime,
    ) -> Self {
        Self {
            id,
            model,
            keyboard: KeyboardOutput::default(),
            mouse: MouseOutput::default(),
            device,
            mapping: Mapper::new(profile),
            plugins,
            last_submission_time: Duration::ZERO,
        }
    }

    pub(super) fn forward(&mut self) -> io::Result<bool> {
        // 配置替换后的释放不依赖下一份实体报告，也不能等待 HID 读取超时。
        self.keyboard.sync(self.mapping.keyboard_state())?;
        self.mouse.sync(self.mapping.mouse_state())?;
        let changed = self.plugins.poll();
        // 结果更新也先取已就绪的实体输入，避免频繁插件更新饿死真实按下/释放。
        let next = self.device.read(self.plugins.wake.handle())?;
        let received = next.is_some();
        let reset_pending = self.mapping.needs_plugin_reset();
        if !received && !changed && !reset_pending {
            return Ok(false);
        }
        // 包含映射、手柄提交和键鼠输出，不包含等待实体报告或系统消费队列的时间。
        let started = Instant::now();
        self.mapping.set_plugin_outputs(self.plugins.outputs());
        let mut mapped = if let Some(input) = next {
            self.mapping.apply(input)
        } else if reset_pending {
            let Some(mapped) = self.mapping.reapply() else {
                return Ok(false);
            };
            mapped
        } else {
            self.mapping.remix()
        };
        let reset = self.mapping.take_plugin_reset();
        if reset {
            self.plugins.reset();
        }
        if received || reset || self.plugins.needs_input() {
            let registry = self.mapping.plugin_registry().clone();
            let frames = self.mapping.plugin_inputs(&registry);
            if self.plugins.input(frames) || reset {
                self.mapping.set_plugin_outputs(self.plugins.outputs());
                mapped = self.mapping.remix();
            }
        }
        self.device.submit(&mapped)?;
        self.keyboard.sync(self.mapping.keyboard_state())?;
        self.mouse.sync(self.mapping.mouse_state())?;
        self.last_submission_time = started.elapsed();
        Ok(received)
    }

    pub(super) fn close(self) -> io::Result<()> {
        let Self {
            mut keyboard,
            mut mouse,
            device,
            mut plugins,
            ..
        } = self;
        let keyboard_result = keyboard.release();
        let mouse_result = mouse.release();
        drop(keyboard);
        drop(mouse);
        let stopped = plugins.stop();
        let device_result = device.close();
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
