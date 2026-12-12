//! 平台隔离租约与宿主设置、诊断之间的约定。

use std::io;

/// 终端可据此选择隔离操作的提示；诊断详情由错误来源提供。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorKind {
    Busy,
    InvalidResponse,
    IsolationUnconfirmed,
    RestoreTimedOut,
    RestoreFailed,
    IncompatibleSettings,
    SettingsChanged,
    PreparationFailed,
    PreparationTimedOut,
    InvalidDevice,
}

/// 宿主负责保存设置、记录诊断并保留应用的操作和清理错误。
pub struct Hooks {
    pub persist: fn(Persistence<'_>, &Reconcile<'_>) -> io::Result<Vec<String>>,
    pub sync: fn(only_existing: bool) -> io::Result<()>,
    pub report: Box<dyn Fn(Event, io::Error) + Send + Sync>,
    pub cleanup: fn(io::Error, io::Result<()>) -> io::Error,
}

/// 以宿主保存的映射和隔离记录为输入，返回释放租约后仍需隔离的设备。
pub type Reconcile<'a> = dyn Fn(Vec<String>, &mut OwnedEntries) -> Vec<String> + 'a;

#[derive(Clone, Copy)]
pub enum Persistence<'a> {
    Save,
    Read,
    ReadDevice(&'a str),
    Recover,
}

pub enum Event {
    PersistenceSave,
    PersistenceRestore,
    RestoreFailed,
    SuspendRestore,
    CycleFailed,
    RestoreRetry,
    SuspendedRestore,
    SuspendRetry,
}

/// 驱动状态修改前先持久化待处理条目，写完后再保存最终拥有的条目。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnedEntries {
    pub hidden_devices: Vec<String>,
    pub allowed_clients: Vec<String>,
    pub owns_activation: bool,
}
