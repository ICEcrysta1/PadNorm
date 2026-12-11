//! 在手柄会话内独占 Linux evdev 事件，保持 SDL 的输入客户端可读。

use std::fs;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::fd::FromRawFd;
use std::os::fd::RawFd;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::discovery::DeviceNode;

// Linux x86_64 的 _IOW('E', 0x90, int)。
const EVIOCGRAB: libc::c_ulong = 0x4004_4590;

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

#[derive(Debug)]
pub struct Error {
    kind: ErrorKind,
    source: io::Error,
}

impl Error {
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    fn wrap(kind: ErrorKind, source: io::Error) -> io::Error {
        io::Error::new(source.kind(), Self { kind, source })
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.source.fmt(formatter)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

pub type Reconcile<'a> = dyn Fn(Vec<String>, &mut OwnedEntries) -> Vec<String> + 'a;

pub struct Hooks {
    pub persist: fn(Persistence<'_>, &Reconcile<'_>) -> io::Result<Vec<String>>,
    pub sync: fn(bool) -> io::Result<()>,
    pub report: Box<dyn Fn(Event, io::Error) + Send + Sync>,
    pub cleanup: fn(io::Error, io::Result<()>) -> io::Error,
}

#[derive(Clone, Copy)]
pub enum Persistence<'a> {
    Save,
    Read,
    ReadDevice(&'a str),
    Recover,
}

#[derive(Clone, Copy)]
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

#[derive(Clone, Default, PartialEq, Eq)]
pub struct OwnedEntries {
    pub hidden_devices: Vec<String>,
    pub allowed_clients: Vec<String>,
    pub owns_activation: bool,
}

pub fn sync_persistent(
    _: &[String],
    previous: OwnedEntries,
    _: impl FnMut(&OwnedEntries) -> io::Result<()>,
) -> io::Result<OwnedEntries> {
    // Linux 只在当前会话持有内核租约；退出后由内核解除，启动恢复时重新接管。
    Ok(previous)
}

pub fn run_internal_task_if_requested(_: Hooks) -> io::Result<bool> {
    Ok(false)
}

pub fn isolation_targets(id: &str) -> io::Result<Vec<String>> {
    DeviceNode::find(id)?;
    Ok(vec![id.to_owned()])
}

#[derive(Clone, Copy)]
pub struct OutputPreparation;

impl OutputPreparation {
    pub const fn for_devices(_: bool, _: bool) -> Self {
        Self
    }

    pub const fn reopens_input(self) -> bool {
        false
    }
}

pub struct Preparation {
    id: String,
}

impl Preparation {
    pub fn for_missing_input(_: &str, _: u64, _: &[String]) -> Option<Self> {
        None
    }

    pub fn for_device(id: &str, _: bool, _: bool, _: bool) -> io::Result<Self> {
        DeviceNode::find(id).map_err(|error| Error::wrap(ErrorKind::InvalidDevice, error))?;
        Ok(Self { id: id.to_owned() })
    }

    pub const fn reopens_input(&self) -> bool {
        false
    }
}

pub fn activate<T>(
    _: Hooks,
    preparation: Preparation,
    _: impl FnOnce() -> io::Result<T>,
) -> io::Result<(HidingLease, Option<T>)> {
    let mut lease = HidingLease {
        id: preparation.id,
        devices: Vec::new(),
    };
    let _ = lease.refresh(false)?;
    Ok((lease, None))
}

pub struct HidingLease {
    id: String,
    devices: Vec<Grab>,
}

impl HidingLease {
    pub fn attach_output<T>(
        &self,
        _: OutputPreparation,
        open_output: impl FnOnce() -> io::Result<T>,
    ) -> io::Result<T> {
        open_output()
    }

    pub fn refresh(
        &mut self,
        _: bool,
    ) -> io::Result<Option<impl FnOnce() -> io::Result<()> + use<>>> {
        let result = self.grab_events();
        result
            .map(|()| None::<fn() -> io::Result<()>>)
            .map_err(|error| {
                let kind = if error.raw_os_error() == Some(libc::EBUSY) {
                    ErrorKind::Busy
                } else {
                    ErrorKind::PreparationFailed
                };
                Error::wrap(kind, error)
            })
    }

    fn grab_events(&mut self) -> io::Result<()> {
        let source = DeviceNode::find(&self.id)?;
        let paths = source.event_paths()?;
        let sdl_input = source.is_evdev().then_some(&source.path);
        if paths.is_empty() || sdl_input.is_some_and(|input| !paths.contains(input)) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "找不到可隔离的 evdev 接口",
            ));
        }
        let mut current = Vec::with_capacity(paths.len());
        let mut added = Vec::new();
        for path in paths {
            let identity = Identity::from(&fs::metadata(&path)?);
            if !self
                .devices
                .iter()
                .any(|device| device.identity == identity)
            {
                let shared = sdl_descriptor(identity)?;
                let file = match shared {
                    Some(file) => file,
                    None if sdl_input.is_some_and(|input| *input == path) => {
                        return Err(io::Error::new(
                            io::ErrorKind::Unsupported,
                            "找不到 SDL 正在读取的 evdev 句柄",
                        ));
                    }
                    None => File::open(path)?,
                };
                if Identity::from(&file.metadata()?) != identity {
                    return Err(io::Error::new(
                        io::ErrorKind::NotConnected,
                        "隔离过程中输入设备发生变化",
                    ));
                }
                ioctl_grab(file.as_raw_fd(), true)?;
                added.push(Grab { identity, file });
            }
            current.push(identity);
        }
        // 新清单的句柄全部取得后才放掉消失的接口；中途失败由局部租约回滚。
        self.devices
            .retain(|device| current.contains(&device.identity));
        self.devices.extend(added);
        Ok(())
    }

    pub fn release(&mut self) -> io::Result<()> {
        let mut result = Ok(());
        for device in self.devices.drain(..) {
            result = result.and(device.release());
        }
        result.map_err(|error| Error::wrap(ErrorKind::RestoreFailed, error))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    dev: u64,
    inode: u64,
    rdev: u64,
}

