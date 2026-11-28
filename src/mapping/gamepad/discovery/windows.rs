//! Windows 实例定位、设备树属性和 USB 集线器接口查询。

use crate::mapping::gamepad::DeviceError;
use std::io;
use std::ptr::null;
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
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CR_BUFFER_SMALL;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CR_NO_SUCH_DEVNODE;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::CR_SUCCESS;
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_Address;
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_ClassGuid;
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_LastArrivalDate;
use windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_FILETIME;
use windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_GUID;
use windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_UINT32;

use windows_sys::Win32::Devices::Usb::GUID_DEVINTERFACE_USB_HUB;
use windows_sys::core::GUID;

const HID_CLASS: u128 = 0x745a17a0_74d3_11d0_b6fe_00a0c90f57da;
const XUSB_CLASS: u128 = 0xd61ca365_5af4_4486_998b_9db4734c6ca3;

/// HID/XUSB 接口路径转换为统一大写的实例 ID；蓝牙内嵌服务 GUID 保留，只剥离末尾接口 GUID。
pub(crate) fn interface_instance(path: &str) -> io::Result<String> {
    path.strip_prefix(r"\\?\")
        .and_then(|path| path.rsplit_once("#{"))
        .map(|(instance, _)| instance.replace('#', "\\").to_ascii_uppercase())
        .ok_or_else(|| io::Error::other(DeviceError::HidPath))
}

/// 只将 Windows 确认已移除的 HID 实例视为断开。
pub(in crate::mapping::gamepad) fn interface_missing(path: &str) -> bool {
    interface_instance(path).is_ok_and(|instance| {
        let mut node = 0;
        unsafe {
            CM_Locate_DevNodeW(
                &mut node,
                wide(&instance).as_ptr(),
                CM_LOCATE_DEVNODE_NORMAL,
            ) == CR_NO_SUCH_DEVNODE
        }
    })
}

pub(in crate::mapping::gamepad) enum Interface {
    Physical(u64),
    Virtual,
    Unknown,
}

/// SDL 路径必须解析到有实体 USB 或蓝牙祖先的节点，USB/IP 输出不进入输入候选。
pub(in crate::mapping::gamepad) fn physical_interface(path: &str) -> Interface {
    let Ok(instance) = interface_instance(path) else {
        return Interface::Unknown;
    };
    let mut node = 0;
    if unsafe { CM_Locate_DevNodeW(&mut node, wide(&instance).as_ptr(), 0) } != CR_SUCCESS {
        return Interface::Unknown;
    }
    let arrival = device_property(node, &DEVPKEY_Device_LastArrivalDate, DEVPROP_TYPE_FILETIME)
        .map(u64::from_le_bytes)
        .unwrap_or(0);
    let mut hardware_bus = false;
    let mut bluetooth = false;
    loop {
        let Ok(id) = device_instance_id(node) else {
            return Interface::Unknown;
        };
        let id = id.to_ascii_uppercase();
        if id.contains("USBIP") || id.starts_with("ROOT\\VIGEM") {
            return Interface::Virtual;
        }
        hardware_bus |= id.starts_with("USB\\ROOT_HUB");
        bluetooth |= id.starts_with("BTHENUM\\") || id.starts_with("BTHLEDEVICE\\");
        if hardware_bus && id.starts_with("PCI\\") {
            return Interface::Physical(arrival);
        }
        let mut parent = 0;
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
            return if bluetooth {
                Interface::Physical(arrival)
            } else {
                Interface::Unknown
            };
        }
        node = parent;
    }
}

pub(in crate::mapping::gamepad) fn wide(value: &str) -> Vec<u16> {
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

pub(in crate::mapping::gamepad) fn device_property<const N: usize>(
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
        return Err(io::Error::other(DeviceError::Property));
    }
    Ok(value)
}

pub(in crate::mapping::gamepad) fn check_config(status: u32) -> io::Result<()> {
    if status == CR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(
            unsafe { CM_MapCrToWin32Err(status, 31) } as i32,
        ))
    }
}

// XUSB 接口只用作稳定身份，输入和反馈仍由对应的 SDL 句柄提供。
pub(in crate::mapping::gamepad) fn xbox_device_path(path: &str) -> Option<String> {
    const XUSB: GUID = GUID::from_u128(0xec87f1e3_c13b_4100_b5f7_8b84d54260cb);
    let instance = interface_instance(path).ok()?;
    let mut candidate = None;
    for id in device_instances(&instance).ok()? {
        for interface in interfaces(&XUSB, Some(&id)).ok()? {
            if candidate.replace(interface).is_some() {
                return None;
            }
        }
    }
    Some(candidate.unwrap_or_else(|| path.to_owned()))
}

fn device_class(node: u32) -> io::Result<u128> {
    let mut bytes = device_property::<16>(node, &DEVPKEY_Device_ClassGuid, DEVPROP_TYPE_GUID)?;
    // GUID 的前三段按小端存储，其余八字节保持原序。
    bytes[..4].reverse();
    bytes[4..6].reverse();
    bytes[6..8].reverse();
    Ok(u128::from_be_bytes(bytes))
}

pub(in crate::mapping::gamepad) struct UsbDevice {
    pub node: u32,
    pub hub_path: String,
    pub port: u32,
}

pub(in crate::mapping::gamepad) fn usb_device(instance_id: &str) -> io::Result<UsbDevice> {
    let instance = wide(instance_id);
    let mut node = 0;
    check_config(unsafe { CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) })?;
    if !matches!(device_class(node)?, HID_CLASS | XUSB_CLASS) {
        return Err(io::Error::other(DeviceError::InstanceKind));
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
                return Err(io::Error::other(DeviceError::UsbPort));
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
pub(in crate::mapping::gamepad) fn device_instances(instance_id: &str) -> io::Result<Vec<String>> {
    let instance = wide(instance_id);
    let mut node = 0;
    check_config(unsafe { CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) })?;
    if !matches!(device_class(node)?, HID_CLASS | XUSB_CLASS) {
        return Err(io::Error::other(DeviceError::InstanceKind));
    }
    let mut parent = 0;
    check_config(unsafe { CM_Get_Parent(&mut parent, node, 0) })?;
    if device_instance_id(parent)?
        .to_ascii_uppercase()
        .starts_with("BTHENUM\\")
    {
        controller_instances(parent)
    } else {
        controller_instances(usb_device(instance_id)?.node)
    }
}

fn controller_instances(root: u32) -> io::Result<Vec<String>> {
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

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/discovery/windows_test.rs"]
mod tests;
