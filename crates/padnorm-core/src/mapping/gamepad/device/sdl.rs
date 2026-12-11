//! SDL 生命周期、热插拔和有序的实体控件事件。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::ffi::CStr;
use std::ffi::c_char;
use std::ffi::c_void;
use std::io;
use std::mem::MaybeUninit;
use std::num::NonZeroU32;
use std::path::Path;
use std::ptr::NonNull;
use std::ptr::null_mut;
use std::time::Duration;
use std::time::Instant;

use padnorm_platform::discovery as platform_discovery;
use sdl3_sys::events::*;
use sdl3_sys::gamepad::*;
use sdl3_sys::hints::*;
use sdl3_sys::init::*;
use sdl3_sys::joystick::*;
use sdl3_sys::power::*;
use sdl3_sys::sensor::*;

use super::Battery;
use super::models;
use super::models::DeviceDefinition;
use crate::mapping::gamepad::discovery::Connection;
use crate::mapping::gamepad::discovery::DeviceInfo;
use crate::mapping::gamepad::inputs::Sample;
use crate::mapping::gamepad::inputs::sdl as input;

macro_rules! sdl_api {
    ($api:ident { $($field:ident: $symbol:ident($($arg:ty),*) $(-> $result:ty)?;)* }) => {
        struct $api {
            _library: libloading::Library,
            $($field: unsafe extern "C" fn($($arg),*) $(-> $result)?,)*
        }

        impl $api {
            fn load(path: &Path) -> io::Result<Self> {
                let library = unsafe { libloading::Library::new(path) }.map_err(io::Error::other)?;
                Ok(Self {
                    $($field: *unsafe { library.get(concat!(stringify!($symbol), "\0").as_bytes()) }
                        .map_err(io::Error::other)?,)*
                    _library: library,
                })
            }
        }
    };
}
sdl_api! { Api {
    set_main_ready: SDL_SetMainReady();
    init: SDL_Init(SDL_InitFlags) -> bool;
    quit_subsystem: SDL_QuitSubSystem(SDL_InitFlags);
    quit: SDL_Quit();
    set_hint: SDL_SetHintWithPriority(*const c_char, *const c_char, SDL_HintPriority) -> bool;
    error: SDL_GetError() -> *const c_char;
    free: SDL_free(*mut c_void);
    pump_events: SDL_PumpEvents();
    peep_events: SDL_PeepEvents(*mut SDL_Event, i32, SDL_EventAction, u32, u32) -> i32;
    gamepads: SDL_GetGamepads(*mut i32) -> *mut SDL_JoystickID;
    open: SDL_OpenGamepad(SDL_JoystickID) -> *mut SDL_Gamepad;
    close: SDL_CloseGamepad(*mut SDL_Gamepad);
    path: SDL_GetGamepadPathForID(SDL_JoystickID) -> *const c_char;
    rumble: SDL_RumbleGamepad(*mut SDL_Gamepad, u16, u16, u32) -> bool;
    led: SDL_SetGamepadLED(*mut SDL_Gamepad, u8, u8, u8) -> bool;
    name: SDL_GetGamepadName(*mut SDL_Gamepad) -> *const c_char;
    kind: SDL_GetGamepadType(*mut SDL_Gamepad) -> SDL_GamepadType;
    connection: SDL_GetGamepadConnectionState(*mut SDL_Gamepad) -> SDL_JoystickConnectionState;
    power_info: SDL_GetGamepadPowerInfo(*mut SDL_Gamepad, *mut i32) -> SDL_PowerState;
    has_button: SDL_GamepadHasButton(*mut SDL_Gamepad, SDL_GamepadButton) -> bool;
    button: SDL_GetGamepadButton(*mut SDL_Gamepad, SDL_GamepadButton) -> bool;
    has_axis: SDL_GamepadHasAxis(*mut SDL_Gamepad, SDL_GamepadAxis) -> bool;
    axis: SDL_GetGamepadAxis(*mut SDL_Gamepad, SDL_GamepadAxis) -> i16;
    touchpads: SDL_GetNumGamepadTouchpads(*mut SDL_Gamepad) -> i32;
    fingers: SDL_GetNumGamepadTouchpadFingers(*mut SDL_Gamepad, i32) -> i32;
    finger: SDL_GetGamepadTouchpadFinger(*mut SDL_Gamepad, i32, i32, *mut bool, *mut f32, *mut f32, *mut f32) -> bool;
    has_sensor: SDL_GamepadHasSensor(*mut SDL_Gamepad, SDL_SensorType) -> bool;
    enable_sensor: SDL_SetGamepadSensorEnabled(*mut SDL_Gamepad, SDL_SensorType, bool) -> bool;
    sensor: SDL_GetGamepadSensorData(*mut SDL_Gamepad, SDL_SensorType, *mut f32, i32) -> bool;
} }

