//! 文件读写与配置持久化入口。

pub mod background;
pub mod catalog;
pub(crate) mod io;
mod store;

pub use store::directory;
