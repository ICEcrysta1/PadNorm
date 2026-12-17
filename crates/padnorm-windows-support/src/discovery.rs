//! Windows 实例定位、设备树属性和 USB 集线器接口查询。

use std::io;
use std::mem::size_of;
use std::os::windows::io::AsRawHandle;
use std::os::windows::io::FromRawHandle;
use std::os::windows::io::OwnedHandle;
use std::ptr::null;
use std::ptr::null_mut;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use padnorm_gamepad::models::OutputKind;
use padnorm_gamepad::models::UsbOutput;
use padnorm_sdl::Discovery;
use padnorm_sdl::Gamepads;
use padnorm_sdl::Interface;
use windows_sys::Wdk::Devices::Bluetooth::DEVPKEY_Bluetooth_DeviceAddress;
use windows_sys::Win32::Devices::Bluetooth::BLUETOOTH_ADDRESS;
use windows_sys::Win32::Devices::Bluetooth::BLUETOOTH_ADDRESS_0;
use windows_sys::Win32::Devices::Bluetooth::BLUETOOTH_DEVICE_INFO;
use windows_sys::Win32::Devices::Bluetooth::BluetoothGetDeviceInfo;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Get_Child;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Get_DevNode_PropertyW;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Get_Device_ID_Size;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Get_Device_IDW;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Get_Device_Interface_List_SizeW;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Get_Device_Interface_ListW;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Get_Parent;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Get_Sibling;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_LOCATE_DEVNODE_NORMAL;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Locate_DevNodeW;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_MapCrToWin32Err;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_NOTIFY_ACTION;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_NOTIFY_EVENT_DATA;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_NOTIFY_FILTER;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Register_Notification;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CM_Unregister_Notification;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CR_BUFFER_SMALL;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CR_NO_SUCH_DEVNODE;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CR_SUCCESS;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::HCMNOTIFICATION;
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_Address;
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_BusReportedDeviceDesc;
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_ClassGuid;
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_LastArrivalDate;
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_Service;
use windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_FILETIME;
use windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_GUID;
use windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_STRING;
use windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_UINT32;
use windows_sys::Win32::Devices::Usb::GUID_DEVINTERFACE_USB_HUB;
use windows_sys::Win32::Foundation::DEVPROPKEY;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::Foundation::GENERIC_READ;
use windows_sys::Win32::Foundation::GENERIC_WRITE;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::CreateFileW;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_WRITE;
use windows_sys::Win32::Storage::FileSystem::OPEN_EXISTING;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::core::GUID;

const HID_CLASS: u128 = 0x745a17a0_74d3_11d0_b6fe_00a0c90f57da;
const XUSB_CLASS: u128 = 0xd61ca365_5af4_4486_998b_9db4734c6ca3;
const HID_INTERFACE: GUID = GUID::from_u128(0x4d1e55b2_f16f_11cf_88cb_001111000030);
const XUSB_INTERFACE: GUID = GUID::from_u128(0xec87f1e3_c13b_4100_b5f7_8b84d54260cb);

#[derive(Debug)]
pub enum Error {
    InvalidIdentity,
    InvalidProperty,
    UnsupportedDevice,
    InvalidUsbPort,
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidIdentity => "实体 HID 路径格式无效",
            Self::InvalidProperty => "设备属性的类型或长度无效",
            Self::UnsupportedDevice => "所选设备不是 HID 或 XUSB 手柄实例",
            Self::InvalidUsbPort => "手柄 USB 端口号无效",
        })
    }
}

impl std::error::Error for Error {}

// 通知回调不访问 SDL 或会话内存，设备线程在分派下一批事件前核对归属。
static XUSB_REVISION: AtomicU64 = AtomicU64::new(0);
struct Devices {
    notification: HCMNOTIFICATION,
    revision: u64,
}
unsafe extern "system" fn xusb_changed(
    _: HCMNOTIFICATION,
    _: *const std::ffi::c_void,
    _: CM_NOTIFY_ACTION,
    _: *const CM_NOTIFY_EVENT_DATA,
    _: u32,
) -> u32 {
    XUSB_REVISION.fetch_add(1, Ordering::Relaxed);
    ERROR_SUCCESS
}

