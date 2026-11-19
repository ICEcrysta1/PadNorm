//! 轴、触摸板和手柄映射配置。

pub(crate) mod axes;
pub(super) mod buttons;
pub(crate) mod touchpad;

use std::ops::RangeInclusive;

/// 数值参数在配置归属处声明，界面统一读取范围、显示及写回，不逐字段分派消息。
#[derive(Debug)]
pub(crate) struct NumberParameter<Config> {
    pub(crate) label: fn() -> &'static str,
    pub(crate) step: f32,
    pub(crate) display: fn(f64) -> String,
    /// 无值时不显示或编辑，例如使用默认触发行程的扳机。
    pub(crate) value: fn(&Config) -> Option<f64>,
    pub(crate) range: fn(&Config) -> RangeInclusive<f64>,
    write: fn(&mut Config, f64),
}

impl<Config> Copy for NumberParameter<Config> {}

impl<Config> Clone for NumberParameter<Config> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<Config> NumberParameter<Config> {
    pub(crate) fn edit(&self, config: &mut Config, value: f32) {
        if value.is_finite() && (self.value)(config).is_some() {
            let range = (self.range)(config);
            (self.write)(config, f64::from(value).clamp(*range.start(), *range.end()));
        }
    }
}
