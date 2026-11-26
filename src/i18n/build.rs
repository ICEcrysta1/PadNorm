//! Cargo 构建过程使用简体中文的共享路径错误文案。

#[path = "locales/zh-hans.rs"]
mod build_locale;

macro_rules! i18n {
    ($key:ident, $($args:tt)*) => {
        format!(crate::build_i18n::build_locale::message!($key), $($args)*)
    };
}

#[path = "path_error.rs"]
mod path_error;
