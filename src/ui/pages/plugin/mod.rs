//! 插件页面与声明式配置表单的模块入口。

pub(in crate::ui) mod configuration;
mod state;
mod view;

pub(in crate::ui) use state::ButtonIcons;
pub(in crate::ui) use state::Message;
pub(in crate::ui) use state::Page;
