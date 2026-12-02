//! 文件读写与配置持久化入口。

pub(crate) mod background;
pub(crate) mod catalog;
pub(crate) mod io;
mod store;

pub(crate) use store::directory;
