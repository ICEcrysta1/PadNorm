//! 复用 VIIPER 的 Xbox 360 状态接口，向所选实体转发双电机反馈。

use std::{
    collections::BTreeMap,
    io,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

use super::InputReport;
use crate::mapping::gamepad::outputs::viiper::UsbIpServer;

type Create = unsafe extern "C" fn(usize, *mut usize, u32, u8, u16, u16, u8) -> u8;
type Submit = unsafe extern "C" fn(usize, DeviceState) -> u8;
type RemoveDevice = unsafe extern "C" fn(usize) -> u8;
type RumbleCallback = unsafe extern "C" fn(usize, u8, u8);
type SetRumble = unsafe extern "C" fn(usize, Option<RumbleCallback>) -> u8;

/// ABI 布局对应 third_party/viiper/libVIIPER.h 的 Xbox360DeviceState。
#[repr(C)]
struct DeviceState {
    buttons: u32,
    left_trigger: u8,
    right_trigger: u8,
    lx: i16,
    ly: i16,
    rx: i16,
    ry: i16,
    reserved: [u8; 6],
}

// VIIPER 的反馈 ABI 只有设备句柄，没有 userdata。
type Rumble = Box<dyn Fn(u8, u8) -> io::Result<()> + Send>;
static RUMBLE_TARGETS: Mutex<BTreeMap<usize, Rumble>> = Mutex::new(BTreeMap::new());

pub(crate) struct NativeDevice {
    server: UsbIpServer,
    device: usize,
    submit: Submit,
    remove_device: RemoveDevice,
}

impl NativeDevice {
    pub fn open(path: &Path, port: u16) -> io::Result<Self> {
        // 只确认输出完成 XInput 枚举；实体输入仍由所选 XUSB 路径读取。
        let xinput = unsafe {
            libloading::os::windows::Library::load_with_flags("xinput1_4.dll", 0x0000_0800)
        }
        .map_err(io::Error::other)?;
        type Capabilities = unsafe extern "system" fn(u32, u32, *mut [u32; 5]) -> u32;
        let capabilities: Capabilities = unsafe {
            *xinput
                .get(b"XInputGetCapabilities\0")
                .map_err(io::Error::other)?
        };
        let available = (0..4)
            .find(|&slot| unsafe { capabilities(slot, 0, &mut [0; 5]) } == 1167)
            .ok_or_else(|| io::Error::other(i18n!(err_device_xinput_slots)))?;
        let server = UsbIpServer::load(path)?;
        let library = &server.library;
        let create: Create = unsafe {
            *library
                .get(b"CreateXbox360Device\0")
                .map_err(io::Error::other)?
        };
        let set_rumble: SetRumble = unsafe {
            *library
                .get(b"SetXbox360RumbleCallback\0")
                .map_err(io::Error::other)?
        };
        let mut device = Self {
            submit: unsafe {
                *library
                    .get(b"SetXbox360DeviceState\0")
                    .map_err(io::Error::other)?
            },
            remove_device: unsafe {
                *library
                    .get(b"RemoveXbox360Device\0")
                    .map_err(io::Error::other)?
            },
            server,
            device: 0,
        };
        device.server.start(port)?;
        // 输出始终使用虚拟 Xbox 360 的 VID/PID。
        if unsafe {
            create(
                device.server.handle,
                &mut device.device,
                device.server.bus,
                1,
                0x045e,
                0x028e,
                1,
            )
        } == 0
        {
            return Err(io::Error::other(i18n!(err_device_xbox_attach)));
        }
        if unsafe { set_rumble(device.device, Some(rumble)) } == 0 {
            return Err(io::Error::other(i18n!(err_device_xbox_feedback)));
        }
        device.submit(&InputReport::default())?;
        // 自动挂接返回时 Windows 仍可能在枚举；完成前不能恢复实体争用槽位。
        let deadline = Instant::now() + Duration::from_secs(10);
        while unsafe { capabilities(available, 0, &mut [0; 5]) } != 0 {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    i18n!(err_device_xinput_ready),
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(device)
    }

    pub fn bind_rumble(
        &self,
        feedback: impl Fn(u8, u8) -> io::Result<()> + Send + 'static,
    ) -> io::Result<()> {
        RUMBLE_TARGETS
            .lock()
            .map_err(|_| io::Error::other(i18n!(err_device_xbox_feedback_lock)))?
            .insert(self.device, Box::new(feedback));
        Ok(())
    }

    pub fn submit(&self, input: &InputReport) -> io::Result<()> {
        let state = DeviceState {
            buttons: u32::from(input.buttons),
            left_trigger: input.left_trigger,
            right_trigger: input.right_trigger,
            lx: input.left_stick[0],
            ly: input.left_stick[1],
            rx: input.right_stick[0],
            ry: input.right_stick[1],
            reserved: [0; 6],
        };
        if unsafe { (self.submit)(self.device, state) } == 0 {
            return Err(io::Error::other(i18n!(err_device_xbox_submit)));
        }
        Ok(())
    }
}

impl Drop for NativeDevice {
    fn drop(&mut self) {
        if self.device != 0 {
            // 回调在同一把锁内完成 I/O；移除目标时已等待在途反馈，之后不会再访问实体。
            if let Ok(mut targets) = RUMBLE_TARGETS.lock() {
                targets.remove(&self.device);
            }
            unsafe {
                (self.remove_device)(self.device);
            }
        }
    }
}

unsafe extern "C" fn rumble(handle: usize, left: u8, right: u8) {
    // Rust panic 不跨越 Go/C 的回调边界。
    let _ = std::panic::catch_unwind(|| {
        let Ok(targets) = RUMBLE_TARGETS.lock() else {
            return;
        };
        if let Some(feedback) = targets.get(&handle)
            && let Err(error) = feedback(left, right)
        {
            eprintln!("{}", i18n!(err_device_xbox_rumble, error = error));
        }
    });
}

const _: () = assert!(std::mem::size_of::<DeviceState>() == 20);
