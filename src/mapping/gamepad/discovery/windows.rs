//! Windows 接口枚举、设备树身份与到达时间查询。

use std::{io, ptr::null};
use windows_sys::Win32::Devices::{
    DeviceAndDriverInstallation::{
        CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_DevNode_PropertyW, CM_Get_Device_ID_Size,
        CM_Get_Device_IDW, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW,
        CM_Locate_DevNodeW, CM_MapCrToWin32Err, CR_BUFFER_SMALL, CR_SUCCESS,
    },
    Properties::{DEVPKEY_Device_LastArrivalDate, DEVPROP_TYPE_FILETIME},
};

/// HID/XUSB 接口路径转换为统一大写的实例 ID；蓝牙内嵌服务 GUID 保留，只剥离末尾接口 GUID。
pub(crate) fn interface_instance(path: &str) -> io::Result<String> {
    path.strip_prefix(r"\\?\")
        .and_then(|path| path.rsplit_once("#{"))
        .map(|(instance, _)| instance.replace('#', "\\").to_ascii_uppercase())
        .ok_or_else(|| io::Error::other(i18n!(err_device_hid_path)))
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
        return Err(io::Error::other(i18n!(err_device_property)));
    }
    Ok(value)
}

/// 同一路径再次到达也属于新连接，避免快速拔插落在两次发现之间而漏掉自动恢复。
pub(crate) fn device_arrival(id: &str) -> io::Result<u64> {
    let instance = wide(&interface_instance(id)?);
    let mut node = 0;
    check_config(unsafe { CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) })?;
    device_property(node, &DEVPKEY_Device_LastArrivalDate, DEVPROP_TYPE_FILETIME)
        .map(u64::from_le_bytes)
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

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/discovery/windows_test.rs"]
mod tests;
