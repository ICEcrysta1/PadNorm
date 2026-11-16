//! 按手柄 HID/XUSB 实例隔离，USB按实例组重连；独立监护进程在主进程退出后归还设备。

use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, Write};
use std::os::windows::{ffi::OsStrExt, io::AsRawHandle, process::CommandExt};
use std::process::{Child, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::interface_instance;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Devices::{
    DeviceAndDriverInstallation::{
        CM_DISABLE_UI_NOT_OK, CM_Disable_DevNode, CM_Enable_DevNode,
        CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Child, CM_Get_DevNode_PropertyW,
        CM_Get_Device_ID_Size, CM_Get_Device_IDW, CM_Get_Device_Interface_List_SizeW,
        CM_Get_Device_Interface_ListW, CM_Get_Parent, CM_Get_Sibling, CM_Locate_DevNodeW,
        CM_MapCrToWin32Err, CR_BUFFER_SMALL, CR_NO_SUCH_DEVNODE, CR_SUCCESS, DN_STARTED,
    },
    Properties::{
        DEVPKEY_Device_Address, DEVPKEY_Device_ClassGuid, DEVPKEY_Device_DevNodeStatus,
        DEVPKEY_Device_LastArrivalDate, DEVPROP_TYPE_FILETIME, DEVPROP_TYPE_GUID,
        DEVPROP_TYPE_UINT32,
    },
    Usb::{GUID_DEVINTERFACE_USB_HUB, IOCTL_USB_HUB_CYCLE_PORT, USB_CYCLE_PORT_PARAMS},
};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_FAILED, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateEventW, EVENT_MODIFY_STATE, GetCurrentProcess, INFINITE, OpenEventW,
    OpenProcess, PROCESS_NAME_NATIVE, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, ResetEvent,
    SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};

const GUARDIAN_ARGUMENT: &str = "--edge-hidhide-guardian";
const CYCLE_ARGUMENT: &str = "--cycle-gamepad-usb-port";
const SUSPEND_ARGUMENT: &str = "--suspend-gamepad-usb-device";
const HID_CLASS: u128 = 0x745a17a0_74d3_11d0_b6fe_00a0c90f57da;
const XUSB_CLASS: u128 = 0xd61ca365_5af4_4486_998b_9db4734c6ca3;
// 所有型号及旧版程序共用全局租约，不能按型号拆开 HidHide 的配置锁。
const LEASE_EVENT: &str = r"Global\VisionOutput.EdgeHidHide.Lease";
const GET_WHITELIST: u32 = 0x8001_6000;
const SET_WHITELIST: u32 = 0x8001_6004;
const GET_BLACKLIST: u32 = 0x8001_6008;
const SET_BLACKLIST: u32 = 0x8001_600c;
const GET_ACTIVE: u32 = 0x8001_6010;
const SET_ACTIVE: u32 = 0x8001_6014;
const GET_INVERSE: u32 = 0x8001_6018;
const GUARDIAN_TIMEOUT: Duration = Duration::from_secs(5);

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
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                i18n!(err_hidhide_busy),
            ));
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
            return Err(io::Error::other(i18n!(err_hidhide_list_length)));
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
            return Err(io::Error::other(i18n!(err_hidhide_state_length)));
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
    language: crate::settings::Language,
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

pub(crate) struct HidingLease {
    plan: GuardianPlan,
    stop: Handle,
    // 主进程保留事件句柄，监护进程在 READY 之前打开同名事件。
    armed: Handle,
    refresh: Handle,
    refreshed: Handle,
    // 主进程和监护进程共同持有；恢复完成前不能创建第二份租约。
    _reservation: Handle,
    guardian: Child,
    released: bool,
}

impl HidingLease {
    /// 重枚举后的子设备可能换实例ID，由监护进程先登记恢复责任再加入隐藏名单。
    pub(crate) fn refresh(&mut self) -> io::Result<()> {
        if unsafe { ResetEvent(self.refreshed.0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        self.refresh.signal()?;
        let handles = [self.refreshed.0, self.guardian.as_raw_handle()];
        match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 5_000) } {
            WAIT_OBJECT_0 => {
                for instance in device_instances(&self.plan.device_instance_id)? {
                    if !contains(&self.plan.instance_ids, &instance) {
                        self.plan.instance_ids.push(instance);
                    }
                }
                Ok(())
            }
            WAIT_FAILED => Err(io::Error::last_os_error()),
            _ => Err(io::Error::other(i18n!(err_hidhide_isolation_ack))),
        }
    }

