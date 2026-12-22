//! 文件读写与配置持久化入口。

pub mod background;
pub mod catalog;
mod store;
pub(crate) mod watch;

pub use store::directory;