impl Api {
    fn error(&self) -> io::Error {
        // SDL_GetError 返回当前线程持有的非空 NUL 结尾字符串。
        io::Error::other(
            unsafe { CStr::from_ptr((self.error)()) }
                .to_string_lossy()
                .into_owned(),
        )
    }
}

pub(super) struct Sdl {
    api: Api,
    gamepads_open: bool,
    pads: BTreeMap<u32, Pad>,
    battery_changes: BTreeSet<u32>,
    // 打开失败的设备仍在 SDL 清单中。其它设备照常读入，热插拔时重新尝试。
    open_errors: BTreeMap<u32, String>,
    pending: BTreeSet<u32>,
    next_discovery_retry: Instant,
    // 清单或错误变化时递增，设备线程据此跳过无变化时的快照重建。
    revision: u64,
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/device/sdl_test.rs"]
mod tests;

impl Sdl {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let api = Api::load(path).map_err(|error| {
            io::Error::other(crate::mapping::gamepad::DeviceError::SdlLoad(
                path.to_owned(),
                error,
            ))
        })?;
        unsafe {
            // PadNorm 的窗口使用 Iced。此线程负责 SDL 的初始化、消息泵和清理。
            (api.set_main_ready)();
            let hints = [
                (SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1"),
                (SDL_HINT_JOYSTICK_ENHANCED_REPORTS, c"1"),
            ]
            .into_iter()
            .chain(
                platform_discovery::SDL_HINTS
                    .iter()
                    .map(|(name, value)| (name.as_ptr(), *value)),
            );
            for (hint, value) in hints {
                if !(api.set_hint)(hint, value.as_ptr(), SDL_HINT_OVERRIDE) {
                    let error = api.error();
                    (api.quit)();
                    return Err(error);
                }
            }
        }
        let mut sdl = Self {
            api,
            gamepads_open: false,
            pads: BTreeMap::new(),
            battery_changes: BTreeSet::new(),
            open_errors: BTreeMap::new(),
            pending: BTreeSet::new(),
            next_discovery_retry: Instant::now(),
            revision: 0,
        };
        sdl.open_gamepads()?;
        Ok(sdl)
    }

    fn open_gamepads(&mut self) -> io::Result<()> {
        if self.gamepads_open {
            return Ok(());
        }
        if !unsafe { (self.api.init)(SDL_INIT_GAMEPAD) } {
            return Err(self.api.error());
        }
        self.gamepads_open = true;
        self.scan().inspect_err(|_| self.close_gamepads())
    }

    fn close_gamepads(&mut self) {
        if !std::mem::take(&mut self.gamepads_open) {
            return;
        }
        for pad in std::mem::take(&mut self.pads).into_values() {
            unsafe { (self.api.close)(pad.handle.as_ptr()) };
        }
        self.open_errors.clear();
        self.pending.clear();
        self.battery_changes.clear();
        self.revision += 1;
        unsafe { (self.api.quit_subsystem)(SDL_INIT_GAMEPAD) };
    }