    /// 完整释放成功后不再重复操作；失败仍保留监护进程及清理重试路径。
    pub(crate) fn release(&mut self) -> io::Result<()> {
        if self.released {
            return Ok(());
        }
        if self.guardian.try_wait()?.is_none()
            && unsafe { WaitForSingleObject(self.armed.0, 0) } == WAIT_OBJECT_0
        {
            // 正常退出由主进程内存完成所有权移交并覆盖设置；异常退出仍由监护独立处理。
            let persisted = crate::settings::directory().and_then(|directory| {
                let path = directory.join("settings.yaml");
                if path.is_file() {
                    preserve_mapping(&self.plan, &path)
                } else {
                    Ok(Vec::new())
                }
            });
            if let Err(error) = persisted {
                eprintln!("{}", i18n!(err_hidhide_persistence, error = error));
            }
        }
        self.stop.signal()?;
        let deadline = Instant::now() + GUARDIAN_TIMEOUT;
        loop {
            match self.guardian.try_wait()? {
                Some(status) => {
                    return if status.success() {
                        // 租约恢复会保留接管前的隐藏基线；归还后由主进程清理已关闭的持久隐藏。
                        crate::settings::directory().and_then(|directory| {
                            sync_persistent(&directory.join("settings.yaml"), None)
                        })?;
                        self.released = true;
                        Ok(())
                    } else {
                        Err(io::Error::other(i18n!(
                            err_hidhide_guardian_restore,
                            status = status
                        )))
                    };
                }
                None if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                None => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        i18n!(err_hidhide_restoring),
                    ));
                }
            }
        }
    }
}

impl Drop for HidingLease {
    fn drop(&mut self) {
        // 显式释放成功后直接返回；失败则重试尚未完成的清理。
        if let Err(error) = self.release() {
            eprintln!("{}", i18n!(err_device_restore_failed, error = error));
        }
    }
}

pub(crate) fn activate<T>(
    instance_id: &str,
    prepare_device: impl FnOnce(&str) -> io::Result<T>,
) -> io::Result<(HidingLease, T)> {
    let reservation = Handle::reserve()?;
    let instance_ids = device_instances(instance_id)?;
    let executable_path = std::env::current_exe()?;
    let executable = nt_image_path()?;
    let before = Driver::open()?.snapshot()?;
    if before.inverse {
        return Err(io::Error::other(i18n!(err_hidhide_inverse)));
    }
    if !before.active && !before.blacklist.is_empty() {
        return Err(io::Error::other(i18n!(err_hidhide_disabled_entries)));
    }
    let prefix = format!(r"Local\VisionOutput.EdgeHidHide.{}", std::process::id());
    let plan = GuardianPlan {
        language: crate::i18n::language(),
        parent_pid: std::process::id(),
        stop_event: format!("{prefix}.stop"),
        armed_event: format!("{prefix}.armed"),
        refresh_event: format!("{prefix}.refresh"),
        refreshed_event: format!("{prefix}.refreshed"),
        device_instance_id: instance_id.to_owned(),
        instance_ids,
        executable,
        before,
    };
    let stop = Handle::event(&plan.stop_event)?;
    let armed = Handle::event(&plan.armed_event)?;
    let refresh = Handle::event(&plan.refresh_event)?;
    let refreshed = Handle::event(&plan.refreshed_event)?;
    let guardian = Command::new(executable_path)
        .arg(GUARDIAN_ARGUMENT)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let mut lease = HidingLease {
        plan: plan.clone(),
        stop,
        armed,
        refresh,
        refreshed,
        _reservation: reservation,
        guardian,
        released: false,
    };
    let stdout = lease
        .guardian
        .stdout
        .take()
        .expect("已创建监护进程输出管道");
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let result = BufReader::new(stdout).read_line(&mut line).map(|_| line);
        let _ = sender.send(result);
    });
    {
        let mut stdin = lease.guardian.stdin.take().expect("已创建监护进程输入管道");
        let plan = serde_saphyr::to_string(&plan).map_err(io::Error::other)?;
        stdin.write_all(plan.as_bytes())?;
        stdin.flush()?;
    }
    match receiver.recv_timeout(GUARDIAN_TIMEOUT) {
        Ok(Ok(line)) if line.trim() == "READY" => {}
        result => {
            let _ = lease.guardian.kill();
            return Err(io::Error::other(i18n!(
                err_hidhide_guardian_ready,
                result = result
            )));
        }
    }
    let activated = (|| -> io::Result<T> {
        // HidHide 控制设备是独占句柄；同一次读改写期间保留它，随后立即关闭。
        let driver = Driver::open()?;
        if driver.snapshot()? != plan.before {
            return Err(io::Error::other(i18n!(err_hidhide_startup_changed)));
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
        drop(driver);
        prepare_device(instance_id)
    })();
    match activated {
        Ok(prepared) => Ok((lease, prepared)),
        Err(error) => {
            if let Err(release_error) = lease.release() {
                return Err(io::Error::other(i18n!(
                    err_device_restore_after_error,
                    error = error,
                    release_error = release_error
                )));
            }
            Err(error)
        }
    }
}