pub fn open() -> io::Result<Gamepads> {
    let mut filter = CM_NOTIFY_FILTER {
        cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
        FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
        ..Default::default()
    };
    filter.u.DeviceInterface.ClassGuid = XUSB_INTERFACE;
    let mut devices = Devices {
        notification: null_mut(),
        revision: XUSB_REVISION.load(Ordering::Relaxed),
    };
    check_config(unsafe {
        CM_Register_Notification(
            &filter,
            null(),
            Some(xusb_changed),
            &mut devices.notification,
        )
    })?;
    Gamepads::open(devices)
}

impl Drop for Devices {
    fn drop(&mut self) {
        if !self.notification.is_null() {
            unsafe { CM_Unregister_Notification(self.notification) };
        }
    }
}

impl Discovery for Devices {
    fn resolve(&self, path: &str) -> Interface {
        physical_interface(path)
    }
    fn same_path(&self, left: &str, right: &str) -> bool {
        same_path(left, right)
    }
    fn changed(&mut self) -> bool {
        let current = XUSB_REVISION.load(Ordering::Relaxed);
        std::mem::replace(&mut self.revision, current) != current
    }
}

pub fn same_path(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

pub(crate) fn uses_xinput_slot(path: &str) -> bool {
    path.rsplit_once('#').is_some_and(|(_, interface)| {
        interface.eq_ignore_ascii_case("{ec87f1e3-c13b-4100-b5f7-8b84d54260cb}")
    })
}

/// 与设备枚举的 FILETIME 到达时间使用同一时基。
pub fn arrival_timestamp() -> u64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

    let mut completed = FILETIME::default();
    unsafe { GetSystemTimeAsFileTime(&mut completed) };
    (u64::from(completed.dwHighDateTime) << 32) | u64::from(completed.dwLowDateTime)
}

/// HID/XUSB 接口路径转换为统一大写的实例 ID；蓝牙内嵌服务 GUID 保留，只剥离末尾接口 GUID。
pub(crate) fn interface_instance(path: &str) -> io::Result<String> {
    path.strip_prefix(r"\\?\")
        .and_then(|path| path.rsplit_once("#{"))
        .map(|(instance, _)| instance.replace('#', "\\").to_ascii_uppercase())
        .ok_or_else(|| io::Error::other(Error::InvalidIdentity))
}

/// 蓝牙链路断开后 Windows 仍可能保留 HID 节点，按所选实例对应的蓝牙地址查询连接状态。
pub(crate) fn bluetooth_disconnected(path: &str) -> bool {
    let Ok(instance) = interface_instance(path) else {
        return false;
    };
    let mut node = 0;
    match unsafe {
        CM_Locate_DevNodeW(
            &mut node,
            wide(&instance).as_ptr(),
            CM_LOCATE_DEVNODE_NORMAL,
        )
    } {
        CR_NO_SUCH_DEVNODE => return true,
        CR_SUCCESS => {}
        _ => return false,
    }
    let mut parent = 0;
    if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
        return false;
    }
    // 父节点的属性包含 12 位十六进制地址和 UTF-16 终止符。
    let Ok(bytes) = device_property::<26>(
        parent,
        &DEVPKEY_Bluetooth_DeviceAddress,
        DEVPROP_TYPE_STRING,
    ) else {
        return false;
    };
    let address = bytes.as_chunks::<2>().0[..12]
        .iter()
        .try_fold(0_u64, |address, pair| {
            let digit = char::from_u32(u32::from(u16::from_le_bytes(*pair)))?.to_digit(16)?;
            Some((address << 4) | u64::from(digit))
        });
    let Some(address) = address else {
        return false;
    };
    let mut device = BLUETOOTH_DEVICE_INFO {
        dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        Address: BLUETOOTH_ADDRESS {
            Anonymous: BLUETOOTH_ADDRESS_0 { ullLong: address },
        },
        ..Default::default()
    };
    let status = unsafe { BluetoothGetDeviceInfo(null_mut(), &mut device) };
    status == ERROR_SUCCESS && device.fConnected == 0
}

