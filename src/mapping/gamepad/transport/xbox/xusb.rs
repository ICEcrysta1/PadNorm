//! XUSB 识别与实体读写共用的 Windows 接口句柄。

use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
    System::IO::DeviceIoControl,
};

// xusb22 的接口及 IOCTL 定义参见 nefarius/XInputHooker/XInputHooker/XUSB.h。
const GET_INFORMATION: u32 = 0x8000_6000;
const GET_CAPABILITIES: u32 = 0x8000_e004;

pub(super) const REQUEST: [u8; 3] = [0x01, 0x01, 0x00];

pub(in crate::mapping::gamepad) struct Handle(OwnedHandle);

impl Handle {
    pub(in crate::mapping::gamepad) fn matches(
        &self,
        vendor_id: u16,
        product_id: u16,
    ) -> io::Result<bool> {
        let mut information = [0u8; 12];
        let length = self.ioctl(GET_INFORMATION, &[], &mut information)?;
        if length != information.len() {
            return Ok(false);
        }
        if u16::from_le_bytes([information[8], information[9]]) != vendor_id
            || u16::from_le_bytes([information[10], information[11]]) != product_id
        {
            return Ok(false);
        }
        let mut capabilities = [0u8; 24];
        let length = self.ioctl(GET_CAPABILITIES, &REQUEST, &mut capabilities)?;
        Ok(length == capabilities.len() && capabilities[3] == 1)
    }

    pub(in crate::mapping::gamepad) fn open(path: &str) -> io::Result<Self> {
        let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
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
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
    }

    pub(super) fn ioctl(&self, code: u32, input: &[u8], output: &mut [u8]) -> io::Result<usize> {
        let mut returned = 0;
        let success = unsafe {
            DeviceIoControl(
                self.0.as_raw_handle(),
                code,
                if input.is_empty() {
                    null()
                } else {
                    input.as_ptr().cast()
                },
                input.len() as u32,
                if output.is_empty() {
                    null_mut()
                } else {
                    output.as_mut_ptr().cast()
                },
                output.len() as u32,
                &mut returned,
                null_mut(),
            )
        };
        if success == 0 {
            return Err(io::Error::last_os_error());
        }
        if returned as usize > output.len() {
            return Err(io::Error::other(i18n!(err_device_xusb_buffer)));
        }
        Ok(returned as usize)
    }
}