    pub(super) fn with_gamepads_closed_if<T>(
        &mut self,
        reopen: bool,
        operation: impl FnOnce() -> io::Result<T>,
    ) -> io::Result<T> {
        if !reopen {
            return operation();
        }
        // 同一路径重枚举时，SDL_CloseGamepad 无法清除 HIDAPI 缓存的实体句柄。
        self.close_gamepads();
        let result = operation();
        crate::with_cleanup(result, self.open_gamepads(), crate::Cleanup::Device)
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    fn scan(&mut self) -> io::Result<()> {
        let mut count = 0;
        let devices = NonNull::new(unsafe { (self.api.gamepads)(&mut count) })
            .ok_or_else(|| self.api.error())?;
        // 游戏手柄 ID 数组由 SDL 分配，复制后立即交回。
        let ids = unsafe { std::slice::from_raw_parts(devices.as_ptr(), count as usize) }.to_vec();
        unsafe { (self.api.free)(devices.as_ptr().cast()) };
        for id in ids {
            self.connect(id);
        }
        Ok(())
    }

    pub(super) fn devices(&self) -> impl Iterator<Item = &DeviceInfo> {
        self.pads.values().map(|pad| &pad.info)
    }

    pub(super) fn battery(&self, id: &str) -> Battery {
        self.pads
            .values()
            .find(|pad| pad.info.id == id)
            .map_or(Battery::Unknown, |pad| pad.battery)
    }

    pub(super) fn take_battery_changes(&mut self) -> impl Iterator<Item = (&str, Battery)> {
        std::mem::take(&mut self.battery_changes)
            .into_iter()
            .filter_map(|id| self.pads.get(&id))
            .map(|pad| (pad.info.id.as_str(), pad.battery))
    }

    pub(super) fn sample(&self, id: &str) -> Option<&Sample> {
        self.pads
            .values()
            .find(|pad| pad.info.id == id)
            .map(|pad| &pad.sample)
    }

    pub(super) fn take_update_count(&mut self, id: &str) -> Option<NonZeroU32> {
        let pad = self.pads.values_mut().find(|pad| pad.info.id == id)?;
        NonZeroU32::new(std::mem::take(&mut pad.update_count))
    }

    pub(super) fn wait_for_sample(
        &mut self,
        id: &str,
        timeout: Duration,
        restarted: bool,
    ) -> io::Result<Option<Sample>> {
        padnorm_wait::wait_for(timeout, Duration::from_millis(50), || {
            self.poll(|_, _| {})?;
            if let Some(sample) = self.sample_on_path(id) {
                return Ok(Some(sample));
            }
            if restarted {
                // 首次枚举时子接口可能尚未可打开。下一轮必须允许 SDL 重开实体句柄。
                self.close_gamepads();
                self.open_gamepads()?;
            } else {
                self.scan()?;
            }
            Ok(self.sample_on_path(id))
        })
    }

    fn sample_on_path(&mut self, id: &str) -> Option<Sample> {
        // 沿用接管时的键供会话和设置定位。
        let pad = self
            .pads
            .values_mut()
            .find(|pad| platform_discovery::same_path(&pad.info.id, id))?;
        if pad.info.id != id {
            pad.info.id = id.to_owned();
            self.revision += 1;
        }
        Some(pad.sample)
    }

    pub(super) fn rumble(&self, id: &str, left: u8, right: u8) -> bool {
        let Some(pad) = self.pads.values().find(|pad| pad.info.id == id) else {
            return false;
        };
        let duration = if left == 0 && right == 0 { 0 } else { 5000 };
        unsafe {
            (self.api.rumble)(
                pad.handle.as_ptr(),
                u16::from(left) * 257,
                u16::from(right) * 257,
                duration,
            )
        }
    }

    pub(super) fn set_led(&self, id: &str, [red, green, blue]: [u8; 3]) {
        if let Some(pad) = self.pads.values().find(|pad| pad.info.id == id) {
            unsafe { (self.api.led)(pad.handle.as_ptr(), red, green, blue) };
        }
    }

    pub(super) fn discovery_error(&self) -> Option<&str> {
        self.open_errors.values().next().map(String::as_str)
    }

    fn connect(&mut self, id: SDL_JoystickID) {
        if self.pads.contains_key(&id.0) {
            return;
        }
        self.pending.remove(&id.0);
        use platform_discovery::Interface;

        let path = unsafe { (self.api.path)(id) };
        let interface = if path.is_null() {
            Interface::Unknown
        } else {
            let path = unsafe { CStr::from_ptr(path) }.to_string_lossy();
            platform_discovery::physical_interface(&path)
        };
        let (path, arrival, connection, can_takeover) = match interface {
            Interface::Physical {
                id: path,
                arrival,
                wireless,
            } => {
                if self
                    .pads
                    .values()
                    .any(|other| platform_discovery::same_path(&other.info.id, &path))
                {
                    if self.open_errors.remove(&id.0).is_some() {
                        self.revision += 1;
                    }
                    return;
                }
                let connection = if wireless {
                    Connection::Wireless
                } else {
                    Connection::Wired
                };
                (path, arrival, connection, true)
            }
            Interface::Virtual => {
                if self.open_errors.remove(&id.0).is_some() {
                    self.revision += 1;
                }
                return;
            }
            Interface::Pending => {
                // SDL 可能先看到槽位，随后 XUSB 才能报告对应的实体接口。
                self.pending.insert(id.0);
                return;
            }
            Interface::Unknown => (
                format!("sdl:{}", id.0),
                u64::from(id.0),
                Connection::Unknown,
                false,
            ),
        };
        let Some(handle) = NonNull::new(unsafe { (self.api.open)(id) }) else {
            let error = self.api.error().to_string();
            if self.open_errors.get(&id.0) != Some(&error) {
                self.open_errors.insert(id.0, error);
                self.revision += 1;
            }
            return;
        };
        let kind = unsafe { (self.api.kind)(handle.as_ptr()) };
        let edge_buttons = kind == SDL_GAMEPAD_TYPE_PS5
            && unsafe {
                (self.api.has_button)(handle.as_ptr(), SDL_GAMEPAD_BUTTON_LEFT_PADDLE2)
                    && (self.api.has_button)(handle.as_ptr(), SDL_GAMEPAD_BUTTON_RIGHT_PADDLE2)
            };
        let mut pad = Pad {
            handle,
            info: DeviceInfo {
                id: path,
                arrival,
                can_takeover,
                name: String::new(),
                model: identify_model(kind, edge_buttons),
                connection,
                capabilities: Default::default(),
            },
            sample: Sample::default(),
            update_count: 0,
            last_input_timestamp: 0,
            battery: Battery::Unknown,
            contacts: BTreeMap::new(),
        };
        for sensor in [SDL_SENSOR_GYRO, SDL_SENSOR_ACCEL] {
            if unsafe { (self.api.has_sensor)(handle.as_ptr(), sensor) } {
                unsafe { (self.api.enable_sensor)(handle.as_ptr(), sensor, true) };
            }
        }
        self.open_errors.remove(&id.0);
        pad.read_state(&self.api);
        self.pads.insert(id.0, pad);
        self.revision += 1;
    }

    pub(super) fn poll(
        &mut self,
        mut on_input: impl FnMut(&DeviceInfo, &Sample),
    ) -> io::Result<()> {
        // 重新初始化若遇到系统临时错误，下一轮继续恢复设备事件泵。
        self.open_gamepads()?;
        unsafe { (self.api.pump_events)() };
        for pad in self.pads.values_mut() {
            if pad.read_connection(&self.api) {
                self.revision += 1;
            }
        }
        let mut events = [MaybeUninit::<SDL_Event>::uninit(); 64];
        loop {
            let count = unsafe {
                (self.api.peep_events)(
                    events.as_mut_ptr().cast(),
                    events.len() as i32,
                    SDL_GETEVENT,
                    SDL_EVENT_FIRST.0,
                    SDL_EVENT_LAST.0,
                )
            };
            if count < 0 {
                return Err(self.api.error());
            }
            for event in &events[..count as usize] {
                // SDL_PeepEvents 初始化返回数量内的事件。仅在类型匹配时读取联合字段。
                self.handle_event(unsafe { event.assume_init_ref() }, &mut on_input);
            }
            if (count as usize) < events.len() {
                if (!self.pending.is_empty() || !self.open_errors.is_empty())
                    && Instant::now() >= self.next_discovery_retry
                {
                    self.next_discovery_retry = Instant::now() + Duration::from_millis(500);
                    self.scan()?;
                }
                return Ok(());
            }
        }
    }

    fn handle_event(&mut self, event: &SDL_Event, on_input: &mut impl FnMut(&DeviceInfo, &Sample)) {
        let kind = SDL_EventType(unsafe { event.r#type });
        match kind {
            SDL_EVENT_GAMEPAD_ADDED => self.connect(unsafe { event.gdevice.which }),
            SDL_EVENT_GAMEPAD_REMOVED => {
                let id = unsafe { event.gdevice.which.0 };
                self.open_errors.remove(&id);
                self.pending.remove(&id);
                if let Some(pad) = self.pads.remove(&id) {
                    unsafe { (self.api.close)(pad.handle.as_ptr()) };
                }
                self.revision += 1;
            }
            SDL_EVENT_GAMEPAD_REMAPPED => {
                let id = unsafe { event.gdevice.which };
                if let Some(pad) = self.pads.get_mut(&id.0) {
                    pad.read_state(&self.api);
                    self.revision += 1;
                    on_input(&pad.info, &pad.sample);
                } else {
                    self.connect(id);
                }
            }
            SDL_EVENT_JOYSTICK_BATTERY_UPDATED => {
                let event = unsafe { event.jbattery };
                if let Some(pad) = self.pads.get_mut(&event.which.0) {
                    let battery = battery_reading(
                        platform_discovery::uses_xinput_slot(&pad.info.id),
                        event.state,
                        event.percent,
                    );
                    if pad.battery != battery {
                        pad.battery = battery;
                        self.battery_changes.insert(event.which.0);
                    }
                }
            }
            SDL_EVENT_GAMEPAD_BUTTON_DOWN | SDL_EVENT_GAMEPAD_BUTTON_UP => {
                let button = unsafe { event.gbutton };
                if let Some(pad) = self.pads.get_mut(&button.which.0)
                    && let Some(control) = input::button(
                        SDL_GamepadButton(i32::from(button.button)),
                        pad.info.model.kind,
                    )
                {
                    input::set_button(&mut pad.sample.input, control, button.down);
                    on_input(&pad.info, &pad.sample);
                }
            }
            SDL_EVENT_GAMEPAD_AXIS_MOTION => {
                let axis = unsafe { event.gaxis };
                if let Some(pad) = self.pads.get_mut(&axis.which.0) {
                    input::set_axis(
                        &mut pad.sample.input,
                        SDL_GamepadAxis(i32::from(axis.axis)),
                        axis.value,
                    );
                    on_input(&pad.info, &pad.sample);
                }
            }
            SDL_EVENT_GAMEPAD_TOUCHPAD_DOWN
            | SDL_EVENT_GAMEPAD_TOUCHPAD_MOTION
            | SDL_EVENT_GAMEPAD_TOUCHPAD_UP => {
                let touch = unsafe { event.gtouchpad };
                if let Some(pad) = self.pads.get_mut(&touch.which.0) {
                    let contact = (touch.touchpad, touch.finger);
                    if kind == SDL_EVENT_GAMEPAD_TOUCHPAD_UP {
                        pad.contacts.remove(&contact);
                    } else {
                        pad.contacts.insert(contact, [touch.x, touch.y]);
                    }
                    pad.update_touch();
                    on_input(&pad.info, &pad.sample);
                }
            }
            SDL_EVENT_GAMEPAD_SENSOR_UPDATE => {
                let event = unsafe { event.gsensor };
                if let Some(pad) = self.pads.get_mut(&event.which.0) {
                    match SDL_SensorType(event.sensor) {
                        SDL_SENSOR_GYRO => pad.sample.gyro = event.data,
                        SDL_SENSOR_ACCEL => pad.sample.accel = event.data,
                        _ => return,
                    }
                    // SDL 会过滤未变化的按键和轴；只统计连续传感器报告，同一报告只计一次。
                    if event.timestamp > pad.last_input_timestamp {
                        pad.last_input_timestamp = event.timestamp;
                        pad.update_count = pad.update_count.saturating_add(1);
                    }
                    on_input(&pad.info, &pad.sample);
                }
            }
            _ => {}
        }
    }
}

impl Drop for Sdl {
    fn drop(&mut self) {
        self.close_gamepads();
        unsafe { (self.api.quit)() };
    }
}

fn identify_model(kind: SDL_GamepadType, edge_buttons: bool) -> &'static DeviceDefinition {
    match kind {
        SDL_GAMEPAD_TYPE_PS5 if edge_buttons => &models::DUALSENSE_EDGE,
        SDL_GAMEPAD_TYPE_PS3 | SDL_GAMEPAD_TYPE_PS4 | SDL_GAMEPAD_TYPE_PS5 => &models::DUALSENSE_5,
        // SDL 已提供标准按键映射，其他实体手柄共用 Xbox 360 配置和默认输出。
        _ => &models::XBOX_360,
    }
}

fn battery_reading(xinput: bool, state: SDL_PowerState, percent: i32) -> Battery {
    match state {
        SDL_POWERSTATE_NO_BATTERY => Battery::NoBattery,
        // SDL 的 XInput 电量来源将有线供电标为充电，电池档位也只是估计。
        SDL_POWERSTATE_CHARGING if xinput => Battery::NoBattery,
        SDL_POWERSTATE_ON_BATTERY | SDL_POWERSTATE_CHARGING | SDL_POWERSTATE_CHARGED => {
            if (0..=100).contains(&percent) {
                if xinput {
                    Battery::Estimated(percent as u8)
                } else {
                    Battery::Percent(percent as u8)
                }
            } else {
                Battery::UnknownLevel
            }
        }
        _ => Battery::Unknown,
    }
}

struct Pad {
    handle: NonNull<SDL_Gamepad>,
    info: DeviceInfo,
    sample: Sample,
    update_count: u32,
    last_input_timestamp: u64,
    battery: Battery,
    contacts: BTreeMap<(i32, i32), [f32; 2]>,
}

impl Pad {
    fn read_connection(&mut self, api: &Api) -> bool {
        let connection = match unsafe { (api.connection)(self.handle.as_ptr()) } {
            SDL_JOYSTICK_CONNECTION_WIRED => Connection::Wired,
            SDL_JOYSTICK_CONNECTION_WIRELESS => Connection::Wireless,
            // 未知读数保留当前句柄已确认的连接方式，包括系统发现的连接。
            _ => self.info.connection,
        };
        let changed = self.info.connection != connection;
        self.info.connection = connection;
        changed
    }

    fn read_state(&mut self, api: &Api) {
        let handle = self.handle.as_ptr();
        self.info.name = NonNull::new(unsafe { (api.name)(handle) }.cast_mut())
            .map(|name| {
                unsafe { CStr::from_ptr(name.as_ptr()) }
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.info.model.name.to_owned());
        self.read_connection(api);
        let mut percent = -1;
        let state = unsafe { (api.power_info)(handle, &mut percent) };
        self.battery = battery_reading(
            platform_discovery::uses_xinput_slot(&self.info.id),
            state,
            percent,
        );
        self.sample.input = Default::default();
        for index in 0..SDL_GAMEPAD_BUTTON_COUNT.0 {
            let sdl = SDL_GamepadButton(index);
            if let Some(button) = input::button(sdl, self.info.model.kind)
                && unsafe { (api.has_button)(handle, sdl) }
            {
                input::set_button(&mut self.sample.input, button, unsafe {
                    (api.button)(handle, sdl)
                });
            }
        }
        for index in 0..SDL_GAMEPAD_AXIS_COUNT.0 {
            let axis = SDL_GamepadAxis(index);
            if unsafe { (api.has_axis)(handle, axis) } {
                input::set_axis(&mut self.sample.input, axis, unsafe {
                    (api.axis)(handle, axis)
                });
            }
        }
        self.contacts.clear();
        let touchpads = unsafe { (api.touchpads)(handle) };
        self.info.capabilities = self.sample.input.raw.capabilities(touchpads > 0);
        for touchpad in 0..touchpads {
            for finger in 0..unsafe { (api.fingers)(handle, touchpad) } {
                let (mut down, mut x, mut y) = (false, 0.0, 0.0);
                let read = unsafe {
                    (api.finger)(
                        handle,
                        touchpad,
                        finger,
                        &mut down,
                        &mut x,
                        &mut y,
                        null_mut(),
                    )
                };
                if read && down {
                    self.contacts.insert((touchpad, finger), [x, y]);
                }
            }
        }
        self.update_touch();
        for (sensor, values) in [
            (SDL_SENSOR_GYRO, &mut self.sample.gyro),
            (SDL_SENSOR_ACCEL, &mut self.sample.accel),
        ] {
            unsafe { (api.sensor)(handle, sensor, values.as_mut_ptr(), 3) };
        }
    }

    fn update_touch(&mut self) {
        self.sample.input.touchpad = [None; 2];
        for &position in self.contacts.values() {
            self.sample.input.record_touch(position);
        }
        self.sample.contacts = [0, 1].map(|finger| self.contacts.get(&(0, finger)).copied());
    }
}
