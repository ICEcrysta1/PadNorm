//! 轴、触摸板和手柄映射配置。

pub(crate) mod axes;
pub(super) mod buttons;
pub(crate) mod touchpad;

use std::ops::RangeInclusive;

/// 配置的数值、合法编辑范围和写回规则。
#[derive(Debug)]
pub(crate) struct NumberParameter<Config> {
    /// 无显式值时使用协议默认值，例如扳机的原生按下状态。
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
