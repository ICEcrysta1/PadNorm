//! 接管期间独占 evdev 并隔离同一实体的 hidraw，保留 SDL 已打开的输入。

use std::env;
use std::ffi::CString;
use std::ffi::OsStr;
use std::fs;
use std::fs::File;
use std::io;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Write;
use std::os::fd::AsFd;
use std::os::fd::AsRawFd;
use std::os::fd::FromRawFd;
use std::os::fd::OwnedFd;
use std::os::fd::RawFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Child;
use std::process::Command;
use std::process::ExitStatus;
use std::process::Stdio;
use std::time::Duration;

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
    recover_if_needed().map_err(|error| Error::wrap(ErrorKind::RestoreFailed, error))?;
    Ok(previous)
}

fn recover_if_needed() -> io::Result<()> {
    // 授权子进程持有目录锁。只有上次清理未完成、且没有活动会话时才请求恢复。
    let path = format!("/run/padnorm-lease-{}", rustix::process::getuid().as_raw());
    match File::open(path) {
        Ok(directory) if directory.try_lock().is_ok() => {
            drop(directory);
            let result = helper()?.arg("--recover").output()?;
            if !result.status.success() {
                let detail = String::from_utf8_lossy(&result.stdout);
                return Err(io::Error::other(format!(
                    "未能恢复手柄权限，下次启动时将重试（{}）",
                    if detail.trim().is_empty() {
                        "未获得授权或恢复任务中断"
                    } else {
                        detail.trim()
                    }
                )));
            }
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    Ok(())
}

const SETUP: &str = "--configure-linux-gamepad";

fn helper() -> io::Result<Command> {
    let mut command = Command::new("/usr/bin/pkexec");
    command
        .arg("--disable-internal-agent")
        .arg(env::current_exe()?)
        .arg(SETUP);
    Ok(command)
}

pub fn run_internal_task_if_requested(_: Hooks) -> io::Result<bool> {
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(SETUP)) {
        return Ok(false);
    }
    let uid = env::var("PKEXEC_UID")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|uid| *uid != 0 && rustix::process::geteuid().is_root())
        .ok_or(io::ErrorKind::PermissionDenied)?;
    let args = args.collect::<Vec<_>>();
    let path = "/usr/sbin:/usr/bin:/sbin:/bin";
    if args.first().is_some_and(|arg| arg != "--recover") {
        let status = Command::new("modprobe")
            .env_clear()
            .env("PATH", path)
            .args(["-a", "vhci_hcd", "uinput"])
            .status()?;
        if !status.success() {
            writeln!(io::stdout(), "无法加载 vhci_hcd 或 uinput")?;
            return Ok(true);
        }
        if let Err(error) = crate::input::send_devices() {
            writeln!(io::stdout(), "创建虚拟键鼠失败：{error}")?;
            return Ok(true);
        }
    }
    Err(Command::new("/bin/bash")
        .env_clear()
        .env("PATH", path)
        .env("PKEXEC_UID", uid.to_string())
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

pub fn authorize(
    pads: &mut Gamepads,
    device: &mut DeviceInfo,
) -> io::Result<Option<Authorization>> {
    let node = DeviceNode::find(&device.id)?;
    let hid = node.hid();
    let mut inputs = node.event_paths()?;
    inputs.retain(|path| !accessible(path, libc::R_OK));
    let raw = node.hidraw_path()?;
    if let Some(path) = &raw
        && !accessible(path, libc::R_OK | libc::W_OK)
    {
        inputs.push(path.clone());
    }
    let mut command = helper()?;
    command.arg(hid.and_then(Path::file_name).unwrap_or(OsStr::new("-")));
    if raw.is_some() {
        command.arg("--hidraw");
    }
    command.args(inputs.iter().filter_map(|p| p.file_name()));
    if inputs.is_empty() {
        return Authorization::start(command);
    }
    let task = pads.with_closed(|error, _| error, || Authorization::start(command))?;
    if task.is_some() {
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
    Ok(task)
}

/// 共享一次授权。标准输入是匿名双向套接字，子进程只接受本次接管的设备与回环端口。
pub struct Authorization {
    child: Child,
    control: UnixStream,
    devices: Option<crate::input::Devices>,
}

impl Authorization {
    fn start(mut command: Command) -> io::Result<Option<Self>> {
        let (control, peer) = UnixStream::pair()?;
        let mut child = command
            .stdin(OwnedFd::from(peer))
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| io::Error::new(error.kind(), format!("无法运行 pkexec：{error}")))?;
        if let Err(error) = reply(&mut child) {
            drop(control);
            return match child.wait()?.code() {
                Some(126) => Ok(None),
                Some(127) => Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "未获得系统授权，请确认桌面的 polkit 认证代理正在运行",
                )),
                _ => Err(error),
            };
        }
        Ok(Some(Self {
            child,
            control,
            devices: None,
        }))
    }

    fn ensure_isolated(&mut self, node: &DeviceNode) -> io::Result<()> {
        if self.devices.is_some() {
            return Ok(());
        }
        let devices = crate::input::Devices::receive(&self.control)?;
        if let Some(path) = node.hidraw_path()? {
            let proof = File::open(path)?;
            writeln!(self.control, "{} {}", std::process::id(), proof.as_raw_fd())?;
            reply(&mut self.child)?;
        }
        self.devices = Some(devices);
        Ok(())
    }

    pub(crate) fn attach(&mut self, port: u16, bus: u32) -> io::Result<()> {
        writeln!(self.control, "{port} {bus}")?;
        reply(&mut self.child)
    }

    fn finish(&mut self) -> io::Result<ExitStatus> {
        self.devices = None;
        let _ = self.control.shutdown(std::net::Shutdown::Write);
        self.child.wait()
    }
}

