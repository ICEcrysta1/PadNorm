//! 按手柄 HID/XUSB 实例隔离，USB按实例组重连；独立监护进程在主进程退出后归还设备。

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::process::Child;
use std::process::Command;
use std::process::ExitStatus;
use std::process::Stdio;
use std::ptr::null;
use std::ptr::null_mut;
use std::sync::mpsc;
use std::time::Duration;

use fs_kit::wait::retry;
use fs_kit::wait::wait_for;
use padnorm_gamepad::discovery::Connection;
use padnorm_gamepad::discovery::DeviceInfo;
use padnorm_gamepad::discovery::RememberedDevice;
use padnorm_gamepad::isolation::ErrorKind;
use padnorm_gamepad::isolation::Event;
use padnorm_gamepad::isolation::Hooks;
use padnorm_gamepad::isolation::OwnedEntries;
use padnorm_gamepad::isolation::Persistence;
use padnorm_gamepad::models;
use padnorm_gamepad::models::OutputKind;
use padnorm_gamepad::models::UsbOutput;
use padnorm_sdl::Gamepads;
use padnorm_sdl::Interface;
use serde::Deserialize;
use serde::Serialize;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_DISABLE_UI_NOT_OK;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Disable_DevNode;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Enable_DevNode;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Locate_DevNodeW;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CR_REMOVE_VETOED;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::DN_STARTED;
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_DevNodeStatus;
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_LastArrivalDate;
use windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_FILETIME;
use windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_UINT32;
use windows_sys::Win32::Devices::Usb::IOCTL_USB_HUB_CYCLE_PORT;
use windows_sys::Win32::Devices::Usb::USB_CYCLE_PORT_PARAMS;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;
use windows_sys::Win32::Foundation::GENERIC_READ;
use windows_sys::Win32::Foundation::GENERIC_WRITE;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Foundation::WAIT_FAILED;
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
use windows_sys::Win32::Storage::FileSystem::CreateFileW;
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_WRITE;
use windows_sys::Win32::Storage::FileSystem::OPEN_EXISTING;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Threading::CreateEventW;
use windows_sys::Win32::System::Threading::EVENT_MODIFY_STATE;
use windows_sys::Win32::System::Threading::GetCurrentProcess;
use windows_sys::Win32::System::Threading::INFINITE;
use windows_sys::Win32::System::Threading::OpenEventW;
use windows_sys::Win32::System::Threading::OpenProcess;
use windows_sys::Win32::System::Threading::PROCESS_NAME_NATIVE;
use windows_sys::Win32::System::Threading::PROCESS_SYNCHRONIZE;
use windows_sys::Win32::System::Threading::QueryFullProcessImageNameW;
use windows_sys::Win32::System::Threading::ResetEvent;
use windows_sys::Win32::System::Threading::SYNCHRONIZATION_SYNCHRONIZE;
use windows_sys::Win32::System::Threading::SetEvent;
use windows_sys::Win32::System::Threading::WaitForMultipleObjects;
use windows_sys::Win32::System::Threading::WaitForSingleObject;

use crate::discovery::bluetooth_disconnected;
use crate::discovery::check_config;
use crate::discovery::device_instance_id;
use crate::discovery::device_instances;
use crate::discovery::device_property;
use crate::discovery::interface_instance;
use crate::discovery::isolation_instances;
use crate::discovery::physical_interface;
use crate::discovery::same_path;
use crate::discovery::usb_device;
use crate::discovery::uses_xinput_slot;
use crate::discovery::wide;
use crate::discovery::xusb_started;
use crate::process::background;

const GUARDIAN_ARGUMENT: &str = "--hidhide-guardian";
const CYCLE_ARGUMENT: &str = "--cycle-gamepad-usb-port";
const SUSPEND_ARGUMENT: &str = "--suspend-gamepad-usb-device";
// 所有型号共用 HidHide 的全局配置锁。
const LEASE_EVENT: &str = r"Global\PadNorm.HidHide.Lease";
const GET_WHITELIST: u32 = 0x8001_6000;
const SET_WHITELIST: u32 = 0x8001_6004;
const GET_BLACKLIST: u32 = 0x8001_6008;
const SET_BLACKLIST: u32 = 0x8001_600c;
const GET_ACTIVE: u32 = 0x8001_6010;
const SET_ACTIVE: u32 = 0x8001_6014;
const GET_INVERSE: u32 = 0x8001_6018;
const GUARDIAN_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub struct Error(HidHideError);

