//! 通用文件读写、可恢复的目录替换、路径校验、变更监视与可中断等待。

mod directory;
mod io;
mod paths;
pub mod wait;
pub mod watch;

pub use directory::DirectoryChange;
pub use directory::DirectoryRecovery;
pub use directory::change_directory;
pub use directory::recover_directories;
pub use io::ConfigFile;
pub use io::FileError;
pub use io::WriteMode;
pub use io::copy_if_changed;
pub use io::read_bytes;
pub use io::read_if_present;
pub use io::read_or_create_text;
pub use io::read_text;
pub use io::save_file;
pub use io::save_stream;
pub use paths::PathError;
pub use paths::checked_target;
