//! 页面、配置目录与页面导航。

mod catalog;
pub(super) mod mapping;
mod plugin;
mod router;
pub(super) mod setting;

pub(super) use router::Message;
pub(super) use router::Page;
pub(super) use router::Pages;