/// 在普通初始化之前分派监护或升权后的单设备 USB 重连任务。
pub fn run_guardian_if_requested() -> io::Result<bool> {
    let mut arguments = std::env::args_os().skip(1);
    let argument = arguments.next();
    if matches!(argument.as_deref(), Some(value) if value == OsStr::new(SUSPEND_ARGUMENT) || value == OsStr::new(CYCLE_ARGUMENT))
    {
        let language = arguments
            .next()
            .ok_or_else(|| io::Error::other(i18n!(err_device_suspend_arguments)))?;
        let language =
            serde_saphyr::from_str(&language.to_string_lossy()).map_err(io::Error::other)?;
        crate::i18n::set_language(language);
    }
    if argument.as_deref() == Some(OsStr::new(SUSPEND_ARGUMENT)) {
        let parameters = arguments
            .map(|value| {
                value
                    .into_string()
                    .map_err(|_| io::Error::other(i18n!(err_device_suspend_encoding)))
            })
            .collect::<io::Result<Vec<_>>>()?;
        let [instance_id, parent_pid, ready, resume] = parameters.as_slice() else {
            return Err(io::Error::other(i18n!(err_device_suspend_arguments)));
        };
        let parent_pid = parent_pid.parse().map_err(io::Error::other)?;
        if let Err(error) = suspend_until_requested(instance_id, parent_pid, ready, resume) {
            eprintln!("{}", i18n!(err_device_suspend_restore, error = error));
            std::process::exit(error.raw_os_error().unwrap_or(1));
        }
        return Ok(true);
    }
    if argument.as_deref() == Some(OsStr::new(CYCLE_ARGUMENT)) {
        let instance_id = arguments
            .next()
            .and_then(|value| value.into_string().ok())
            .ok_or_else(|| io::Error::other(i18n!(err_device_cycle_instance)))?;
        if let Err(error) = cycle_usb_port(&instance_id) {
            eprintln!("{}", i18n!(err_device_cycle_failed, error = error));
            std::process::exit(error.raw_os_error().unwrap_or(1));
        }
        return Ok(true);
    }
    if argument.as_deref() != Some(OsStr::new(GUARDIAN_ARGUMENT)) {
        return Ok(false);
    }
    let mut plan: GuardianPlan =
        serde_saphyr::from_reader(io::stdin().lock()).map_err(io::Error::other)?;
    crate::i18n::set_language(plan.language);
    let parent = Handle::from_raw(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, plan.parent_pid) })?;
    let stop_name = wide(&plan.stop_event);
    let armed_name = wide(&plan.armed_event);
    let stop = Handle::from_raw(unsafe {
        OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, stop_name.as_ptr())
    })?;
    let armed = Handle::from_raw(unsafe {
        OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, armed_name.as_ptr())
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
                    if unsafe { ResetEvent(refresh.0) } == 0 {
                        return Err(io::Error::last_os_error());
                    }
                    let instances = device_instances(&plan.device_instance_id)?;
                    for instance in instances {
                        if !contains(&plan.instance_ids, &instance) {
                            plan.instance_ids.push(instance);
                        }
                    }
                    hide_instances(&Driver::open()?, &plan.instance_ids)?;
                    refreshed.signal()?;
                }
                _ => return Err(io::Error::last_os_error()),
            }
        }
    })();
    if unsafe { WaitForSingleObject(armed.0, 0) } == WAIT_OBJECT_0 {
        let reason = match &waited {
            Ok(reason) => *reason,
            Err(_) if unsafe { WaitForSingleObject(parent.0, 0) } == WAIT_OBJECT_0 => {
                ReleaseReason::ParentExited
            }
            Err(_) => ReleaseReason::Requested,
        };
        // 恢复失败时继续持有原快照和全局租约，防止下一次接管把残留配置当作原状。
        while let Err(error) = restore(&plan, reason) {
            eprintln!("{}", i18n!(err_hidhide_restore_retry, error = error));
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    waited.map(|_| true)
}

fn hide_instances(driver: &Driver, instances: &[String]) -> io::Result<()> {
    let mut blacklist = driver.list(GET_BLACKLIST)?;
    let previous_len = blacklist.len();
    for instance in instances {
        if !contains(&blacklist, instance) {
            blacklist.push(instance.clone());
        }
    }
    if blacklist.len() != previous_len {
        driver.set_list(SET_BLACKLIST, &blacklist)?;
    }
    Ok(())
}

/// 在发现设备前恢复持久隐藏；仅增删本程序登记的条目，活动租约结束前不撤销其基线。
pub(crate) fn sync_persistent(
    path: &std::path::Path,
    active_id: Option<&str>,
) -> io::Result<crate::settings::Settings> {
    use crate::settings::Settings;

    let mut settings = Settings::current_at(path)?;
    let previous = settings.controller_state.clone();
    let mut desired = Vec::new();
    if settings.restore_mapping {
        for instances in previous.mapped.values() {
            for instance in instances {
                if !contains(&desired, instance) {
                    desired.push(instance.clone());
                }
            }
        }
    }
    if let Some(instances) = active_id.and_then(|id| previous.mapped.get(id)) {
        for instance in instances {
            if !contains(&desired, instance) {
                desired.push(instance.clone());
            }
        }
    }
    if desired.is_empty()
        && previous.hidden.is_empty()
        && previous.applications.is_empty()
        && !previous.activated
    {
        return Ok(settings);
    }
    let driver = Driver::open()?;
    let current = driver.snapshot()?;
    if !desired.is_empty() && current.inverse {
        return Err(io::Error::other(i18n!(err_hidhide_inverse)));
    }
    if !desired.is_empty()
        && !current.active
        && !current.blacklist.is_empty()
        && !previous.activated
    {
        return Err(io::Error::other(i18n!(err_hidhide_disabled_entries)));
    }
    let executable = nt_image_path()?;
    let mut next = previous.clone();
    next.hidden.retain(|instance| contains(&desired, instance));
    for instance in &desired {
        if !contains(&current.blacklist, instance) && !contains(&next.hidden, instance) {
            next.hidden.push(instance.clone());
        }
    }
    next.applications
        .retain(|application| !desired.is_empty() && same(application, &executable));
    if !desired.is_empty()
        && !contains(&current.whitelist, &executable)
        && !contains(&next.applications, &executable)
    {
        next.applications.push(executable.clone());
    }
    next.activated |= !desired.is_empty() && !current.active;
    // 先保存新增与待清理条目的并集；中途失败或退出后仍有足够信息完成清理。
    let mut pending = next.clone();
    for instance in &previous.hidden {
        if !contains(&pending.hidden, instance) {
            pending.hidden.push(instance.clone());
        }
    }
    for application in &previous.applications {
        if !contains(&pending.applications, application) {
            pending.applications.push(application.clone());
        }
    }
    if pending != previous {
        let saved =
            Settings::save_controller_state_at(path, |state| state.update_hiding(&pending))?;
        next.mapped = saved.mapped;
        next.device_names = saved.device_names;
    }
    let mut blacklist = current.blacklist.clone();
    blacklist
        .retain(|instance| !contains(&pending.hidden, instance) || contains(&desired, instance));
    for instance in &desired {
        if !contains(&blacklist, instance) {
            blacklist.push(instance.clone());
        }
    }
    let mut whitelist = current.whitelist.clone();
    whitelist.retain(|application| {
        !contains(&pending.applications, application)
            || (!desired.is_empty() && same(application, &executable))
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
        if next.activated && current.active && blacklist.is_empty() {
            driver.ioctl(SET_ACTIVE, &[0], &mut [])?;
        }
        next.activated = false;
    }
    if next != pending {
        next = Settings::save_controller_state_at(path, |state| state.update_hiding(&next))?;
    }
    settings.controller_state = next;
    Ok(settings)
}

/// 同一路径再次到达也属于新连接，避免快速拔插落在两次发现之间而漏掉自动恢复。
pub(crate) fn device_arrival(id: &str) -> io::Result<u64> {
    let instance = wide(&interface_instance(id)?);
    let mut node = 0;
    check_config(unsafe { CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) })?;
    device_property(node, &DEVPKEY_Device_LastArrivalDate, DEVPROP_TYPE_FILETIME)
        .map(u64::from_le_bytes)
}

pub(crate) fn remember_mapping(
    path: &std::path::Path,
    id: &str,
    name: Option<&str>,
) -> io::Result<crate::settings::ControllerState> {
    let instances = name
        .map(|_| interface_instance(id).and_then(|instance| device_instances(&instance)))
        .transpose()?;
    crate::settings::Settings::save_controller_state_at(path, |state| {
        if let Some(name) = name {
            state.mapped.insert(id.to_owned(), instances.unwrap());
            state.device_names.insert(id.to_owned(), name.to_owned());
        } else {
            state.mapped.remove(id);
            state.device_names.remove(id);
        }
    })
}

/// 持久状态是可独立失败的操作，不能决定租约恢复是否继续。
fn preserve_mapping(
    plan: &GuardianPlan,
    settings_path: &std::path::Path,
) -> io::Result<Vec<String>> {
    let mut retained = Vec::new();
    crate::settings::Settings::update_at(settings_path, |settings| {
        if settings.restore_mapping {
            retained = settings
                .controller_state
                .mapped
                .values()
                .flatten()
                .cloned()
                .collect();
            // 活动期间开启持久隐藏时，原租约新增的条目转交给持久状态，避免退出时先暴露实体。
            for instance in &plan.instance_ids {
                if contains(&retained, instance)
                    && !contains(&plan.before.blacklist, instance)
                    && !contains(&settings.controller_state.hidden, instance)
                {
                    settings.controller_state.hidden.push(instance.clone());
                }
            }
            if !retained.is_empty() {
                if !contains(&plan.before.whitelist, &plan.executable)
                    && !contains(&settings.controller_state.applications, &plan.executable)
                {
                    settings
                        .controller_state
                        .applications
                        .push(plan.executable.clone());
                }
                settings.controller_state.activated |= !plan.before.active;
            }
        }
        Ok(())
    })?;
    Ok(retained)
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
            .retain(|entry| !same(entry, &plan.executable));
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

/// 正常释放只读主进程已保存的意图；只有主进程退出后监护才接管设置写入。
fn restore_persistence(
    plan: &GuardianPlan,
    path: &std::path::Path,
    reason: ReleaseReason,
) -> io::Result<Vec<String>> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    match reason {
        ReleaseReason::Requested => {
            let settings = crate::settings::Settings::parse(&std::fs::read_to_string(path)?)?;
            Ok(if settings.restore_mapping {
                // 只保留已完成所有权移交的条目；主进程保存失败时仍须归还本租约新增的隐藏。
                settings
                    .controller_state
                    .mapped
                    .into_values()
                    .flatten()
                    .filter(|instance| {
                        contains(&settings.controller_state.hidden, instance)
                            || contains(&plan.before.blacklist, instance)
                    })
                    .collect()
            } else {
                Vec::new()
            })
        }
        ReleaseReason::ParentExited => {
            crate::settings::Settings::load_at(path)?;
            preserve_mapping(plan, path)
        }
    }
}

fn restore(plan: &GuardianPlan, reason: ReleaseReason) -> io::Result<()> {
    let persistence = crate::settings::directory().and_then(|directory| {
        let path = directory.join("settings.yaml");
        let retained = restore_persistence(plan, &path, reason)?;
        Ok((path, retained))
    });
    let retained = match &persistence {
        Ok((_, retained)) => retained.as_slice(),
        Err(error) => {
            eprintln!("{}", i18n!(err_hidhide_persistence, error = error));
            &[]
        }
    };
    let deadline = Instant::now() + GUARDIAN_TIMEOUT;
    let driver = loop {
        match Driver::open() {
            Ok(driver) => break driver,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(error),
        }
    };
    let current = driver.snapshot()?;
    let restored = restored_snapshot(plan, current.clone(), retained);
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
        && let Ok((path, _)) = persistence
        && path.is_file()
        && let Err(error) = sync_persistent(&path, None)
    {
        eprintln!("{}", i18n!(err_hidhide_persistence, error = error));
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

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

fn same(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

fn contains(entries: &[String], value: &str) -> bool {
    entries.iter().any(|entry| same(entry, value))
}

fn same_set(left: &[String], right: &[String]) -> bool {
    left.len() == right.len() && left.iter().all(|entry| contains(right, entry))
}

pub(crate) fn device_instance_id(node: u32) -> io::Result<String> {
    let mut size = 0;
    check_config(unsafe { CM_Get_Device_ID_Size(&mut size, node, 0) })?;
    let mut buffer = vec![0; size as usize + 1];
    check_config(unsafe { CM_Get_Device_IDW(node, buffer.as_mut_ptr(), buffer.len() as u32, 0) })?;
    String::from_utf16(&buffer[..size as usize]).map_err(io::Error::other)
}

pub(crate) fn interfaces(
    interface: &windows_sys::core::GUID,
    instance_id: Option<&str>,
) -> io::Result<Vec<String>> {
    let instance = instance_id.map(wide);
    let instance = instance.as_ref().map_or(null(), |value| value.as_ptr());
    loop {
        let mut size = 0;
        check_config(unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &mut size,
                interface,
                instance,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        })?;
        let mut buffer = vec![0; size as usize];
        let status = unsafe {
            CM_Get_Device_Interface_ListW(
                interface,
                instance,
                buffer.as_mut_ptr(),
                size,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if status == CR_BUFFER_SMALL {
            continue;
        }
        check_config(status)?;
        return buffer
            .split(|word| *word == 0)
            .filter(|entry| !entry.is_empty())
            .map(|entry| String::from_utf16(entry).map_err(io::Error::other))
            .collect();
    }
}

fn device_property<const N: usize>(
    node: u32,
    key: &windows_sys::Win32::Foundation::DEVPROPKEY,
    expected_type: u32,
) -> io::Result<[u8; N]> {
    let mut value = [0; N];
    let mut size = N as u32;
    let mut property_type = 0;
    check_config(unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            key,
            &mut property_type,
            value.as_mut_ptr(),
            &mut size,
            0,
        )
    })?;
    if size as usize != N || property_type != expected_type {
        return Err(io::Error::other(i18n!(err_device_property)));
    }
    Ok(value)
}

fn device_class(node: u32) -> io::Result<u128> {
    let mut bytes = device_property::<16>(node, &DEVPKEY_Device_ClassGuid, DEVPROP_TYPE_GUID)?;
    // GUID 的前三段按小端存储，其余八字节保持原序。
    bytes[..4].reverse();
    bytes[4..6].reverse();
    bytes[6..8].reverse();
    Ok(u128::from_be_bytes(bytes))
}

struct UsbDevice {
    node: u32,
    hub_path: String,
    port: u32,
}

fn usb_device(instance_id: &str) -> io::Result<UsbDevice> {
    let instance = wide(instance_id);
    let mut node = 0;
    check_config(unsafe { CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) })?;
    if !matches!(device_class(node)?, HID_CLASS | XUSB_CLASS) {
        return Err(io::Error::other(i18n!(err_device_instance_kind)));
    }
    loop {
        let mut parent = 0;
        check_config(unsafe { CM_Get_Parent(&mut parent, node, 0) })?;
        let parent_id = device_instance_id(parent)?;
        if let Some(hub_path) = interfaces(&GUID_DEVINTERFACE_USB_HUB, Some(&parent_id))?
            .into_iter()
            .next()
        {
            let port = u32::from_le_bytes(device_property(
                node,
                &DEVPKEY_Device_Address,
                DEVPROP_TYPE_UINT32,
            )?);
            if port == 0 {
                return Err(io::Error::other(i18n!(err_device_usb_port)));
            }
            return Ok(UsbDevice {
                node,
                hub_path,
                port,
            });
        }
        node = parent;
    }
}

/// 蓝牙从所选BTHENUM HID服务收集父子实例，USB仍使用原有复合设备实例组。
pub(crate) fn device_instances(instance_id: &str) -> io::Result<Vec<String>> {
    let instance = wide(instance_id);
    let mut node = 0;
    check_config(unsafe { CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) })?;
    if !matches!(device_class(node)?, HID_CLASS | XUSB_CLASS) {
        return Err(io::Error::other(i18n!(err_device_instance_kind)));
    }
    let mut parent = 0;
    check_config(unsafe { CM_Get_Parent(&mut parent, node, 0) })?;
    if device_instance_id(parent)?
        .to_ascii_uppercase()
        .starts_with("BTHENUM\\")
    {
        hidden_instances(parent)
    } else {
        hidden_instances(usb_device(instance_id)?.node)
    }
}

fn hidden_instances(root: u32) -> io::Result<Vec<String>> {
    let mut instances = Vec::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        // 对应 HidHide 客户端的 HID 子设备与 XUSB 实例；复合父设备及音频不隐藏。
        if matches!(device_class(node)?, HID_CLASS | XUSB_CLASS) {
            instances.push(device_instance_id(node)?);
        }
        let mut child = 0;
        let status = unsafe { CM_Get_Child(&mut child, node, 0) };
        if status == CR_NO_SUCH_DEVNODE {
            continue;
        }
        check_config(status)?;
        loop {
            pending.push(child);
            let status = unsafe { CM_Get_Sibling(&mut child, child, 0) };
            if status == CR_NO_SUCH_DEVNODE {
                break;
            }
            check_config(status)?;
        }
    }
    Ok(instances)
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
        return Err(io::Error::other(i18n!(
            err_device_cycle_status,
            status = status
        )));
    }
    // 端口请求完成后 PnP 仍可能正在拆除旧栈；必须等新一轮到达并启动后才能打开输入。
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let ready = (|| -> io::Result<bool> {
            let mut node = 0;
            check_config(unsafe { CM_Locate_DevNodeW(&mut node, root.as_ptr(), 0) })?;
            let next_arrival =
                device_property::<8>(node, &DEVPKEY_Device_LastArrivalDate, DEVPROP_TYPE_FILETIME)?;
            let state = u32::from_le_bytes(device_property(
                node,
                &DEVPKEY_Device_DevNodeStatus,
                DEVPROP_TYPE_UINT32,
            )?);
            Ok(next_arrival != arrival && state & DN_STARTED != 0)
        })();
        match ready {
            Ok(true) => return Ok(()),
            // 移除与属性重建并非原子完成；只等待同一实例及其属性重新就绪。
            Err(error) if !matches!(error.raw_os_error(), Some(433 | 1167 | 1168)) => {
                return Err(error);
            }
            _ => {}
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                i18n!(err_device_reenumeration_timeout),
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn check_config(status: u32) -> io::Result<()> {
    if status == CR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(
            unsafe { CM_MapCrToWin32Err(status, 31) } as i32,
        ))
    }
}