impl From<&fs::Metadata> for Identity {
    fn from(metadata: &fs::Metadata) -> Self {
        Self {
            dev: metadata.dev(),
            inode: metadata.ino(),
            rdev: metadata.rdev(),
        }
    }
}

fn sdl_descriptor(identity: Identity) -> io::Result<Option<File>> {
    // 复制 SDL 的文件描述符可共享同一 evdev 客户端队列；重新打开设备会创建其他客户端。
    let directory = Path::new("/proc/self/fd");
    let mut descriptors = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let Some(descriptor) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<RawFd>().ok())
        else {
            continue;
        };
        if entry
            .path()
            .metadata()
            .is_ok_and(|metadata| Identity::from(&metadata) == identity)
        {
            descriptors.push(descriptor);
        }
    }
    // 先完成枚举，避免随后建立的副本被当作第二个独立读取句柄。
    let mut found = None;
    for descriptor in descriptors {
        let duplicate = unsafe { libc::fcntl(descriptor, libc::F_DUPFD_CLOEXEC, 0) };
        if duplicate < 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::EBADF) {
                continue;
            }
            return Err(error);
        }
        // 原 fd 可能在检查与复制间关闭并重用；再校验受所有权保护的副本。
        let file = unsafe { File::from_raw_fd(duplicate) };
        if Identity::from(&file.metadata()?) == identity && found.replace(file).is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "同一 evdev 接口对应多个读取句柄",
            ));
        }
    }
    Ok(found)
}

struct Grab {
    identity: Identity,
    file: File,
}

impl Grab {
    fn release(&self) -> io::Result<()> {
        // SDL 仍可能持有同一文件描述，必须显式释放，而不能仅关闭副本。
        match ioctl_grab(self.file.as_raw_fd(), false) {
            Err(error) if matches!(error.raw_os_error(), Some(libc::ENODEV | libc::EINVAL)) => {
                Ok(())
            }
            result => result,
        }
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

fn ioctl_grab(descriptor: RawFd, grab: bool) -> io::Result<()> {
    loop {
        if unsafe { libc::ioctl(descriptor, EVIOCGRAB, usize::from(grab)) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}
