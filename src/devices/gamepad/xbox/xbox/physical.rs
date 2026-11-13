//! 按 XUSB 接口读取所选实体，不依赖会重排的 XInput 用户槽位。

use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::Mutex,
    time::{Duration, Instant},
};

use windows_sys::{
    Win32::{
        Devices::DeviceAndDriverInstallation::{
            CM_Get_Parent, CM_Locate_DevNodeW, CM_MapCrToWin32Err, CR_SUCCESS,
        },
        Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::IO::DeviceIoControl,
    },
    core::GUID,
};

use super::InputReport;
use crate::devices::gamepad::{DeviceDefinition, hiding};

// xusb22 的接口及 IOCTL 定义参见 nefarius/XInputHooker/XInputHooker/XUSB.h。
const XUSB_INTERFACE: GUID = GUID::from_u128(0xec87f1e3_c13b_4100_b5f7_8b84d54260cb);
const GET_INFORMATION: u32 = 0x8000_6000;
const GET_CAPABILITIES: u32 = 0x8000_e004;
const GET_STATE: u32 = 0x8000_e00c;
const SET_STATE: u32 = 0x8000_a010;
const REQUEST: [u8; 3] = [0x01, 0x01, 0x00];

pub(super) struct PhysicalMetadata {
    model: &'static DeviceDefinition,
    pub path: String,
    pub instance_id: String,
}

pub(super) struct Physical {
    handle: OwnedHandle,
    motors: Mutex<[u8; 2]>,
}