/// 复用同一升权入口执行单设备任务，不接受外部指定的集线器或端口号。
fn launch_device_task(argument: &str, instance_id: &str, extra: &str) -> io::Result<Handle> {
    use windows_sys::Win32::UI::{
        Shell::{
            SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
            ShellExecuteExW,
        },
        WindowsAndMessaging::SW_HIDE,
    };
    // 升权参数只允许实际设备实例ID的字符，禁止引号或空白改变命令参数边界。
    if !instance_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '\\' | '&' | '_' | '-'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            i18n!(err_device_invalid_instance),
        ));
    }
    let executable: Vec<u16> = std::env::current_exe()?
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let verb: Vec<u16> = "runas\0".encode_utf16().collect();
    // 附加参数由调用方生成，只包含当前进程ID及本进程创建的事件名。
    let language = serde_json::to_string(&crate::i18n::language()).map_err(io::Error::other)?;
    let parameters: Vec<u16> = format!("{argument} {language} \"{instance_id}\" {extra}\0")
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
    use windows_sys::Win32::{Foundation::WAIT_TIMEOUT, System::Threading::GetExitCodeProcess};
    match unsafe { WaitForSingleObject(process.0, 30_000) } {
        WAIT_OBJECT_0 => {}
        WAIT_TIMEOUT => {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                i18n!(err_device_task_timeout),
            ));
        }
        _ => return Err(io::Error::last_os_error()),
    }
    let mut exit_code = 0;
    if unsafe { GetExitCodeProcess(process.0, &mut exit_code) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if exit_code != 0 {
        return Err(io::Error::other(i18n!(
            err_device_task_failed,
            exit_code = exit_code
        )));
    }
    Ok(())
}