const USBIP_UDE_SERVICE: &[u8] = b"usbip2_ude\0";

fn is_virtual_ancestor(
    instance: &str,
    service: impl FnOnce() -> io::Result<[u8; USBIP_UDE_SERVICE.len() * 2]>,
) -> bool {
    instance.contains("USBIP")
        || instance.starts_with("ROOT\\VIGEM")
        // USBip-win2 的主控节点可用 ROOT\USB\编号 枚举，服务名仍为 usbip2_ude。
        || (instance.starts_with("ROOT\\USB\\")
            && service().is_ok_and(|name| {
                name.as_chunks::<2>()
                    .0
                    .iter()
                    .zip(USBIP_UDE_SERVICE)
                    .all(|(&[low, high], expected)| high == 0 && low.eq_ignore_ascii_case(expected))
            }))
}

fn bluetooth_node(id: &str) -> bool {
    id.starts_with("BTHENUM\\") || id.starts_with("BTHLEDEVICE\\")
}

/// SDL 路径必须解析到有实体 USB 或蓝牙祖先的节点，USB/IP 输出不进入输入候选。
pub(crate) fn physical_interface(path: &str) -> Interface {
    let resolved;
    let path = if let Some(slot) = path.strip_prefix("XInput#") {
        let Some(path) = slot
            .parse::<u8>()
            .ok()
            .filter(|&slot| slot < 4)
            .and_then(xinput_path)
        else {
            return Interface::Pending;
        };
        resolved = path;
        resolved.as_str()
    } else {
        path
    };
    let Some((node, arrival)) = interface_node(path) else {
        return Interface::Unknown;
    };
    classify_interface(path, node, arrival)
}

fn interface_node(path: &str) -> Option<(u32, u64)> {
    let instance = interface_instance(path).ok()?;
    let mut node = 0;
    if unsafe { CM_Locate_DevNodeW(&mut node, wide(&instance).as_ptr(), 0) } != CR_SUCCESS {
        return None;
    }
    let arrival = device_property(node, &DEVPKEY_Device_LastArrivalDate, DEVPROP_TYPE_FILETIME)
        .map(u64::from_le_bytes)
        .unwrap_or(0);
    Some((node, arrival))
}

fn classify_interface(path: &str, mut node: u32, arrival: u64) -> Interface {
    let mut hardware_bus = false;
    let mut bluetooth = false;
    let mut usb_device_node = None;
    let mut name = None;
    loop {
        let Ok(id) = device_instance_id(node) else {
            return Interface::Unknown;
        };
        let id = id.to_ascii_uppercase();
        if is_virtual_ancestor(&id, || {
            device_property(node, &DEVPKEY_Device_Service, DEVPROP_TYPE_STRING)
        }) {
            return Interface::Virtual;
        }
        hardware_bus |= id.starts_with("USB\\ROOT_HUB");
        // 蓝牙只取外设名称，不能沿父链取到适配器。复合 USB 则取实体的产品名。
        if bluetooth_node(&id) {
            bluetooth = true;
            name = name.or_else(|| device_name(node, &DEVPKEY_Device_FriendlyName));
        } else if !bluetooth
            && id.starts_with("USB\\VID_")
            && !id.contains("&MI_")
            && !id.contains("&IG_")
        {
            usb_device_node.get_or_insert(node);
        }
        if hardware_bus && id.starts_with("PCI\\") {
            return Interface::Physical {
                id: path.to_owned(),
                name: name.or_else(|| {
                    device_name(usb_device_node?, &DEVPKEY_Device_BusReportedDeviceDesc)
                }),
                arrival,
                wireless: bluetooth,
            };
        }
        let mut parent = 0;
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
            return if bluetooth {
                Interface::Physical {
                    id: path.to_owned(),
                    name,
                    arrival,
                    wireless: true,
                }
            } else {
                Interface::Unknown
            };
        }
        node = parent;
    }
}

