//! 控件数值的编辑范围和写回规则。

use std::ops::RangeInclusive;

/// 配置的数值、合法编辑范围和写回规则。
#[derive(Debug)]
pub struct NumberParameter<Config> {
    /// 返回当前模式下显示的数值，隐藏的参数返回 None。
    pub value: fn(&Config) -> Option<f64>,
    pub range: fn(&Config) -> RangeInclusive<f64>,
    pub(super) write: fn(&mut Config, f64),
}

impl<Config> Copy for NumberParameter<Config> {}

impl<Config> Clone for NumberParameter<Config> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<Config> NumberParameter<Config> {
    pub fn edit(&self, config: &mut Config, value: f32) {
        if value.is_finite() {
            let range = (self.range)(config);
            (self.write)(config, f64::from(value).clamp(*range.start(), *range.end()));
        }
    }
}
