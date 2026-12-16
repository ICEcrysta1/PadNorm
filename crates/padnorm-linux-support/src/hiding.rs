//! 在手柄会话内独占 Linux evdev 事件，保持 SDL 的输入客户端可读。

use std::env;
use std::ffi::CString;
use std::ffi::OsStr;
use std::fs;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::fd::FromRawFd;
use std::os::fd::RawFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use padnorm_gamepad::discovery::DeviceInfo;
use padnorm_gamepad::isolation::ErrorKind;
use padnorm_gamepad::isolation::Hooks;
use padnorm_gamepad::isolation::OwnedEntries;
use padnorm_gamepad::models::OutputKind;
use padnorm_sdl::Gamepads;

use crate::discovery::DeviceNode;
use crate::virtual_usb;

// Linux x86_64 的 _IOW('E', 0x90, int)。
const EVIOCGRAB: libc::c_ulong = 0x4004_4590;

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

pub fn sync_persistent(
    _: &[String],
    previous: OwnedEntries,
    _: impl FnMut(&OwnedEntries) -> io::Result<()>,
) -> io::Result<OwnedEntries> {
    // Linux 只在当前会话持有内核租约；退出后由内核解除，启动恢复时重新接管。
    Ok(previous)
}

const SETUP: &str = "--configure-linux-gamepad";

pub fn run_internal_task_if_requested(_: Hooks) -> io::Result<bool> {
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(SETUP)) {
        return Ok(false);
    }
    // 只执行随程序编译的配置任务，不加载配置目录中的脚本或插件。
    Err(Command::new("/bin/sh")
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("PKEXEC_UID", env::var_os("PKEXEC_UID").unwrap_or_default())
        .args(["-eu", "-c", include_str!("permissions.sh"), SETUP])
        .args(args)
        .exec())
}

fn accessible(path: &Path, mode: libc::c_int) -> bool {
    let Ok(path) = CString::new(path.as_os_str().as_encoded_bytes()) else {
        return false;
    };
    // 路径在调用期间保持有效，access 使用实际用户身份且不会打开输入设备。
    unsafe { libc::access(path.as_ptr(), mode) == 0 }
}

pub fn authorize(pads: &mut Gamepads, device: &mut DeviceInfo) -> io::Result<bool> {
    let node = DeviceNode::find(&device.id)?;
    let hid = node.hid();
    let input = hid.is_some_and(|hid| {
        fs::read_dir(hid.join("hidraw")).is_ok_and(|entries| {
            entries.filter_map(Result::ok).any(|entry| {
                !accessible(
                    &Path::new("/dev").join(entry.file_name()),
                    libc::R_OK | libc::W_OK,
                )
            })
        })
    }) || node
        .event_paths()?
        .iter()
        .any(|path| !accessible(path, libc::R_OK));
    let output = virtual_usb::prepare().is_err()
        || !accessible(Path::new("/dev/uinput"), libc::W_OK)
        || !(accessible(Path::new("/run/vhci_hcd"), libc::W_OK)
            || accessible(Path::new("/run/vhci_hcd/port0"), libc::W_OK));
    if !input && !output {
        return Ok(true);
    }
    let mut command = Command::new("/usr/bin/pkexec");
    command
        .arg("--disable-internal-agent")
        .arg(env::current_exe()?)
        .arg(SETUP);
    if input {
        command.arg(
            hid.and_then(Path::file_name)
                .ok_or(io::ErrorKind::Unsupported)?,
        );
    } else {
        command.arg("-");
    }
    if output {
        command.arg("--virtual-output");
    }
    let mut request = || {
        command
            .output()
            .map_err(|error| io::Error::new(error.kind(), format!("无法运行 pkexec：{error}")))
    };
    let result = if input {
        pads.with_closed(|error, _| error, request)?
    } else {
        request()?
    };
    match result.status.code() {
        Some(0) => {}
        Some(126) => return Ok(false),
        Some(127) => {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "未获得系统授权，请确认桌面的 polkit 认证代理正在运行",
            ));
        }
        _ => {
            return Err(io::Error::other(format!(
                "配置手柄权限失败：{}",
                String::from_utf8_lossy(&result.stderr).trim()
            )));
        }
    }
    if output {
        crate::input::prepare();
    }
    if input {
        // SDL 重新打开后可能从 evdev 改用 hidraw，必须仍是同一个内核 HID 实例。
        *device = pads
            .devices()
            .find(|pad| {
                pad.can_takeover
                    && DeviceNode::find(&pad.id).is_ok_and(|current| current.hid() == hid)
            })
            .ok_or(io::ErrorKind::NotConnected)?
            .clone();
    }
    Ok(true)
}

pub fn isolation_targets(id: &str) -> io::Result<Vec<String>> {
    DeviceNode::find(id)?;
    Ok(vec![id.to_owned()])
}

/// evdev 只在会话期间独占，使用 SDL 已打开的事件描述符。
pub fn takeover<T>(
    pads: &mut Gamepads,
    expected: &DeviceInfo,
    hooks: Hooks,
    kind: OutputKind,
    open: impl FnOnce() -> io::Result<T>,
) -> io::Result<(HidingLease, T)> {
    let device = pads
        .device(&expected.id)
        .filter(|device| device.can_takeover)
        .ok_or(io::ErrorKind::NotConnected)?;
    let mut lease = HidingLease {
        id: device.id.clone(),
        devices: Vec::new(),
    };
    match lease.attach_output(pads, kind, open) {
        Ok(output) => Ok((lease, output)),
        Err(error) => Err((hooks.cleanup)(error, lease.release())),
    }
}

pub struct HidingLease {
    id: String,
    devices: Vec<Grab>,
}

impl HidingLease {
    pub fn attach_output<T>(
        &mut self,
        _: &mut Gamepads,
        _: OutputKind,
        open: impl FnOnce() -> io::Result<T>,
    ) -> io::Result<T> {
        self.grab_events().map_err(|error| {
            let kind = if error.raw_os_error() == Some(libc::EBUSY) {
                ErrorKind::Busy
            } else {
                ErrorKind::PreparationFailed
            };
            Error::wrap(kind, error)
        })?;
        open()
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
            let access_error = |error: io::Error| {
                if error.kind() == io::ErrorKind::PermissionDenied {
                    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
                } else {
                    error
                }
            };
            let identity = Identity::from(&fs::metadata(&path).map_err(access_error)?);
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
                    None => File::open(&path).map_err(access_error)?,
                };
                if Identity::from(&file.metadata()?) != identity {
                    return Err(io::Error::new(
                        io::ErrorKind::NotConnected,
                        "隔离过程中输入设备发生变化",
                    ));
                }
                ioctl_grab(file.as_raw_fd(), true).map_err(access_error)?;
                added.push(Grab {
                    identity,
                    file: Some(file),
                });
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
        for mut device in self.devices.drain(..) {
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
    file: Option<File>,
}

impl Grab {
    fn release(&mut self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        // SDL 仍可能持有同一文件描述。显式解锁后归还副本，失败时由析构重试。
        if let Err(error) = ioctl_grab(file.as_raw_fd(), false)
            && !matches!(error.raw_os_error(), Some(libc::ENODEV | libc::EINVAL))
        {
            return Err(error);
        }
        self.file = None;
        Ok(())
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
