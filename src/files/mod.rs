//! 文件读写、配置持久化及原生文件选择入口。

pub(crate) mod catalog;
#[cfg(padnorm_desktop)]
pub(crate) mod dialog;
mod export;
mod import;
pub(crate) mod io;
mod store;

pub(crate) use store::directory;
