//! 平台提供实体身份和拓扑变更，SDL 统一采样、热插拔和反馈。

#![cfg(any(target_os = "windows", target_os = "linux"))]

mod api;
mod devices;
mod input;

pub use devices::Gamepads;

pub enum Interface {
    Physical {
        id: String,
        name: Option<String>,
        arrival: u64,
        wireless: bool,
    },
    Pending,
    Virtual,
    Unknown,
}

/// 设备树由平台查询，输入线程只在枚举或接口发生变化时解析身份。
pub trait Discovery {
    fn resolve(&self, path: &str) -> Interface;
    fn changed(&mut self) -> bool {
        false
    }
    fn same_path(&self, left: &str, right: &str) -> bool {
        left == right
    }
}

#[derive(Debug)]
pub struct LoadError(pub std::path::PathBuf, pub std::io::Error);

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.0.display(), self.1)
    }
}
impl std::error::Error for LoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.1)
    }
}
