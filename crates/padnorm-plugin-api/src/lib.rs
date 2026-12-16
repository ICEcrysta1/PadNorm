//! 插件清单、配置及宿主与 Lua 插件交换的输入输出数据。
//! 映射处理与会话调度由宿主负责，插件不读取设备报告或直接提交设备事件。

#![forbid(unsafe_code)]

mod config;
mod frame;
mod input;
mod manifest;
mod theme;

pub use config::ConfigControl;
pub use config::ConfigField;
pub use config::ConfigForm;
pub use config::ConfigScope;
pub use config::ConfigValue;
pub use config::ConfigValues;
pub use frame::ActiveBinding;
pub use frame::ControlMap;
pub use frame::InputControls;
pub use frame::InputFrame;
pub use frame::OutputFrame;
pub use frame::ResetReason;
pub use frame::StickContribution;
pub use frame::StickMix;
pub use frame::TriggerContribution;
pub use input::Axis;
pub use input::AxisInput;
pub use input::AxisKind;
pub use input::Button;
pub use input::ButtonState;
pub use input::PhysicalControl;
pub use input::RawInputSnapshot;
pub use input::StickInput;
pub use input::TouchpadContact;
pub use input::TouchpadState;
pub use manifest::ControlDeclaration;
pub use manifest::ControlKind;
pub use manifest::DEFAULT_LANGUAGE;
pub use manifest::LocalizedText;
pub use manifest::Manifest;
pub use manifest::ThemeDeclaration;
pub use theme::Easing;
pub use theme::ThemeAppearance;
pub use theme::ThemeMotion;
pub use theme::ThemeRadii;