// USBip-win2 的 include/usbip/vhci.h：四字节头，随后是按四字节对齐的
// imported_device_location（1100 字节）和 imported_device_properties（32 字节）。
const IMPORT_SIZE: usize = 1100 + 32;

fn imported_port(records: &[u8], service: &str, bus: &str) -> Option<u32> {
    let field = |bytes: &[u8], value: &str| {
        bytes
            .strip_prefix(value.as_bytes())
            .is_some_and(|tail| tail.first() == Some(&0))
    };
    let record = records.as_chunks::<IMPORT_SIZE>().0.iter().find(|record| {
        field(&record[8..40], bus)
            && field(&record[40..72], service)
            && (field(&record[72..1097], "localhost") || field(&record[72..1097], "127.0.0.1"))
    })?;
    let port = i32::from_le_bytes(*record.first_chunk()?);
    (port > 0).then_some(port as u32)
}

/// USBip 主控最多有 255 个端口。每次挂接只打开一次主控，等待期间复用查询缓冲区。
pub(crate) fn wait_for_output(
    kind: UsbOutput,
    tcp_port: u16,
    bus: u32,
    cancelled: impl Fn() -> bool,
    ready: impl Fn(&str) -> bool,
) -> io::Result<bool> {
    const USBIP_VHCI: GUID = GUID::from_u128(0xb4030c06_dc5f_4fcc_87eb_e5515a0935c0);
    const GET_IMPORTED_DEVICES: u32 = 0x0022_e008;
    let controllers = interfaces(&USBIP_VHCI, None)?;
    let [path] = controllers.as_slice() else {
        return Err(io::ErrorKind::NotConnected.into());
    };
    let (controller, _) = interface_node(path).ok_or(io::ErrorKind::NotConnected)?;
    let handle = open_interface(path)?;
    let service = tcp_port.to_string();
    let bus = format!("{bus}-1");
    let size = (4 + IMPORT_SIZE as u32).to_le_bytes();
    let mut buffer = vec![0u8; 4 + 255 * IMPORT_SIZE];
    let interface = match kind {
        UsbOutput::Gamepad(OutputKind::Xbox360) => XUSB_INTERFACE,
        UsbOutput::Gamepad(_) => HID_INTERFACE,
        // 只在系统键鼠类驱动发布接口后才允许提交首个按键。
        UsbOutput::Keyboard => GUID::from_u128(0x884b96c3_56ef_11d1_bc8c_00a0c91405dd),
        UsbOutput::Mouse => GUID::from_u128(0x378de44c_56ef_11d1_bc8c_00a0c91405dd),
    };
    let (vendor, product) = kind.usb_id();
    let identity = format!("VID_{vendor:04X}&PID_{product:04X}");
    fs_kit::wait::wait_for(Duration::from_secs(10), Duration::from_millis(20), || {
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut length = 0;
        // 同步查询，句柄和输入输出缓冲区在调用返回前均有效。
        if unsafe {
            DeviceIoControl(
                handle.as_raw_handle(),
                GET_IMPORTED_DEVICES,
                size.as_ptr().cast(),
                size.len() as u32,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut length,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let records = buffer
            .get(4..length as usize)
            .filter(|records| records.len().is_multiple_of(IMPORT_SIZE))
            .ok_or_else(|| io::Error::other(Error::InvalidProperty))?;
        let Some(port) = imported_port(records, &service, &bus) else {
            return Ok(None);
        };
        // 确认 HID/XUSB 接口确实位于本次导入的主控和端口上。
        for path in interfaces(&interface, None)? {
            let mut parent = 0;
            if path.to_ascii_uppercase().contains(&identity)
                && let Some((node, _)) = interface_node(&path)
                && let Ok(device) = usb_location(node)
                && device.port == port
                && let Some((hub, _)) = interface_node(&device.hub_path)
                && unsafe { CM_Get_Parent(&mut parent, hub, 0) } == CR_SUCCESS
                && parent == controller
                && ready(&path)
            {
                return Ok(Some(()));
            }
        }
        Ok(None)
    })
    .map(|output| output.is_some())
}

pub(crate) fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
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
    let instance = instance.as_ref().map_or(null(), Vec::as_ptr);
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

fn device_name(node: u32, key: &DEVPROPKEY) -> Option<String> {
    let mut bytes = [0; 512];
    let size = read_property(node, key, DEVPROP_TYPE_STRING, &mut bytes).ok()?;
    let (words, tail) = bytes[..size].as_chunks::<2>();
    if !tail.is_empty() {
        return None;
    }
    let wide: Vec<_> = words
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .take_while(|&ch| ch != 0)
        .collect();
    let name = String::from_utf16_lossy(&wide).trim().to_owned();
    (!name.is_empty()).then_some(name)
}

pub(crate) fn device_property<const N: usize>(
    node: u32,
    key: &DEVPROPKEY,
    expected_type: u32,
) -> io::Result<[u8; N]> {
    let mut value = [0; N];
    if read_property(node, key, expected_type, &mut value)? != N {
        return Err(io::Error::other(Error::InvalidProperty));
    }
    Ok(value)
}

fn read_property(
    node: u32,
    key: &DEVPROPKEY,
    expected_type: u32,
    value: &mut [u8],
) -> io::Result<usize> {
    let mut size = value.len() as u32;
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
    if property_type != expected_type {
        return Err(io::Error::other(Error::InvalidProperty));
    }
    Ok(size as usize)
}

pub(crate) fn check_config(status: u32) -> io::Result<()> {
    if status == CR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(
            unsafe { CM_MapCrToWin32Err(status, 31) } as i32,
        ))
    }
}