pub(super) fn discover(model: &'static DeviceDefinition) -> io::Result<Vec<PhysicalMetadata>> {
    let paths = hiding::interfaces(&XUSB_INTERFACE, None)?;
    let mut devices = Vec::new();
    for path in paths {
        let Some(instance_id) = path
            .strip_prefix(r"\\?\")
            .and_then(|path| path.split("#{").next())
        else {
            return Err(io::Error::other(i18n!(err_device_xusb_path)));
        };
        let instance_id = instance_id.replace('#', "\\").to_ascii_uppercase();
        match physical_usb(&instance_id) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(error) if unavailable(&error) => continue,
            Err(error) => return Err(error),
        }
        let device = match Physical::open(&path) {
            Ok(device) => device,
            // 热拔出与其它程序独占时暂不发布，下一轮发现会重试。
            Err(error) if unavailable(&error) => continue,
            Err(error) => return Err(error),
        };
        match device.matches_model(model) {
            Ok(true) => devices.push(PhysicalMetadata {
                model,
                path,
                instance_id,
            }),
            Ok(false) => {}
            // 其它 XUSB 协议不支持本型号请求；不影响已支持设备的发现。
            Err(error)
                if unavailable(&error)
                    || matches!(error.raw_os_error(), Some(1 | 50 | 87 | 122)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(devices)
}

impl PhysicalMetadata {
    pub fn acquire(&self) -> io::Result<Physical> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            // 设备重新启用时，接口出现和首份可读状态可能不在同一时刻。
            let opened = (|| {
                let device = Physical::open(&self.path)?;
                if !device.matches_model(self.model)? {
                    return Err(io::Error::other(i18n!(
                        err_device_xusb_model,
                        self.model.name
                    )));
                }
                device.read()?;
                Ok(device)
            })();
            match opened {
                Ok(device) => return Ok(device),
                Err(error)
                    if Instant::now() < deadline
                        && matches!(error.raw_os_error(), Some(2 | 3 | 32 | 433 | 1167 | 1168)) =>
                {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(error),
            }
        }
    }
}

impl Physical {
    fn open(path: &str) -> io::Result<Self> {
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
        Ok(Self {
            handle: unsafe { OwnedHandle::from_raw_handle(handle) },
            motors: Mutex::new([0; 2]),
        })
    }

    fn matches_model(&self, model: &DeviceDefinition) -> io::Result<bool> {
        let mut information = [0u8; 12];
        let length = self.ioctl(GET_INFORMATION, &[], &mut information)?;
        if length != information.len() {
            return Ok(false);
        }
        if u16::from_le_bytes([information[8], information[9]]) != model.vendor_id
            || u16::from_le_bytes([information[10], information[11]]) != model.product_id
        {
            return Ok(false);
        }
        let mut capabilities = [0u8; 24];
        let length = self.ioctl(GET_CAPABILITIES, &REQUEST, &mut capabilities)?;
        Ok(length == capabilities.len() && capabilities[3] == 1)
    }

    pub fn read(&self) -> io::Result<Option<InputReport>> {
        let mut state = [0u8; 29];
        let length = self.ioctl(GET_STATE, &REQUEST, &mut state)?;
        decode(&state[..length])
    }

    pub fn rumble(&self, left: u8, right: u8) -> io::Result<()> {
        let mut motors = self
            .motors
            .lock()
            .map_err(|_| io::Error::other(i18n!(err_device_xbox_motor_lock)))?;
        // xusb22 的五字节 SET_STATE：设备索引、LED、双电机、子命令2。
        self.ioctl(SET_STATE, &[0, 0, left, right, 2], &mut [])?;
        *motors = [left, right];
        Ok(())
    }

    fn ioctl(&self, code: u32, input: &[u8], output: &mut [u8]) -> io::Result<usize> {
        let mut returned = 0;
        let success = unsafe {
            DeviceIoControl(
                self.handle.as_raw_handle(),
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

impl Drop for Physical {
    fn drop(&mut self) {
        // 仅释放本句柄实际启动的震动；发现阶段的临时句柄不能干扰正在运行的电机。
        if self.motors.get_mut().is_ok_and(|motors| *motors != [0; 2]) {
            let _ = self.rumble(0, 0);
        }
    }
}

fn decode(state: &[u8]) -> io::Result<Option<InputReport>> {
    if state.len() != 29 {
        return Err(io::Error::other(i18n!(err_device_xbox_state_length)));
    }
    if state[2] == 0 {
        return Err(io::Error::from_raw_os_error(1167));
    }
    let buttons = u16::from_le_bytes([state[11], state[12]]);
    if state[9..11] == [0, 0] {
        // Game Bar 接管输入时长度标记为零，Guide 位仍更新；释放普通输入并继续转发 Home。
        return Ok(Some(InputReport {
            buttons: buttons & 0x0400,
            ..InputReport::default()
        }));
    }
    if state[9..11] != [0, 20] {
        // 非普通按键报告不提供本层所需的状态，等待后续输入而不终止设备会话。
        return Ok(None);
    }
    let signed = |offset| i16::from_le_bytes([state[offset], state[offset + 1]]);
    Ok(Some(InputReport {
        buttons,
        left_trigger: state[13],
        right_trigger: state[14],
        left_stick: [signed(15), signed(17)],
        right_stick: [signed(19), signed(21)],
    }))
}

/// 真实 USB 根集线器必须归属于 PCI 主控制器；软件总线与 USB/IP 不满足此关系。
fn physical_usb(instance_id: &str) -> io::Result<bool> {
    let instance: Vec<u16> = instance_id.encode_utf16().chain(Some(0)).collect();
    let mut node = 0;
    check(unsafe { CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) })?;
    let mut root_hub = false;
    loop {
        let id = hiding::device_instance_id(node)?.to_ascii_uppercase();
        if id.contains("USBIP") {
            return Ok(false);
        }
        root_hub |= id.starts_with("USB\\ROOT_HUB");
        if id.starts_with("PCI\\") {
            return Ok(root_hub);
        }
        let mut parent = 0;
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
            return Ok(false);
        }
        node = parent;
    }
}

fn check(status: u32) -> io::Result<()> {
    if status == CR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(
            unsafe { CM_MapCrToWin32Err(status, 31) } as i32,
        ))
    }
}

fn unavailable(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(2 | 3 | 5 | 6 | 32 | 433 | 1167))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xusb_packet_preserves_signed_sticks_separate_triggers_and_guide() {
        let mut bytes = [0u8; 29];
        bytes[2] = 1;
        bytes[10] = 20;
        bytes[11..13].copy_from_slice(&0x1401u16.to_le_bytes());
        bytes[13..15].copy_from_slice(&[31, 219]);
        for (offset, value) in [(15, i16::MIN), (17, i16::MAX), (19, -1234), (21, 2345)] {
            bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        let report = decode(&bytes).unwrap().unwrap();
        assert_eq!(report.buttons, 0x1401);
        assert_eq!([report.left_trigger, report.right_trigger], [31, 219]);
        assert_eq!(report.left_stick, [i16::MIN, i16::MAX]);
        assert_eq!(report.right_stick, [-1234, 2345]);
        bytes[2] = 0;
        assert_eq!(decode(&bytes).unwrap_err().raw_os_error(), Some(1167));
    }

    #[test]
    fn game_bar_suppressed_input_releases_controls_but_keeps_guide_edges() {
        // 实机捕获：长度标记归零后，包序号停止变化，但 Guide 仍报告每次按下和松开。
        let mut bytes = [0u8; 29];
        bytes[..9].copy_from_slice(&[3, 1, 1, 0, 255, 212, 19, 0, 0]);
        bytes[10] = 20;
        bytes[11] = 0x10;
        assert_eq!(decode(&bytes).unwrap().unwrap().buttons, 0x0010);

        bytes[10] = 0;
        for buttons in [0u16, 0x0400, 0, 0x0400, 0, 0xffff] {
            bytes[11..13].copy_from_slice(&buttons.to_le_bytes());
            bytes[13..23].fill(0xff);
            assert_eq!(
                decode(&bytes).unwrap().unwrap(),
                InputReport {
                    buttons: buttons & 0x0400,
                    ..InputReport::default()
                }
            );
        }
        bytes[10] = 20;
        bytes[11..23].fill(0);
        assert_eq!(decode(&bytes).unwrap().unwrap(), InputReport::default());
        for header in [[1, 20], [0, 3]] {
            bytes[9..11].copy_from_slice(&header);
            assert_eq!(decode(&bytes).unwrap(), None);
        }
        assert!(decode(&bytes[..28]).is_err());
        bytes[2] = 0;
        assert_eq!(decode(&bytes).unwrap_err().raw_os_error(), Some(1167));
    }
}