impl Error {
    pub fn kind(&self) -> ErrorKind {
        match self.0 {
            HidHideError::Busy => ErrorKind::Busy,
            HidHideError::ListLength | HidHideError::StateLength => ErrorKind::InvalidResponse,
            HidHideError::IsolationAck => ErrorKind::IsolationUnconfirmed,
            HidHideError::RestoreTimeout => ErrorKind::RestoreTimedOut,
            HidHideError::GuardianRestore(_) => ErrorKind::RestoreFailed,
            HidHideError::Inverse | HidHideError::DisabledEntries => {
                ErrorKind::IncompatibleSettings
            }
            HidHideError::StartupChanged => ErrorKind::SettingsChanged,
            HidHideError::GuardianReady(_)
            | HidHideError::SuspendEncoding
            | HidHideError::SuspendArguments
            | HidHideError::CycleInstance
            | HidHideError::CycleStatus(_)
            | HidHideError::TaskFailed(_)
            | HidHideError::SuspendReady => ErrorKind::PreparationFailed,
            HidHideError::ReenumerationTimeout
            | HidHideError::TaskTimeout
            | HidHideError::SuspendTimeout => ErrorKind::PreparationTimedOut,
            HidHideError::InvalidInstance => ErrorKind::InvalidDevice,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

#[derive(Debug)]
enum HidHideError {
    Busy,
    ListLength,
    StateLength,
    IsolationAck,
    RestoreTimeout,
    GuardianRestore(ExitStatus),
    Inverse,
    DisabledEntries,
    GuardianReady(Result<io::Result<String>, mpsc::RecvTimeoutError>),
    StartupChanged,
    SuspendEncoding,
    SuspendArguments,
    CycleInstance,
    CycleStatus(u32),
    ReenumerationTimeout,
    InvalidInstance,
    TaskTimeout,
    TaskFailed(u32),
    SuspendReady,
    SuspendTimeout,
}

impl std::fmt::Display for HidHideError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // 给应用保留原始诊断，包括帮助进程的退出状态和读管道的结果。
        match self {
            Self::GuardianRestore(status) => write!(formatter, "HidHide guardian: {status}"),
            Self::GuardianReady(result) => {
                write!(formatter, "HidHide guardian startup: {result:?}")
            }
            Self::Inverse => formatter.write_str("HidHide inverse application cloak is enabled"),
            Self::DisabledEntries => formatter.write_str("HidHide has inactive device entries"),
            Self::CycleStatus(status) => write!(formatter, "USB port cycle: 0x{status:08x}"),
            Self::TaskFailed(code) => write!(formatter, "Device task exit code: {code}"),
            _ => write!(formatter, "HidHide: {self:?}"),
        }
    }
}

impl std::error::Error for HidHideError {}

impl From<HidHideError> for io::Error {
    fn from(error: HidHideError) -> Self {
        let kind = match error {
            HidHideError::Busy => io::ErrorKind::AlreadyExists,
            HidHideError::RestoreTimeout
            | HidHideError::ReenumerationTimeout
            | HidHideError::TaskTimeout
            | HidHideError::SuspendTimeout => io::ErrorKind::TimedOut,
            HidHideError::InvalidInstance => io::ErrorKind::InvalidInput,
            _ => io::ErrorKind::Other,
        };
        Self::new(kind, Error(error))
    }
}

struct Handle(HANDLE);

impl Handle {
    fn from_raw(raw: HANDLE) -> io::Result<Self> {
        if raw.is_null() || raw == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(raw))
        }
    }

    fn event(name: &str) -> io::Result<Self> {
        let name = wide(name);
        // 事件不继承，通过名称交给监护进程；手动复位保证退出信号不会丢失。
        Self::from_raw(unsafe { CreateEventW(null(), 1, 0, name.as_ptr()) })
    }

    fn reserve() -> io::Result<Self> {
        let name = wide(LEASE_EVENT);
        let raw = unsafe { CreateEventW(null(), 1, 0, name.as_ptr()) };
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let handle = Self::from_raw(raw)?;
        if already_exists {
            return Err(HidHideError::Busy.into());
        }
        Ok(handle)
    }

    fn signal(&self) -> io::Result<()> {
        if unsafe { SetEvent(self.0) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn reset(&self) -> io::Result<()> {
        if unsafe { ResetEvent(self.0) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn signaled(&self) -> io::Result<bool> {
        match unsafe { WaitForSingleObject(self.0, 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Snapshot {
    whitelist: Vec<String>,
    blacklist: Vec<String>,
    active: bool,
    inverse: bool,
}

impl Snapshot {
    fn confirms(&self, executable: &str, instances: &[String]) -> bool {
        self.active
            && !self.inverse
            && !instances.is_empty()
            && contains(&self.whitelist, executable)
            && instances.iter().all(|id| contains(&self.blacklist, id))
    }
}

struct Driver(Handle);

impl Driver {
    fn open() -> io::Result<Self> {
        let path = wide(r"\\.\HidHide");
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ,
                0,
                null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            )
        };
        Handle::from_raw(handle).map(Self)
    }

    fn ioctl(&self, code: u32, input: &[u8], output: &mut [u8]) -> io::Result<usize> {
        let mut returned = 0;
        let input_ptr = if input.is_empty() {
            null()
        } else {
            input.as_ptr().cast()
        };
        let output_ptr = if output.is_empty() {
            null_mut()
        } else {
            output.as_mut_ptr().cast()
        };
        let success = unsafe {
            DeviceIoControl(
                self.0.0,
                code,
                input_ptr,
                input.len().try_into().map_err(io::Error::other)?,
                output_ptr,
                output.len().try_into().map_err(io::Error::other)?,
                &mut returned,
                null_mut(),
            )
        };
        if success == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(returned as usize)
        }
    }

    fn list(&self, code: u32) -> io::Result<Vec<String>> {
        let needed = self.ioctl(code, &[], &mut [])?;
        let mut buffer = vec![0; needed];
        let returned = self.ioctl(code, &[], &mut buffer)?;
        if returned > buffer.len() || returned % 2 != 0 {
            return Err(HidHideError::ListLength.into());
        }
        let words: Vec<u16> = buffer[..returned]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|word| u16::from_le_bytes([word[0], word[1]]))
            .collect();
        words
            .split(|word| *word == 0)
            .filter(|entry| !entry.is_empty())
            .map(|entry| {
                String::from_utf16(entry)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
            })
            .collect()
    }

    fn set_list(&self, code: u32, entries: &[String]) -> io::Result<()> {
        let mut words = Vec::new();
        for entry in entries {
            words.extend(entry.encode_utf16());
            words.push(0);
        }
        if words.is_empty() {
            words.push(0);
        }
        words.push(0);
        let bytes: Vec<u8> = words.into_iter().flat_map(u16::to_le_bytes).collect();
        self.ioctl(code, &bytes, &mut [])?;
        Ok(())
    }

    fn boolean(&self, code: u32) -> io::Result<bool> {
        let mut value = [0];
        if self.ioctl(code, &[], &mut value)? != 1 {
            return Err(HidHideError::StateLength.into());
        }
        Ok(value[0] != 0)
    }

    fn snapshot(&self) -> io::Result<Snapshot> {
        Ok(Snapshot {
            whitelist: self.list(GET_WHITELIST)?,
            blacklist: self.list(GET_BLACKLIST)?,
            active: self.boolean(GET_ACTIVE)?,
            inverse: self.boolean(GET_INVERSE)?,
        })
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct GuardianPlan {
    parent_pid: u32,
    stop_event: String,
    armed_event: String,
    refresh_event: String,
    refreshed_event: String,
    device_instance_id: String,
    instance_ids: Vec<String>,
    executable: String,
    before: Snapshot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReleaseReason {
    Requested,
    ParentExited,
}

impl GuardianPlan {
    fn track_isolation(&mut self, instances: &[String]) -> bool {
        // 新出现的接口可能已被游戏打开。名单刷新只会阻止后续打开。
        let continuously_hidden = instances
            .iter()
            .all(|id| contains(&self.instance_ids, id) || contains(&self.before.blacklist, id));
        merge_instances(&mut self.instance_ids, instances);
        continuously_hidden
    }

    fn persist(&self, action: Persistence<'_>, hooks: &Hooks) -> io::Result<Vec<String>> {
        (hooks.persist)(action, &|desired, owned| {
            self.reconcile(action, desired, owned)
        })
    }

    fn retained_entries(&self, action: Persistence<'_>, hooks: &Hooks) -> Option<Vec<String>> {
        match self.persist(action, hooks) {
            Ok(retained) => Some(retained),
            Err(error) => {
                (hooks.report)(Event::PersistenceRestore, error);
                None
            }
        }
    }

    fn reconcile(
        &self,
        action: Persistence<'_>,
        mut retained: Vec<String>,
        owned: &mut OwnedEntries,
    ) -> Vec<String> {
        if matches!(action, Persistence::Read) {
            retained.retain(|instance| {
                contains(&owned.hidden_devices, instance)
                    || contains(&self.before.blacklist, instance)
            });
            return retained;
        }
        // 持久接管继承本租约新增的条目，释放时继续隔离需要保留的设备。
        for instance in &self.instance_ids {
            if contains(&retained, instance)
                && !contains(&self.before.blacklist, instance)
                && !contains(&owned.hidden_devices, instance)
            {
                owned.hidden_devices.push(instance.clone());
            }
        }
        if !retained.is_empty() {
            if !contains(&self.before.whitelist, &self.executable)
                && !contains(&owned.allowed_clients, &self.executable)
            {
                owned.allowed_clients.push(self.executable.clone());
            }
            owned.owns_activation |= !self.before.active;
        }
        retained
    }
}

pub struct HidingLease {
    id: String,
    transport: Transport,
    plan: GuardianPlan,
    hooks: Hooks,
    stop: Handle,
    // 主进程保留事件句柄，监护进程在 READY 之前打开同名事件。
    armed: Handle,
    refresh: Handle,
    refreshed: Handle,
    updates: Option<mpsc::Sender<String>>,
    // 主进程和监护进程共同持有；恢复完成前不能创建第二份租约。
    _reservation: Handle,
    guardian: Child,
    released: bool,
}

impl HidingLease {
    pub fn check_isolation(&self) -> io::Result<()> {
        // 租约持有监护进程句柄，零超时检查不会阻塞采样。
        match unsafe { WaitForSingleObject(self.guardian.as_raw_handle(), 0) } {
            WAIT_TIMEOUT => Ok(()),
            WAIT_FAILED => Err(io::Error::last_os_error()),
            _ => Err(HidHideError::IsolationAck.into()),
        }
    }

    pub fn attach_output<T>(
        &mut self,
        pads: &mut Gamepads,
        kind: OutputKind,
        open: impl FnOnce(bool) -> io::Result<(T, u16, u32)>,
    ) -> io::Result<T> {
        if self.updates.is_none() {
            return Err(HidHideError::IsolationAck.into());
        }
        self.check_isolation()?;
        let open = || crate::virtual_usb::attach(UsbOutput::Gamepad(kind), || false, open);
        if self.transport.output_first(kind) {
            self.attach_before_resume(pads, open)
        } else {
            // 包括切换失败后的回退，不能沿用上一次重枚举前的确认。
            self.confirm_input(pads)?;
            open()
        }
    }

    fn attach_before_resume<T>(
        &mut self,
        pads: &mut Gamepads,
        open: impl FnOnce() -> io::Result<T>,
    ) -> io::Result<T> {
        // 暂停占用槽位的实体，等虚拟输出挂接后再恢复输入。
        let output = pads.with_closed(self.hooks.cleanup, || {
            hide_instances(&Driver::open()?, &self.plan.instance_ids)?;
            let mut suspended =
                suspend_device(&self.plan.device_instance_id, self.hooks.report.as_ref())?;
            let output = open()?;
            suspended.resume()?;
            Ok(output)
        })?;
        self.confirm_input(pads)?;
        Ok(output)
    }

    fn cycle(&self, pads: &mut Gamepads) -> io::Result<()> {
        pads.with_closed(self.hooks.cleanup, || {
            let task = launch_device_task(CYCLE_ARGUMENT, &self.plan.device_instance_id, "")?;
            wait_device_task(&task)
        })
    }

    fn confirm_input(&mut self, pads: &mut Gamepads) -> io::Result<()> {
        // 未完成的刷新可能仍有迟到的确认，输出回退不能复用这份租约。
        let updates = self.updates.take().ok_or(HidHideError::IsolationAck)?;
        let can_restart = self.transport != Transport::Wireless;
        let confirm = |lease: &mut Self, pads: &mut Gamepads| -> io::Result<bool> {
            pads.wait_for_input(&lease.id, Duration::from_secs(10), can_restart)?
                .ok_or(HidHideError::ReenumerationTimeout)?;
            lease.refresh(&updates)
        };
        if !confirm(self, pads)? {
            if !can_restart {
                return Err(HidHideError::IsolationAck.into());
            }
            // 新实例曾可见，先让监护登记，重启一次使既有句柄失效。
            self.cycle(pads)?;
            if !confirm(self, pads)? {
                return Err(HidHideError::IsolationAck.into());
            }
        }
        self.updates = Some(updates);
        Ok(())
    }

    fn refresh(&mut self, updates: &mpsc::Sender<String>) -> io::Result<bool> {
        // 监护可能在写入名单后、确认前退出，双方必须事先记录同一批实例。
        let instances = device_instances(&self.plan.device_instance_id)?;
        let update = serde_saphyr::to_string(&instances).map_err(io::Error::other)?;
        let continuous = self.plan.track_isolation(&instances);
        self.refreshed.reset()?;
        updates
            .send(update)
            .map_err(|_| HidHideError::IsolationAck)?;
        self.refresh.signal()?;
        let handles = [self.refreshed.0, self.guardian.as_raw_handle()];
        match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 5_000) } {
            WAIT_OBJECT_0 => {
                let actual = device_instances(&self.plan.device_instance_id)?;
                let current = Driver::open()?.snapshot()?;
                if !same_set(&instances, &actual)
                    || !current.confirms(&self.plan.executable, &actual)
                {
                    return Err(HidHideError::IsolationAck.into());
                }
                Ok(continuous)
            }
            WAIT_FAILED => Err(io::Error::last_os_error()),
            _ => Err(HidHideError::IsolationAck.into()),
        }
    }

    /// 完整释放成功后不再重复操作；失败仍保留监护进程及清理重试路径。
    pub fn release(&mut self) -> io::Result<()> {
        if self.released {
            return Ok(());
        }
        if self.armed.signaled()? {
            // 正常退出由主进程内存完成所有权移交并覆盖设置；异常退出仍由监护独立处理。
            let persisted = self.plan.persist(Persistence::Save, &self.hooks);
            if let Err(error) = persisted {
                (self.hooks.report)(Event::PersistenceSave, error);
            }
        }
        self.stop.signal()?;
        let status = wait_for(GUARDIAN_TIMEOUT, Duration::from_millis(20), || {
            self.guardian.try_wait()
        })?
        .ok_or(HidHideError::RestoreTimeout)?;
        // 退出码不能证明监护已归还租约。确认它结束后才能由主进程接管恢复。
        restore_armed(&self.armed, || {
            restore(&self.plan, ReleaseReason::Requested, &self.hooks)
        })?;
        // 租约恢复会保留接管前的隐藏基线；归还后由主进程清理已关闭的持久隐藏。
        (self.hooks.sync)(false)?;
        self.released = true;
        if !status.success() {
            return Err(HidHideError::GuardianRestore(status).into());
        }
        Ok(())
    }
}

impl Drop for HidingLease {
    fn drop(&mut self) {
        // 显式释放成功后直接返回；失败则重试尚未完成的清理。
        if let Err(error) = self.release() {
            (self.hooks.report)(Event::RestoreFailed, error);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Transport {
    Wireless,
    Usb,
    Xusb,
}

impl Transport {
    fn from_interface(id: &str, bluetooth: bool, connection: Option<Connection>) -> Self {
        // 蓝牙手柄也能提供 XInput 接口。只有非蓝牙接口才能暂停 USB 设备让出槽位。
        if !bluetooth && uses_xinput_slot(id) {
            Self::Xusb
        } else if bluetooth || connection == Some(Connection::Wireless) {
            Self::Wireless
        } else {
            Self::Usb
        }
    }

    fn output_first(self, kind: OutputKind) -> bool {
        self == Self::Xusb && kind == OutputKind::Xbox360
    }
}

/// 保持清单的路径顺序。若更靠前的实体也在线，交给完整的 SDL 清单决定。
pub fn startup_device(
    mapped: &BTreeMap<String, RememberedDevice>,
    owned: &[String],
) -> Option<DeviceInfo> {
    let (id, remembered) = mapped
        .iter()
        .find(|(id, _)| matches!(physical_interface(id), Interface::Physical { .. }))?;
    recoverable_device(id, remembered, 0, owned)
}

/// 只允许恢复已记忆、重新到达且由本程序隔离的 XUSB 输入。
pub fn recoverable_device(
    id: &str,
    remembered: &RememberedDevice,
    attempted: u64,
    owned: &[String],
) -> Option<DeviceInfo> {
    if !uses_xinput_slot(id) {
        return None;
    }
    let model = models::find(&remembered.model)?;
    let Interface::Physical {
        id,
        name,
        arrival,
        wireless: false,
    } = physical_interface(id)
    else {
        return None;
    };
    let instance = interface_instance(&id).ok()?;
    (arrival > attempted
        && xusb_started(&instance, &id)
        && isolation_instances(&instance)
            .is_ok_and(|group| group.hid.iter().any(|item| contains(owned, item))))
    .then(|| DeviceInfo {
        id,
        arrival,
        can_takeover: true,
        name: name.unwrap_or_else(|| remembered.name.clone()),
        model,
        connection: Connection::Wired,
        capabilities: Default::default(),
    })
}

/// Windows 的隔离由 HidHide 监护进程管理，无需额外的临时系统授权。
pub struct Authorization;

pub fn authorize(_: &mut Gamepads, _: &mut DeviceInfo) -> io::Result<Option<Authorization>> {
    Ok(Some(Authorization))
}

pub fn takeover<T>(
    pads: &mut Gamepads,
    expected: &DeviceInfo,
    _: Authorization,
    hooks: Hooks,
    kind: OutputKind,
    open: impl FnOnce(bool) -> io::Result<(T, u16, u32)>,
) -> io::Result<(HidingLease, T)> {
    let id = &expected.id;
    let current = pads.device(id);
    let Interface::Physical {
        wireless: bluetooth,
        arrival,
        ..
    } = physical_interface(id)
    else {
        return Err(HidHideError::InvalidInstance.into());
    };
    let transport =
        Transport::from_interface(id, bluetooth, current.map(|device| device.connection));
    if expected.arrival != arrival
        || current.is_some_and(|device| !device.can_takeover)
        || (current.is_none() && transport != Transport::Xusb)
        || (transport == Transport::Wireless && bluetooth_disconnected(id))
    {
        return Err(io::ErrorKind::NotConnected.into());
    }
    let mut lease = isolate(hooks, id, transport, current.is_none())?;
    let opened = (|| {
        if transport != Transport::Wireless && !transport.output_first(kind) {
            lease.cycle(pads)?;
        }
        let output = lease.attach_output(pads, kind, open)?;
        if pads
            .device(id)
            .is_none_or(|device| !device.can_takeover || device.model != expected.model)
        {
            return Err(io::ErrorKind::NotConnected.into());
        }
        Ok(output)
    })();
    match opened {
        Ok(output) => Ok((lease, output)),
        Err(error) => {
            let cleanup = lease.hooks.cleanup;
            let released = if transport == Transport::Wireless {
                lease.release()
            } else {
                pads.with_closed(cleanup, || lease.release())
            };
            Err(cleanup(error, released))
        }
    }
}

fn isolate(hooks: Hooks, id: &str, transport: Transport, missing: bool) -> io::Result<HidingLease> {
    let instance_id = interface_instance(id)?;
    let instance_id = instance_id.as_str();
    let reservation = Handle::reserve()?;
    let instances = isolation_instances(instance_id)?;
    let executable_path = std::env::current_exe()?;
    let executable = nt_image_path()?;
    let before = Driver::open()?.snapshot()?;
    if before.inverse {
        return Err(HidHideError::Inverse.into());
    }
    if !before.active && !before.blacklist.is_empty() {
        return Err(HidHideError::DisabledEntries.into());
    }
    if missing {
        // 持有租约后重新核对实际名单，避免已解除隔离或已离线的设备被后台重启。
        let retained = (hooks.persist)(Persistence::ReadDevice(id), &|desired, owned| {
            instances
                .hid
                .iter()
                .filter(|id| {
                    contains(&before.blacklist, id)
                        && contains(&desired, id)
                        && contains(&owned.hidden_devices, id)
                })
                .cloned()
                .collect()
        })?;
        if retained.is_empty()
            || instances
                .hid
                .iter()
                .any(|id| contains(&before.blacklist, id) && !contains(&retained, id))
            || !xusb_started(instance_id, id)
        {
            return Err(HidHideError::StartupChanged.into());
        }
    }
    let prefix = format!(r"Local\PadNorm.HidHide.{}", std::process::id());
    let plan = GuardianPlan {
        parent_pid: std::process::id(),
        stop_event: format!("{prefix}.stop"),
        armed_event: format!("{prefix}.armed"),
        refresh_event: format!("{prefix}.refresh"),
        refreshed_event: format!("{prefix}.refreshed"),
        device_instance_id: instance_id.to_owned(),
        instance_ids: instances.all,
        executable,
        before,
    };
    let stop = Handle::event(&plan.stop_event)?;
    let armed = Handle::event(&plan.armed_event)?;
    let refresh = Handle::event(&plan.refresh_event)?;
    let refreshed = Handle::event(&plan.refreshed_event)?;
    let initial = serde_saphyr::to_string(&plan).map_err(io::Error::other)?;
    let mut guardian = background(&mut Command::new(executable_path))
        .arg(GUARDIAN_ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    #[expect(clippy::expect_used, reason = "监护进程以 Stdio::piped 创建标准输出")]
    let stdout = guardian.stdout.take().expect("已创建监护进程输出管道");
    #[expect(clippy::expect_used, reason = "监护进程以 Stdio::piped 创建标准输入")]
    let mut stdin = guardian.stdin.take().expect("已创建监护进程输入管道");
    let (sender, receiver) = mpsc::channel();
    let (updates, pending) = mpsc::channel::<String>();
    // 管道写入和 READY 共用后台线程，监护无响应时设备线程仍受超时保护。
    std::thread::spawn(move || {
        let mut send = |yaml: &str| {
            stdin.write_all(yaml.as_bytes())?;
            stdin.write_all(&[0])
        };
        let mut line = String::new();
        let result = send(&initial)
            .and_then(|()| BufReader::new(stdout).read_line(&mut line))
            .map(|_| line);
        if sender.send(result).is_ok() {
            for update in pending {
                if send(&update).is_err() {
                    break;
                }
            }
        }
    });
    let mut lease = HidingLease {
        id: id.to_owned(),
        transport,
        plan: plan.clone(),
        hooks,
        stop,
        armed,
        refresh,
        refreshed,
        updates: Some(updates),
        _reservation: reservation,
        guardian,
        released: false,
    };
    match receiver.recv_timeout(GUARDIAN_TIMEOUT) {
        Ok(Ok(line)) if line.trim() == "READY" => {}
        result => {
            let _ = lease.guardian.kill();
            return Err(HidHideError::GuardianReady(result).into());
        }
    }
    let activated = (|| -> io::Result<()> {
        // HidHide 控制设备是独占句柄；同一次读改写期间保留它，随后立即关闭。
        let driver = Driver::open()?;
        if driver.snapshot()? != plan.before {
            return Err(HidHideError::StartupChanged.into());
        }
        lease.armed.signal()?;
        // 名单由所有应用共享；保留既有条目，只临时补入当前进程的实际路径。
        let mut whitelist = plan.before.whitelist.clone();
        if !contains(&whitelist, &plan.executable) {
            whitelist.push(plan.executable.clone());
            driver.set_list(SET_WHITELIST, &whitelist)?;
        }
        hide_instances(&driver, &plan.instance_ids)?;
        if !plan.before.active {
            driver.ioctl(SET_ACTIVE, &[1], &mut [])?;
        }
        Ok(())
    })();
    match activated {
        Ok(()) => Ok(lease),
        Err(error) => Err((lease.hooks.cleanup)(error, lease.release())),
    }
}

// YAML 不含未转义的 NUL。读取完整消息后才可改动隔离名单。
fn read_guardian_message<T: serde::de::DeserializeOwned>(mut input: impl BufRead) -> io::Result<T> {
    let mut yaml = Vec::new();
    input.read_until(0, &mut yaml)?;
    if yaml.pop() != Some(0) {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    serde_saphyr::from_reader(yaml.as_slice()).map_err(io::Error::other)
}

/// 在普通初始化之前分派监护或升权后的单设备 USB 重连任务。
pub fn run_internal_task_if_requested(hooks: Hooks) -> io::Result<bool> {
    let mut arguments = std::env::args_os().skip(1);
    let argument = arguments.next();
    if argument.as_deref() == Some(OsStr::new(SUSPEND_ARGUMENT)) {
        let parameters = arguments
            .map(|value| {
                value
                    .into_string()
                    .map_err(|_| HidHideError::SuspendEncoding)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let [instance_id, parent_pid, ready, resume] = parameters.as_slice() else {
            return Err(HidHideError::SuspendArguments.into());
        };
        let parent_pid = parent_pid.parse().map_err(io::Error::other)?;
        if let Err(error) = suspend_until_requested(
            instance_id,
            parent_pid,
            ready,
            resume,
            hooks.report.as_ref(),
        ) {
            let exit_code = error.raw_os_error().unwrap_or(1);
            (hooks.report)(Event::SuspendRestore, error);
            std::process::exit(exit_code);
        }
        return Ok(true);
    }
    if argument.as_deref() == Some(OsStr::new(CYCLE_ARGUMENT)) {
        let instance_id = arguments
            .next()
            .and_then(|value| value.into_string().ok())
            .ok_or(HidHideError::CycleInstance)?;
        if let Err(error) = cycle_usb_port(&instance_id) {
            let exit_code = error.raw_os_error().unwrap_or(1);
            (hooks.report)(Event::CycleFailed, error);
            std::process::exit(exit_code);
        }
        return Ok(true);
    }
    if argument.as_deref() != Some(OsStr::new(GUARDIAN_ARGUMENT)) {
        return Ok(false);
    }
    let mut plan: GuardianPlan = read_guardian_message(io::stdin().lock())?;
    let parent = Handle::from_raw(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, plan.parent_pid) })?;
    let stop_name = wide(&plan.stop_event);
    let armed_name = wide(&plan.armed_event);
    let stop = Handle::from_raw(unsafe {
        OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, stop_name.as_ptr())
    })?;
    let armed = Handle::from_raw(unsafe {
        OpenEventW(
            SYNCHRONIZATION_SYNCHRONIZE | EVENT_MODIFY_STATE,
            0,
            armed_name.as_ptr(),
        )
    })?;
    let refresh_name = wide(&plan.refresh_event);
    let refreshed_name = wide(&plan.refreshed_event);
    let refresh = Handle::from_raw(unsafe {
        OpenEventW(
            SYNCHRONIZATION_SYNCHRONIZE | EVENT_MODIFY_STATE,
            0,
            refresh_name.as_ptr(),
        )
    })?;
    let refreshed =
        Handle::from_raw(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, refreshed_name.as_ptr()) })?;
    let reservation_name = wide(LEASE_EVENT);
    let _reservation = Handle::from_raw(unsafe {
        OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, reservation_name.as_ptr())
    })?;
    {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "READY")?;
        stdout.flush()?;
    }
    let waited = (|| -> io::Result<ReleaseReason> {
        let handles = [parent.0, stop.0, refresh.0];
        loop {
            match unsafe { WaitForMultipleObjects(3, handles.as_ptr(), 0, INFINITE) } {
                WAIT_FAILED => return Err(io::Error::last_os_error()),
                WAIT_OBJECT_0 => return Ok(ReleaseReason::ParentExited),
                result if result == WAIT_OBJECT_0 + 1 => return Ok(ReleaseReason::Requested),
                result if result == WAIT_OBJECT_0 + 2 => {
                    refresh.reset()?;
                    let instances: Vec<String> = read_guardian_message(io::stdin().lock())?;
                    merge_instances(&mut plan.instance_ids, &instances);
                    hide_instances(&Driver::open()?, &plan.instance_ids)?;
                    refreshed.signal()?;
                }
                _ => return Err(io::Error::last_os_error()),
            }
        }
    })();
    let reason = match &waited {
        Ok(reason) => *reason,
        Err(_) if unsafe { WaitForSingleObject(parent.0, 0) } == WAIT_OBJECT_0 => {
            ReleaseReason::ParentExited
        }
        Err(_) => ReleaseReason::Requested,
    };
    // 恢复失败时继续持有原快照和全局租约，防止下一次接管把残留配置当作原状。
    retry_forever(
        Duration::from_millis(500),
        || restore_armed(&armed, || restore(&plan, reason, &hooks)),
        |error| (hooks.report)(Event::RestoreRetry, error),
    );
    waited.map(|_| true)
}

fn restore_armed(armed: &Handle, restore: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    if armed.signaled()? {
        restore()?;
        armed.reset()?;
    }
    Ok(())
}

fn hide_instances(driver: &Driver, instances: &[String]) -> io::Result<()> {
    let mut blacklist = driver.list(GET_BLACKLIST)?;
    let previous_len = blacklist.len();
    merge_instances(&mut blacklist, instances);
    if blacklist.len() != previous_len {
        driver.set_list(SET_BLACKLIST, &blacklist)?;
    }
    Ok(())
}

fn merge_instances(blacklist: &mut Vec<String>, instances: &[String]) {
    for instance in instances {
        if !contains(blacklist, instance) {
            blacklist.push(instance.clone());
        }
    }
}

pub fn sync_persistent(
    desired: &[String],
    previous: OwnedEntries,
    mut save: impl FnMut(&OwnedEntries) -> io::Result<()>,
) -> io::Result<OwnedEntries> {
    if desired.is_empty()
        && previous.hidden_devices.is_empty()
        && previous.allowed_clients.is_empty()
        && !previous.owns_activation
    {
        return Ok(previous);
    }
    let driver = Driver::open()?;
    let current = driver.snapshot()?;
    if !desired.is_empty() && current.inverse {
        return Err(HidHideError::Inverse.into());
    }
    if !desired.is_empty()
        && !current.active
        && !current.blacklist.is_empty()
        && !previous.owns_activation
    {
        return Err(HidHideError::DisabledEntries.into());
    }
    let executable = nt_image_path()?;
    let mut next = previous.clone();
    next.hidden_devices
        .retain(|instance| contains(desired, instance));
    for instance in desired {
        if !contains(&current.blacklist, instance) && !contains(&next.hidden_devices, instance) {
            next.hidden_devices.push(instance.clone());
        }
    }
    next.allowed_clients
        .retain(|application| !desired.is_empty() && same_path(application, &executable));
    if !desired.is_empty()
        && !contains(&current.whitelist, &executable)
        && !contains(&next.allowed_clients, &executable)
    {
        next.allowed_clients.push(executable.clone());
    }
    next.owns_activation |= !desired.is_empty() && !current.active;
    // 先保存新增与待清理条目的并集；中途失败或退出后仍有足够信息完成清理。
    let mut pending = next.clone();
    for instance in &previous.hidden_devices {
        if !contains(&pending.hidden_devices, instance) {
            pending.hidden_devices.push(instance.clone());
        }
    }
    for application in &previous.allowed_clients {
        if !contains(&pending.allowed_clients, application) {
            pending.allowed_clients.push(application.clone());
        }
    }
    if pending != previous {
        save(&pending)?;
    }
    let mut blacklist = current.blacklist.clone();
    blacklist.retain(|instance| {
        !contains(&pending.hidden_devices, instance) || contains(desired, instance)
    });
    for instance in desired {
        if !contains(&blacklist, instance) {
            blacklist.push(instance.clone());
        }
    }
    let mut whitelist = current.whitelist.clone();
    whitelist.retain(|application| {
        !contains(&pending.allowed_clients, application)
            || (!desired.is_empty() && same_path(application, &executable))
    });
    if !desired.is_empty() && !contains(&whitelist, &executable) {
        whitelist.push(executable);
    }
    if !same_set(&whitelist, &current.whitelist) {
        driver.set_list(SET_WHITELIST, &whitelist)?;
    }
    if !same_set(&blacklist, &current.blacklist) {
        driver.set_list(SET_BLACKLIST, &blacklist)?;
    }
    if !desired.is_empty() && !current.active {
        driver.ioctl(SET_ACTIVE, &[1], &mut [])?;
    } else if desired.is_empty() {
        if next.owns_activation && current.active && blacklist.is_empty() {
            driver.ioctl(SET_ACTIVE, &[0], &mut [])?;
        }
        next.owns_activation = false;
    }
    if next != pending {
        save(&next)?;
    }
    Ok(next)
}

fn restored_snapshot(plan: &GuardianPlan, mut current: Snapshot, retained: &[String]) -> Snapshot {
    // 恢复时读取最新集合，仅撤销本租约新增的条目，保留其他工具的修改。
    current.blacklist.retain(|entry| {
        contains(retained, entry)
            || !contains(&plan.instance_ids, entry)
            || contains(&plan.before.blacklist, entry)
    });
    if retained.is_empty() && !contains(&plan.before.whitelist, &plan.executable) {
        current
            .whitelist
            .retain(|entry| !same_path(entry, &plan.executable));
    }
    // 用撤销后的集合比较，确保上一次仅恢复了部分名单时仍可安全重试。
    let unchanged = same_set(&current.whitelist, &plan.before.whitelist)
        && same_set(&current.blacklist, &plan.before.blacklist)
        && current.inverse == plan.before.inverse;
    if !plan.before.active && current.active && unchanged {
        current.active = false;
    }
    current
}

fn restore(plan: &GuardianPlan, reason: ReleaseReason, hooks: &Hooks) -> io::Result<()> {
    let action = match reason {
        ReleaseReason::Requested => Persistence::Read,
        ReleaseReason::ParentExited => Persistence::Recover,
    };
    let retained = plan.retained_entries(action, hooks);
    let driver = retry(GUARDIAN_TIMEOUT, Duration::from_millis(20), Driver::open)?;
    let current = driver.snapshot()?;
    let restored = restored_snapshot(
        plan,
        current.clone(),
        retained.as_deref().unwrap_or_default(),
    );
    if !same_set(&restored.blacklist, &current.blacklist) {
        driver.set_list(SET_BLACKLIST, &restored.blacklist)?;
    }
    if !same_set(&restored.whitelist, &current.whitelist) {
        driver.set_list(SET_WHITELIST, &restored.whitelist)?;
    }
    if restored.active != current.active {
        driver.ioctl(SET_ACTIVE, &[u8::from(restored.active)], &mut [])?;
    }
    drop(driver);
    if reason == ReleaseReason::ParentExited
        && retained.is_some()
        && let Err(error) = (hooks.sync)(true)
    {
        (hooks.report)(Event::PersistenceRestore, error);
    }
    Ok(())
}

fn nt_image_path() -> io::Result<String> {
    let mut path = vec![0; 32768];
    let mut size = path.len() as u32;
    // 直接查询内核映像路径，搬动目录、跨盘或经目录联接启动均不依赖盘符拼接。
    if unsafe {
        QueryFullProcessImageNameW(
            GetCurrentProcess(),
            PROCESS_NAME_NATIVE,
            path.as_mut_ptr(),
            &mut size,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    String::from_utf16(&path[..size as usize])
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn contains(entries: &[String], value: &str) -> bool {
    entries.iter().any(|entry| same_path(entry, value))
}

fn same_set(left: &[String], right: &[String]) -> bool {
    left.len() == right.len() && left.iter().all(|entry| contains(right, entry))
}

fn cycle_usb_port(instance_id: &str) -> io::Result<()> {
    let usb = usb_device(instance_id)?;
    let root = wide(&device_instance_id(usb.node)?);
    let arrival = device_property::<8>(
        usb.node,
        &DEVPKEY_Device_LastArrivalDate,
        DEVPROP_TYPE_FILETIME,
    )?;
    let path = wide(&usb.hub_path);
    let hub = Handle::from_raw(unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    })?;
    let mut parameters = USB_CYCLE_PORT_PARAMS {
        ConnectionIndex: usb.port,
        StatusReturned: 0,
    };
    let size = std::mem::size_of_val(&parameters) as u32;
    let mut returned = 0;
    let success = unsafe {
        DeviceIoControl(
            hub.0,
            IOCTL_USB_HUB_CYCLE_PORT,
            (&parameters as *const USB_CYCLE_PORT_PARAMS).cast(),
            size,
            (&mut parameters as *mut USB_CYCLE_PORT_PARAMS).cast(),
            size,
            &mut returned,
            null_mut(),
        )
    };
    if success == 0 {
        return Err(io::Error::last_os_error());
    }
    let status = parameters.StatusReturned;
    if status != 0 {
        return Err(HidHideError::CycleStatus(status).into());
    }
    // 端口请求完成后 PnP 仍可能正在拆除旧栈；必须等新一轮到达并启动后才能打开输入。
    wait_for(Duration::from_secs(10), Duration::from_millis(20), || {
        let ready = (|| -> io::Result<Option<()>> {
            let mut node = 0;
            check_config(unsafe { CM_Locate_DevNodeW(&mut node, root.as_ptr(), 0) })?;
            let next_arrival =
                device_property::<8>(node, &DEVPKEY_Device_LastArrivalDate, DEVPROP_TYPE_FILETIME)?;
            let state = u32::from_le_bytes(device_property(
                node,
                &DEVPKEY_Device_DevNodeStatus,
                DEVPROP_TYPE_UINT32,
            )?);
            Ok((next_arrival != arrival && state & DN_STARTED != 0).then_some(()))
        })();
        match ready {
            // 移除与属性重建并非原子完成；只等待同一实例及其属性重新就绪。
            Err(error) if matches!(error.raw_os_error(), Some(433 | 1167 | 1168)) => Ok(None),
            result => result,
        }
    })?
    .ok_or_else(|| HidHideError::ReenumerationTimeout.into())
}

/// 复用同一升权入口执行单设备任务，不接受外部指定的集线器或端口号。
fn launch_device_task(argument: &str, instance_id: &str, extra: &str) -> io::Result<Handle> {
    use windows_sys::Win32::UI::Shell::SEE_MASK_FLAG_NO_UI;
    use windows_sys::Win32::UI::Shell::SEE_MASK_NOASYNC;
    use windows_sys::Win32::UI::Shell::SEE_MASK_NOCLOSEPROCESS;
    use windows_sys::Win32::UI::Shell::SHELLEXECUTEINFOW;
    use windows_sys::Win32::UI::Shell::ShellExecuteExW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
    // 升权参数只允许实际设备实例ID的字符，禁止引号或空白改变命令参数边界。
    if !instance_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '\\' | '&' | '_' | '-'))
    {
        return Err(HidHideError::InvalidInstance.into());
    }
    let executable: Vec<u16> = std::env::current_exe()?
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let verb: Vec<u16> = "runas\0".encode_utf16().collect();
    // 附加参数由调用方生成，只包含当前进程ID及本进程创建的事件名。
    let parameters: Vec<u16> = format!("{argument} \"{instance_id}\" {extra}\0")
        .encode_utf16()
        .collect();
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.as_ptr(),
        lpFile: executable.as_ptr(),
        lpParameters: parameters.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut launch) } == 0 {
        // 取消UAC也从这里退出，由调用方的HidHide租约恢复配置。
        return Err(io::Error::last_os_error());
    }
    Handle::from_raw(launch.hProcess)
}

fn wait_device_task(process: &Handle) -> io::Result<()> {
    use windows_sys::Win32::System::Threading::GetExitCodeProcess;
    match unsafe { WaitForSingleObject(process.0, 30_000) } {
        WAIT_OBJECT_0 => {}
        WAIT_TIMEOUT => {
            return Err(HidHideError::TaskTimeout.into());
        }
        _ => return Err(io::Error::last_os_error()),
    }
    let mut exit_code = 0;
    if unsafe { GetExitCodeProcess(process.0, &mut exit_code) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if exit_code != 0 {
        return Err(HidHideError::TaskFailed(exit_code).into());
    }
    Ok(())
}

/// 读取选定接口所属实体的隔离实例。
pub fn isolation_targets(device_id: &str) -> io::Result<Vec<String>> {
    interface_instance(device_id).and_then(|instance| device_instances(&instance))
}

/// 独立进程持有恢复职责，创建虚拟设备失败或父进程退出时也会重新启用实体。
struct SuspendedDevice<'a> {
    resume: Option<Handle>,
    report: &'a dyn Fn(Event, io::Error),
    process: Handle,
}

impl SuspendedDevice<'_> {
    fn resume(&mut self) -> io::Result<()> {
        let Some(event) = &self.resume else {
            return Ok(());
        };
        // 信号发出后，子进程负责恢复。等待超时也不能在析构时再等一轮。
        event.signal()?;
        let result = wait_device_task(&self.process);
        self.resume = None;
        result
    }
}

impl Drop for SuspendedDevice<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.resume() {
            (self.report)(Event::SuspendedRestore, error);
        }
    }
}

