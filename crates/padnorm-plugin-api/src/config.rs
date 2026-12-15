//! 插件声明的配置表单和按字段 ID 索引的生效值。

use std::collections::BTreeMap;

use crate::LocalizedText;
use crate::PhysicalControl;

/// 插件配置表单。声明时携带默认值，编辑时携带当前值。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigForm {
    pub fields: Vec<ConfigField>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ConfigField {
    pub id: String,
    pub name: LocalizedText,
    #[serde(default, skip_serializing_if = "LocalizedText::is_empty")]
    pub description: LocalizedText,
    #[serde(default)]
    pub scope: ConfigScope,
    #[serde(flatten)]
    pub control: ConfigControl,
}

/// 全局字段由插件管理页编辑，绑定字段由映射右栏编辑。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigScope {
    #[default]
    Global,
    Binding,
}

/// 按钮选择保存统一输入身份；不接收键鼠、系统按键或插件注册控件。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ConfigControl {
    Toggle {
        value: bool,
    },
    Slider {
        min: f32,
        max: f32,
        step: f32,
        value: f32,
        #[serde(default)]
        unit: String,
        /// 与同一作用域的下一项普通滑块并排显示。
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pair_with_next: bool,
    },
    Button {
        value: Option<PhysicalControl>,
    },
}

impl ConfigControl {
    /// 应用符合控件类型、滑块范围和实体控件限制的配置值。
    /// 值不符合约束时返回 false，并保留当前值。
    pub fn apply_value(&mut self, value: &ConfigValue) -> bool {
        match (self, value) {
            (Self::Toggle { value: current }, ConfigValue::Toggle(value)) => *current = *value,
            (
                Self::Slider {
                    min,
                    max,
                    value: current,
                    ..
                },
                ConfigValue::Slider(value),
            ) if (*min..=*max).contains(value) => *current = *value,
            (Self::Button { value: current }, ConfigValue::Button(value))
                if value.as_ref().is_none_or(PhysicalControl::is_press_source) =>
            {
                current.clone_from(value);
            }
            _ => return false,
        }
        true
    }
}

/// 用户值保持与字段声明独立，Lua 收到布尔值、数字或实体控件表。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum ConfigValue {
    Toggle(bool),
    Slider(f32),
    Button(Option<PhysicalControl>),
}

impl From<&ConfigControl> for ConfigValue {
    fn from(control: &ConfigControl) -> Self {
        match control {
            ConfigControl::Toggle { value } => Self::Toggle(*value),
            ConfigControl::Slider { value, .. } => Self::Slider(*value),
            ConfigControl::Button { value } => Self::Button(value.clone()),
        }
    }
}

/// 全局配置和当前绑定的局部配置共用相同的值表。
pub type ConfigValues = BTreeMap<String, ConfigValue>;
