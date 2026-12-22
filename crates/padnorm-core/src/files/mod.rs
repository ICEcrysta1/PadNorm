//! 目录发现、文件读写与配置持久化入口。

pub mod background;
pub mod catalog;
mod store;
pub(crate) mod watch;

pub(crate) use catalog::discover;
pub use store::directory;
