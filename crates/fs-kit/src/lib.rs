//! 通用文件读写、条件替换、路径校验、变更监视与可中断等待。

mod io;
mod paths;
pub mod wait;
pub mod watch;

pub use io::FileError;
pub use io::WriteMode;
pub use io::copy_if_changed;
pub use io::read_bytes;
pub use io::read_if_present;
pub use io::read_or_create_text;
pub use io::read_text;
pub use io::repair_file;
pub use io::save_config;
pub use io::save_file;
pub use io::save_stream;
pub use paths::PathError;
pub use paths::checked_target;