fn suspend_device<'a>(
    instance_id: &str,
    report: &'a dyn Fn(Event, io::Error),
) -> io::Result<SuspendedDevice<'a>> {
    let prefix = format!(r"Local\PadNorm.SuspendUsb.{}", std::process::id());
    let ready_name = format!("{prefix}.ready");
    let resume_name = format!("{prefix}.resume");
    let ready = Handle::event(&ready_name)?;
    let resume = Handle::event(&resume_name)?;
    let process = launch_device_task(
        SUSPEND_ARGUMENT,
        instance_id,
        &format!("{} {ready_name} {resume_name}", std::process::id()),
    )?;
    let mut suspended = SuspendedDevice {
        resume: Some(resume),
        process,
        report,
    };
    let handles = [ready.0, suspended.process.0];
    match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 30_000) } {
        WAIT_OBJECT_0 => Ok(suspended),
        result if result == WAIT_OBJECT_0 + 1 => {
            suspended.resume = None;
            wait_device_task(&suspended.process)?;
            Err(HidHideError::SuspendReady.into())
        }
        WAIT_FAILED => Err(io::Error::last_os_error()),
        _ => Err(HidHideError::SuspendTimeout.into()),
    }
}

fn suspend_until_requested(
    instance_id: &str,
    parent_pid: u32,
    ready_name: &str,
    resume_name: &str,
    report: &dyn Fn(Event, io::Error),
) -> io::Result<()> {
    let parent = Handle::from_raw(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, parent_pid) })?;
    let ready_name = wide(ready_name);
    let resume_name = wide(resume_name);
    let ready =
        Handle::from_raw(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, ready_name.as_ptr()) })?;
    let resume = Handle::from_raw(unsafe {
        OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, resume_name.as_ptr())
    })?;
    let usb = usb_device(instance_id)?;
    let root_id = wide(&device_instance_id(usb.node)?);
    let suspended = unsafe { CM_Disable_DevNode(usb.node, CM_DISABLE_UI_NOT_OK) };
    if suspended == CR_REMOVE_VETOED {
        // 只有已有句柄否决暂停时才重置端口，使 HidHide 生效并关闭旧句柄。
        cycle_usb_port(instance_id)?;
        let usb = usb_device(instance_id)?;
        check_config(unsafe { CM_Disable_DevNode(usb.node, CM_DISABLE_UI_NOT_OK) })?;
    } else {
        check_config(suspended)?;
    }
    let paused = (|| {
        ready.signal()?;
        let handles = [parent.0, resume.0];
        if unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) } == WAIT_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    })();
    // 不强制终止恢复进程；用户在初始化期间拔插时，等待该实例重新出现后再启用。
    retry_forever(
        Duration::from_millis(100),
        || {
            let mut node = 0;
            check_config(unsafe { CM_Locate_DevNodeW(&mut node, root_id.as_ptr(), 0) })
                .and_then(|_| check_config(unsafe { CM_Enable_DevNode(node, 0) }))
        },
        |error| report(Event::SuspendRetry, error),
    );
    paused
}

/// 无限重试：失败时上报并等待固定间隔直到成功，供退出路径上必须完成的清理复用。
#[expect(clippy::disallowed_methods, reason = "设备清理共用的无限重试间隔")]
fn retry_forever<E>(
    interval: Duration,
    mut attempt: impl FnMut() -> Result<(), E>,
    mut report: impl FnMut(E),
) {
    while let Err(error) = attempt() {
        report(error);
        std::thread::sleep(interval);
    }
}

#[cfg(test)]
#[path = "../tests/src/hiding_test.rs"]
mod tests;