/// SDL 的槽位会复用。只接受驱动报告与 SDL 槽位唯一对应的 XUSB 接口。
fn xinput_path(slot: u8) -> Option<String> {
    let mut matching = interfaces(&XUSB_INTERFACE, None)
        .ok()?
        .into_iter()
        .filter(|path| xusb_slot(path) == Some(slot));
    let path = matching.next()?;
    matching.next().is_none().then_some(path)
}

fn open_interface(path: &str) -> io::Result<OwnedHandle> {
    let path = wide(path);
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

pub(crate) fn xusb_slot(path: &str) -> Option<u8> {
    // xusb22 的 IOCTL_XUSB_GET_LED_STATE 只读取玩家编号，不接管输入或反馈。
    const GET_LED_STATE: u32 = 0x8000_e008;
    let handle = open_interface(path).ok()?;
    let request = [1_u8, 1, 0];
    let mut response = [0_u8; 3];
    let mut length = 0;
    let success = unsafe {
        DeviceIoControl(
            handle.as_raw_handle(),
            GET_LED_STATE,
            request.as_ptr().cast(),
            request.len() as u32,
            response.as_mut_ptr().cast(),
            response.len() as u32,
            &mut length,
            null_mut(),
        )
    };
    if success == 0 || length as usize != response.len() {
        return None;
    }
    xusb_slot_from_led(response)
}

fn xusb_slot_from_led(response: [u8; 3]) -> Option<u8> {
    match response {
        [3, 1, led @ 6..=9] => Some(led - 6),
        _ => None,
    }
}

fn device_class(node: u32) -> io::Result<u128> {
    let mut bytes = device_property::<16>(node, &DEVPKEY_Device_ClassGuid, DEVPROP_TYPE_GUID)?;
    // GUID 的前三段按小端存储，其余八字节保持原序。
    bytes[..4].reverse();
    bytes[4..6].reverse();
    bytes[6..8].reverse();
    Ok(u128::from_be_bytes(bytes))
}

pub(crate) struct UsbDevice {
    pub node: u32,
    pub hub_path: String,
    pub port: u32,
}

pub(crate) fn usb_device(instance_id: &str) -> io::Result<UsbDevice> {
    let instance = wide(instance_id);
    let mut node = 0;
    check_config(unsafe { CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) })?;
    if !matches!(device_class(node)?, HID_CLASS | XUSB_CLASS) {
        return Err(io::Error::other(Error::UnsupportedDevice));
    }
    usb_location(node)
}