pub(crate) fn reconnect_device(instance_id: &str) -> io::Result<()> {
    wait_device_task(&launch_device_task(CYCLE_ARGUMENT, instance_id, "")?)
}

/// 独立进程持有恢复职责，创建虚拟设备失败或父进程退出时也会重新启用实体。
pub(crate) struct SuspendedDevice {
    resume: Handle,
    process: Handle,
}

impl SuspendedDevice {
    pub(crate) fn resume(&mut self) -> io::Result<()> {
        self.resume.signal()?;
        wait_device_task(&self.process)
    }
}

impl Drop for SuspendedDevice {
    fn drop(&mut self) {
        if let Err(error) = self.resume() {
            eprintln!("{}", i18n!(err_device_suspended_restore, error = error));
        }
    }
}

pub(crate) fn suspend_device(instance_id: &str) -> io::Result<SuspendedDevice> {
    let prefix = format!(r"Local\VisionOutput.SuspendUsb.{}", std::process::id());
    let ready_name = format!("{prefix}.ready");
    let resume_name = format!("{prefix}.resume");
    let ready = Handle::event(&ready_name)?;
    let resume = Handle::event(&resume_name)?;
    let process = launch_device_task(
        SUSPEND_ARGUMENT,
        instance_id,
        &format!("{} {ready_name} {resume_name}", std::process::id()),
    )?;
    let suspended = SuspendedDevice { resume, process };
    let handles = [ready.0, suspended.process.0];
    match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 30_000) } {
        WAIT_OBJECT_0 => Ok(suspended),
        result if result == WAIT_OBJECT_0 + 1 => {
            wait_device_task(&suspended.process)?;
            Err(io::Error::other(i18n!(err_device_suspend_ready)))
        }
        WAIT_FAILED => Err(io::Error::last_os_error()),
        _ => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            i18n!(err_device_suspend_timeout),
        )),
    }
}

