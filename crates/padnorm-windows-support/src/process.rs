//! 桌面进程启动、本机进程通道及随宿主退出的子进程。

use std::ffi::OsStr;
use std::ffi::OsString;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::io::FromRawHandle;
use std::os::windows::io::OwnedHandle;
use std::os::windows::process::CommandExt;
use std::process::Child;
use std::process::Command;
use std::process::ExitCode;
use std::process::Stdio;
use std::ptr::null;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use tokio::io::AsyncRead;
use tokio::io::AsyncWrite;
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::net::windows::named_pipe::ServerOptions;
use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
use windows_sys::Win32::System::JobObjects::CreateJobObjectW;
use windows_sys::Win32::System::JobObjects::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
use windows_sys::Win32::System::JobObjects::JOBOBJECT_EXTENDED_LIMIT_INFORMATION;
use windows_sys::Win32::System::JobObjects::JobObjectExtendedLimitInformation;
use windows_sys::Win32::System::JobObjects::SetInformationJobObject;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

/// Windows 桌面直接使用当前进程环境。
pub fn prepare_desktop() -> io::Result<()> {
    Ok(())
}

/// 保留启动参数，等待新进程退出并传递执行结果。
pub fn relaunch_with_env(key: &str, value: &str) -> io::Result<ExitCode> {
    let status = Command::new(std::env::current_exe()?)
        .args(std::env::args_os().skip(1))
        .env(key, value)
        .status()?;
    Ok(if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

pub struct WorkerListener {
    endpoint: OsString,
    server: NamedPipeServer,
}

impl WorkerListener {
    pub fn bind() -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let endpoint = OsString::from(format!(
            r"\\.\pipe\padnorm-plugin-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(&endpoint)?;
        Ok(Self { endpoint, server })
    }

    /// 原样传给工作进程的本机通信标识。
    pub fn endpoint(&self) -> &OsStr {
        &self.endpoint
    }

    pub async fn accept(self) -> io::Result<impl AsyncRead + AsyncWrite + Unpin + Send> {
        self.server.connect().await?;
        Ok(self.server)
    }
}

pub fn connect_worker(
    endpoint: &OsStr,
) -> io::Result<impl AsyncRead + AsyncWrite + Unpin + Send + use<>> {
    ClientOptions::new().open(endpoint)
}

/// 在守卫释放或宿主退出时终止所管理的工作进程。
pub struct WorkerProcessGuard {
    _handle: OwnedHandle,
}

/// 配置后台启动，保留调用方设置的标准输入输出。
pub fn background(command: &mut Command) -> &mut Command {
    command.creation_flags(CREATE_NO_WINDOW)
}

pub fn spawn_worker(command: &mut Command) -> io::Result<(Child, WorkerProcessGuard)> {
    let raw_job = unsafe { CreateJobObjectW(null(), null()) };
    if raw_job.is_null() {
        return Err(io::Error::last_os_error());
    }
    let guard = WorkerProcessGuard {
        _handle: unsafe { OwnedHandle::from_raw_handle(raw_job) },
    };
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if unsafe {
        SetInformationJobObject(
            raw_job,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut child = background(command)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()?;
    if unsafe { AssignProcessToJobObject(raw_job, child.as_raw_handle()) } == 0 {
        let error = io::Error::last_os_error();
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok((child, guard))
}

#[cfg(feature = "test-support")]
#[path = "../tests/src/process_test.rs"]
pub mod test_support;