// 只读的端口定位也用于键鼠。隔离和重置设备仍由 usb_device 严格检查设备类。
fn usb_location(mut node: u32) -> io::Result<UsbDevice> {
    loop {
        let mut parent = 0;
        check_config(unsafe { CM_Get_Parent(&mut parent, node, 0) })?;
        let parent_id = device_instance_id(parent)?;
        // 不允许把蓝牙适配器当作手柄的 USB 端口暂停或重置。
        if bluetooth_node(&parent_id.to_ascii_uppercase()) {
            return Err(io::Error::other(Error::UnsupportedDevice));
        }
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
                return Err(io::Error::other(Error::InvalidUsbPort));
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

pub(crate) fn device_instances(instance_id: &str) -> io::Result<Vec<String>> {
    Ok(isolation_instances(instance_id)?.all)
}

pub(crate) fn xusb_started(instance_id: &str, path: &str) -> bool {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::DN_STARTED;
    use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_DevNodeStatus;

    let mut node = 0;
    let located = unsafe { CM_Locate_DevNodeW(&mut node, wide(instance_id).as_ptr(), 0) };
    located == CR_SUCCESS
        && device_class(node).is_ok_and(|class| class == XUSB_CLASS)
        && device_property(node, &DEVPKEY_Device_DevNodeStatus, DEVPROP_TYPE_UINT32)
            .is_ok_and(|status| u32::from_le_bytes(status) & DN_STARTED != 0)
        && interfaces(&XUSB_INTERFACE, Some(instance_id))
            .is_ok_and(|paths| paths.iter().any(|item| same_path(item, path)))
}

#[derive(Default)]
pub(crate) struct IsolationInstances {
    pub(crate) all: Vec<String>,
    pub(crate) hid: Vec<String>,
}

/// 蓝牙从所选的经典或低功耗 HID 服务收集父子实例，USB 从复合设备收集具有隔离驱动的实例。
pub(crate) fn isolation_instances(instance_id: &str) -> io::Result<IsolationInstances> {
    let instance = wide(instance_id);
    let mut node = 0;
    check_config(unsafe { CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) })?;
    if !matches!(device_class(node)?, HID_CLASS | XUSB_CLASS) {
        return Err(io::Error::other(Error::UnsupportedDevice));
    }
    let mut parent = 0;
    check_config(unsafe { CM_Get_Parent(&mut parent, node, 0) })?;
    if bluetooth_node(&device_instance_id(parent)?.to_ascii_uppercase()) {
        controller_instances(parent)
    } else {
        controller_instances(usb_device(instance_id)?.node)
    }
}

fn controller_instances(root: u32) -> io::Result<IsolationInstances> {
    let mut instances = IsolationInstances::default();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        // 对应 HidHide 客户端的 HID 子设备与 XUSB 实例；复合父设备及音频不隐藏。
        let class = device_class(node)?;
        if matches!(class, HID_CLASS | XUSB_CLASS) {
            let id = device_instance_id(node)?;
            if class == HID_CLASS {
                instances.hid.push(id.clone());
            }
            instances.all.push(id);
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

#[cfg(test)]
#[path = "../tests/src/discovery_test.rs"]
mod tests;
