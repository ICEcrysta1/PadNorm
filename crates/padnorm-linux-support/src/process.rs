//! 桌面进程启动、插件工作进程的本机通信与退出管理。

use std::ffi::CStr;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::io;
use std::os::fd::AsRawFd;
use std::os::fd::FromRawFd;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Child;
use std::process::Command;
use std::process::ExitCode;
use std::process::Stdio;

use tokio::net::UnixListener;
use tokio::net::UnixStream;

/// 原生 Wayland 窗口不需要 X11，避免 EGL 探测时等待无响应的 XWayland。
pub fn prepare_desktop() -> io::Result<()> {
    if std::env::var("WAYLAND_DISPLAY").is_ok_and(|name| !name.is_empty())
        && std::env::var_os("DISPLAY").is_some_and(|name| !name.is_empty())
    {
        return Err(current_command()?.env_remove("DISPLAY").exec());
    }
    Ok(())
}

/// 保留启动参数，替换当前进程映像。
pub fn relaunch_with_env(key: &str, value: &str) -> io::Result<ExitCode> {
    Err(current_command()?.env(key, value).exec())
}

fn current_command() -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args(std::env::args_os().skip(1));
    Ok(command)
}

pub struct WorkerListener {
    socket: UnixListener,
    path: SocketPath,
}

struct SocketPath {
    root: PathBuf,
    endpoint: PathBuf,
}

impl SocketPath {
    fn new() -> io::Result<Self> {
        // Unix 路径套接字有长度上限，使用短路径和仅用户可访问的独占目录。
        let mut template = *b"/tmp/padnorm-worker-XXXXXX\0";
        let root = unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) };
        if root.is_null() {
            return Err(io::Error::last_os_error());
        }
        let root = unsafe { CStr::from_ptr(root) }.to_bytes();
        let root = PathBuf::from(OsString::from_vec(root.to_vec()));
        let endpoint = root.join("ipc");
        Ok(Self { root, endpoint })
    }
}

impl Drop for SocketPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.endpoint);
        let _ = std::fs::remove_dir(&self.root);
    }
}

impl WorkerListener {
    pub fn bind() -> io::Result<Self> {
        let path = SocketPath::new()?;
        let socket = UnixListener::bind(&path.endpoint)?;
        Ok(Self { socket, path })
    }

    pub fn endpoint(&self) -> &OsStr {
        self.path.endpoint.as_os_str()
    }

    pub async fn accept(self) -> io::Result<UnixStream> {
        self.socket.accept().await.map(|(stream, _)| stream)
    }
}

pub fn connect_worker(endpoint: &OsStr) -> io::Result<UnixStream> {
    let socket = std::os::unix::net::UnixStream::connect(endpoint)?;
    socket.set_nonblocking(true)?;
    UnixStream::from_std(socket)
}

/// 使用进程描述符回收工作进程，避免向复用进程号后的进程发送信号。
pub struct WorkerProcessGuard(OwnedFd);

impl Drop for WorkerProcessGuard {
    fn drop(&mut self) {
        unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                self.0.as_raw_fd(),
                libc::SIGKILL,
                std::ptr::null::<libc::siginfo_t>(),
                0u32,
            );
        }
    }
}

/// Unix 创建子进程时不打开新终端，沿用调用方设定的重定向。
pub fn background(command: &mut Command) -> &mut Command {
    command
}

pub fn spawn_worker(command: &mut Command) -> io::Result<(Child, WorkerProcessGuard)> {
    let owner = std::process::id() as libc::pid_t;
    // 即使宿主被强制终止，内核也会关闭工作进程。仅执行 fork 后安全的系统调用。
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(
                libc::PR_SET_PDEATHSIG,
                libc::SIGKILL as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
            ) < 0
            {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() != owner {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            Ok(())
        });
    }
    let mut child = background(command)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()?;
    match pidfd(child.id()) {
        Ok(fd) => Ok((child, WorkerProcessGuard(fd))),
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(error)
        }
    }
}

fn pidfd(pid: u32) -> io::Result<OwnedFd> {
    let pid = libc::pid_t::try_from(pid).map_err(|_| io::ErrorKind::InvalidInput)?;
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0u32) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd as libc::c_int) })
}

#[cfg(feature = "test-support")]
#[path = "../tests/src/process_test.rs"]
pub mod test_support;