fn suspend_until_requested(
    instance_id: &str,
    parent_pid: u32,
    ready_name: &str,
    resume_name: &str,
) -> io::Result<()> {
    let parent = Handle::from_raw(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, parent_pid) })?;
    let ready_name = wide(ready_name);
    let resume_name = wide(resume_name);
    let ready =
        Handle::from_raw(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, ready_name.as_ptr()) })?;
    let resume = Handle::from_raw(unsafe {
        OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, resume_name.as_ptr())
    })?;
    // 先让 HidHide 在新设备栈生效，关闭游戏已有的旧句柄，避免其否决暂停。
    cycle_usb_port(instance_id)?;
    let usb = usb_device(instance_id)?;
    let root_id = wide(&device_instance_id(usb.node)?);
    check_config(unsafe { CM_Disable_DevNode(usb.node, CM_DISABLE_UI_NOT_OK) })?;
    let paused = (|| {
        ready.signal()?;
        let handles = [parent.0, resume.0];
        if unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) } == WAIT_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    })();
    // 不强制终止恢复进程；用户在初始化期间拔插时，等待该实例重新出现后再启用。
    loop {
        let mut node = 0;
        let restored = check_config(unsafe { CM_Locate_DevNodeW(&mut node, root_id.as_ptr(), 0) })
            .and_then(|_| check_config(unsafe { CM_Enable_DevNode(node, 0) }));
        match restored {
            Ok(()) => break,
            Err(error) => {
                eprintln!("{}", i18n!(err_device_restore_retry, error = error));
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    paused
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn lease_restoration_is_independent_of_settings_recovery() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(format!(
            "padnorm-restore-settings-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = root.join("settings.yaml");
        Settings::load_at(&path).unwrap();
        let before = Snapshot {
            whitelist: Vec::new(),
            blacklist: Vec::new(),
            active: false,
            inverse: false,
        };
        let plan = GuardianPlan {
            language: crate::settings::Language::En,
            parent_pid: std::process::id(),
            stop_event: String::new(),
            armed_event: String::new(),
            refresh_event: String::new(),
            refreshed_event: String::new(),
            device_instance_id: "lease-device".into(),
            instance_ids: vec!["lease-device".into()],
            executable: "application".into(),
            before: before.clone(),
        };
        Settings::save_controller_state_at(&path, |state| {
            state
                .mapped
                .insert("controller".into(), plan.instance_ids.clone());
        })
        .unwrap();
        assert!(
            restore_persistence(&plan, &path, ReleaseReason::Requested)
                .unwrap()
                .is_empty()
        );
        std::fs::write(&path, "debug: [").unwrap();
        // 正常退出用主进程内存移交所有权，同时覆盖已经损坏的磁盘文件。
        let retained = preserve_mapping(&plan, &path).unwrap();
        assert_eq!(retained, plan.instance_ids);
        assert_eq!(
            Settings::current_at(&path).unwrap().controller_state.hidden,
            plan.instance_ids
        );
        assert!(Settings::parse(&std::fs::read_to_string(&path).unwrap()).is_ok());
        let content = std::fs::read_to_string(&path).unwrap();
        {
            // 禁止替换目标文件，正常释放仍须成功读取意图，不能尝试保存或修复文件。
            let _read_only = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(&path)
                .unwrap();
            assert_eq!(
                restore_persistence(&plan, &path, ReleaseReason::Requested).unwrap(),
                retained
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
        }
        let settings = Settings::current_at(&path).unwrap();
        Settings::save_preferences_at(
            &path,
            &settings.repositories,
            crate::settings::Language::Ja,
            None,
            true,
            &Default::default(),
        )
        .unwrap();
        let latest = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            restore_persistence(&plan, &path, ReleaseReason::Requested).unwrap(),
            retained
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), latest);
        assert_eq!(
            Settings::parse(&latest).unwrap().language,
            crate::settings::Language::Ja
        );
        let current = Snapshot {
            whitelist: vec![plan.executable.clone()],
            blacklist: plan.instance_ids.clone(),
            active: true,
            inverse: false,
        };
        assert_eq!(
            restored_snapshot(&plan, current.clone(), &retained),
            current
        );
        // 崩溃后的独立监护没有主进程内存；解析失败仍按租约快照归还自己的修改。
        std::fs::write(&path, "debug: [").unwrap();
        let persistence = restore_persistence(&plan, &path, ReleaseReason::ParentExited);
        assert!(persistence.is_err());
        assert_eq!(
            restored_snapshot(&plan, current.clone(), &persistence.unwrap_or_default()),
            before
        );
        let mut changed = current;
        changed.blacklist.push("other-device".into());
        changed.whitelist.push("other-application".into());
        let restored = restored_snapshot(&plan, changed, &[]);
        assert_eq!(restored.blacklist, ["other-device"]);
        assert_eq!(restored.whitelist, ["other-application"]);
        assert!(restored.active);
        assert!(root.starts_with(std::env::temp_dir()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "需要本机HidHide；仅登记不存在的测试实例，并自动撤销"]
    fn persistent_hiding_retains_offline_devices_and_restores_owned_entries() {
        let _reservation = Handle::reserve().unwrap();
        let before = Driver::open().unwrap().snapshot().unwrap();
        let root = std::env::temp_dir().join(format!(
            "padnorm-hiding-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = root.join("settings.yaml");
        let mut settings = Settings::load_at(&path).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                if let Ok(content) = std::fs::read_to_string(&self.0)
                    && let Ok(settings) = Settings::parse(&content)
                {
                    let _ = Settings::save_preferences_at(
                        &self.0,
                        &settings.repositories,
                        settings.language,
                        None,
                        false,
                        &Default::default(),
                    );
                    let _ = sync_persistent(&self.0, None);
                }
                if let Some(root) = self.0.parent()
                    && root.starts_with(std::env::temp_dir())
                {
                    let _ = std::fs::remove_dir_all(root);
                }
            }
        }
        let _cleanup = Cleanup(path.clone());
        let instances = vec![
            r"HID\VID_0000&PID_0000\PADNORM-PERSISTENCE-TEST".to_owned(),
            r"BTHENUM\PADNORM-PERSISTENCE-TEST".to_owned(),
        ];
        settings
            .controller_state
            .mapped
            .insert("test-controller".into(), instances.clone());
        Settings::save_controller_state_at(&path, |state| {
            *state = settings.controller_state.clone()
        })
        .unwrap();
        let applied = sync_persistent(&path, None).unwrap();
        assert_eq!(applied.controller_state.hidden, instances);
        let cloaked = Driver::open().unwrap().snapshot().unwrap();
        assert!(cloaked.active);
        assert!(instances.iter().all(|id| contains(&cloaked.blacklist, id)));
        assert_eq!(
            sync_persistent(&path, None).unwrap().controller_state,
            applied.controller_state
        );
        Settings::save_preferences_at(
            &path,
            &settings.repositories,
            settings.language,
            None,
            false,
            &Default::default(),
        )
        .unwrap();
        assert_eq!(
            sync_persistent(&path, Some("test-controller"))
                .unwrap()
                .controller_state
                .hidden,
            instances
        );
        let cleared = sync_persistent(&path, None).unwrap();
        assert!(cleared.controller_state.hidden.is_empty());
        assert!(
            cleared
                .controller_state
                .mapped
                .contains_key("test-controller")
        );
        assert_eq!(Driver::open().unwrap().snapshot().unwrap(), before);
        Settings::save_preferences_at(
            &path,
            &settings.repositories,
            settings.language,
            None,
            true,
            &Default::default(),
        )
        .unwrap();
        sync_persistent(&path, None).unwrap();
        remember_mapping(&path, "test-controller", None).unwrap();
        sync_persistent(&path, None).unwrap();
        assert_eq!(Driver::open().unwrap().snapshot().unwrap(), before);
    }
}