impl Drop for Authorization {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn reply(child: &mut Child) -> io::Result<()> {
    let mut line = String::new();
    let stdout = child.stdout.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
    BufReader::new(stdout).read_line(&mut line)?;
    match line.trim_end() {
        "OK" => Ok(()),
        "" => Err(io::Error::other("手柄授权任务未确认操作")),
        message => Err(io::Error::other(message.to_owned())),
    }
}

pub fn isolation_targets(id: &str) -> io::Result<Vec<String>> {
    DeviceNode::find(id)?;
    Ok(vec![id.to_owned()])
}

/// 初次接管和切换输出统一经过当前实体的隔离租约。
pub fn takeover<T>(
    pads: &mut Gamepads,
    expected: &DeviceInfo,
    authorization: Authorization,
    hooks: Hooks,
    kind: OutputKind,
    open: impl FnOnce(bool) -> io::Result<(T, u16, u32)>,
) -> io::Result<(HidingLease, T)> {
    let device = pads
        .device(&expected.id)
        .filter(|device| device.can_takeover)
        .ok_or(io::ErrorKind::NotConnected)?;
    let source = DeviceNode::find(&device.id).map_err(preparation_error)?;
    let mut lease = HidingLease {
        identity: Identity::from(&fs::metadata(&source.path).map_err(preparation_error)?),
        source,
        devices: Vec::new(),
        authorization,
    };
    match lease.attach_output(pads, kind, open) {
        Ok(output) => Ok((lease, output)),
        Err(error) => Err((hooks.cleanup)(error, lease.release())),
    }
}

fn preparation_error(error: io::Error) -> io::Error {
    let kind = if error.raw_os_error() == Some(libc::EBUSY) {
        ErrorKind::Busy
    } else {
        ErrorKind::PreparationFailed
    };
    Error::wrap(kind, error)
}

pub struct HidingLease {
    source: DeviceNode,
    identity: Identity,
    devices: Vec<Grab>,
    authorization: Authorization,
}

impl HidingLease {
    pub fn check_isolation(&self) -> io::Result<()> {
        // 应答只在同步请求期间出现。其余时间管道可读意味着授权任务已经出错或开始清理。
        let stdout = self
            .authorization
            .child
            .stdout
            .as_ref()
            .ok_or(io::ErrorKind::BrokenPipe)?;
        if crate::wait::wait_readable(stdout.as_fd(), Duration::ZERO)? {
            return Err(Error::wrap(
                ErrorKind::IsolationUnconfirmed,
                io::Error::other("手柄授权任务已中断"),
            ));
        }
        Ok(())
    }

    pub fn attach_output<T>(
        &mut self,
        pads: &mut Gamepads,
        _: OutputKind,
        open: impl FnOnce(bool) -> io::Result<(T, u16, u32)>,
    ) -> io::Result<T> {
        self.check_isolation()?;
        // 旧租约的 hidraw 规则只覆盖原内核实例，回退挂接也不能接管重连后的同名节点。
        self.identity.verify(&self.source.path)?;
        self.grab_inputs()
            .and_then(|()| self.authorization.ensure_isolated(&self.source))
            .map_err(preparation_error)?;
        let output = virtual_usb::attach(&mut self.authorization, open)?;
        pads.poll(|_, _| {})?;
        self.identity.verify(&self.source.path)?;
        Ok(output)
    }

    fn grab_inputs(&mut self) -> io::Result<()> {
        let source = &self.source;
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
        // 先关闭键鼠句柄并等待原任务退出。只有清理未完成才再次请求授权，析构不重复弹窗。
        let restored = self.authorization.finish().and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                recover_if_needed()
            }
        });
        result
            .and(restored)
            .map_err(|error| Error::wrap(ErrorKind::RestoreFailed, error))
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

impl Identity {
    fn verify(self, path: &Path) -> io::Result<()> {
        match fs::metadata(path) {
            Ok(metadata) if Self::from(&metadata) == self => Ok(()),
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Err(io::ErrorKind::NotConnected.into()),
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

#[cfg(test)]
#[path = "../tests/src/hiding_test.rs"]
mod tests;
