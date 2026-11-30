//! 编译期本地化模块及应用入口。

pub(crate) mod display;
#[macro_use]
mod language;
mod locales;
#[cfg_attr(not(padnorm_desktop), allow(dead_code))]
#[expect(
    clippy::disallowed_macros,
    reason = "统一文案函数在此生成并检查各语言的格式参数"
)]
#[macro_use]
pub(crate) mod message;
#[expect(
    clippy::disallowed_macros,
    reason = "与独立构建脚本共用路径错误文案的展开位置"
)]
mod paths;

#[cfg(padnorm_desktop)]
pub(crate) use display::APP_BRAND;
#[cfg(padnorm_desktop)]
pub(crate) use display::APP_NAME;
#[cfg(padnorm_desktop)]
pub(crate) use display::APP_VERSION;
#[cfg(padnorm_desktop)]
pub(crate) use display::button_label;
pub(crate) use display::localized_text;
#[cfg(padnorm_desktop)]
pub(crate) use display::milliseconds;
#[cfg(padnorm_desktop)]
pub(crate) use display::percent;
#[cfg(padnorm_desktop)]
pub(crate) use display::sensitivity;
pub use language::Language;
pub(crate) use language::language;
pub(crate) use language::set_language;
pub(crate) use language::subscribe;
