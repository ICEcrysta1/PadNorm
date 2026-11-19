//! 读取所选 XUSB 实体的状态并提交反馈，不使用全局 XInput 槽位。

use std::{
    io,
    sync::Mutex,
    time::{Duration, Instant},
};

use super::{
    InputReport,
    xusb::{Handle, REQUEST},
};

use crate::mapping::gamepad::device::models::DeviceDefinition;

const GET_STATE: u32 = 0x8000_e00c;
const SET_STATE: u32 = 0x8000_a010;

pub(crate) struct Physical {
    handle: Handle,
    motors: Mutex<[u8; 2]>,
}

impl Physical {
    pub(in crate::mapping::gamepad) fn open(
        path: &str,
        model: &DeviceDefinition,
    ) -> io::Result<Self> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            // 设备重新启用时，接口出现和首份可读状态可能不在同一时刻。
            let opened = (|| {
                let handle = Handle::open(path)?;
                if !handle.matches(model.vendor_id, model.product_id)? {
                    return Err(io::Error::other(i18n!(err_device_xusb_model, model.name)));
                }
                let physical = Self::new(handle);
                physical.read()?;
                Ok(physical)
            })();
            match opened {
                Ok(physical) => return Ok(physical),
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

    fn new(handle: Handle) -> Self {
        Self {
            handle,
            motors: Mutex::new([0; 2]),
        }
    }

    pub(in crate::mapping::gamepad) fn poll(
        &self,
        next_poll: &mut Instant,
    ) -> io::Result<Option<InputReport>> {
        // XUSB 返回当前状态；持续轮询也推进保持键的连发。
        std::thread::sleep(next_poll.saturating_duration_since(Instant::now()));
        let report = self.read();
        *next_poll = Instant::now() + Duration::from_millis(1);
        report
    }

    fn read(&self) -> io::Result<Option<InputReport>> {
        let mut state = [0u8; 29];
        let length = self.handle.ioctl(GET_STATE, &REQUEST, &mut state)?;
        decode(&state[..length])
    }

    pub fn rumble(&self, left: u8, right: u8) -> io::Result<()> {
        let mut motors = self
            .motors
            .lock()
            .map_err(|_| io::Error::other(i18n!(err_device_xbox_motor_lock)))?;
        // xusb22 的五字节 SET_STATE：设备索引、LED、双电机、子命令2。
        self.handle
            .ioctl(SET_STATE, &[0, 0, left, right, 2], &mut [])?;
        *motors = [left, right];
        Ok(())
    }
}

impl Drop for Physical {
    fn drop(&mut self) {
        // 仅释放本句柄实际启动的震动。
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

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/transport/xbox/physical_test.rs"]
mod tests;
