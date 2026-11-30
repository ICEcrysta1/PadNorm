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
use super::models::DeviceKind;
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
    vendor: SDL_GetGamepadVendor(*mut SDL_Gamepad) -> u16;
    product: SDL_GetGamepadProduct(*mut SDL_Gamepad) -> u16;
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
            let hints = [(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1")]
                .into_iter()
                .chain(
                    platform_discovery::SDL_HINTS
                        .iter()
                        .map(|(name, value)| (name.as_ptr(), *value)),
                )
                .chain([
                    (SDL_HINT_JOYSTICK_HIDAPI_PS5, c"1"),
                    (SDL_HINT_JOYSTICK_ENHANCED_REPORTS, c"1"),
                ]);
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
        self.battery_changes.clear();
        self.revision += 1;
        unsafe { (self.api.quit_subsystem)(SDL_INIT_GAMEPAD) };
    }

    pub(super) fn with_gamepads_closed<T>(
        &mut self,
        operation: impl FnOnce() -> io::Result<T>,
    ) -> io::Result<T> {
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

    pub(super) fn battery(&self, id: &str) -> Option<Battery> {
        self.pads
            .values()
            .find(|pad| pad.info.id == id)
            .and_then(|pad| pad.battery)
    }

    pub(super) fn take_battery_changes(&mut self) -> impl Iterator<Item = (&str, Option<Battery>)> {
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

    pub(super) fn take_report_count(&mut self, id: &str) -> Option<NonZeroU32> {
        let pad = self.pads.values_mut().find(|pad| pad.info.id == id)?;
        NonZeroU32::new(std::mem::take(&mut pad.report_count))
    }

    pub(super) fn wait_for_sample(
        &mut self,
        id: &str,
        timeout: Duration,
        restarted: bool,
    ) -> io::Result<Option<Sample>> {
        crate::wait::wait_for(timeout, Duration::from_millis(50), || {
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
        use platform_discovery::Interface;

        let path = unsafe { (self.api.path)(id) };
        let physical = if path.is_null() {
            None
        } else {
            let path = unsafe { CStr::from_ptr(path) }.to_string_lossy();
            match platform_discovery::physical_interface(&path) {
                Interface::Physical(arrival) => Some((path.into_owned(), arrival)),
                Interface::Virtual => {
                    self.open_errors.remove(&id.0);
                    self.revision += 1;
                    return;
                }
                Interface::Unknown => None,
            }
        };
        let Some(handle) = NonNull::new(unsafe { (self.api.open)(id) }) else {
            self.open_errors.insert(id.0, self.api.error().to_string());
            self.revision += 1;
            return;
        };
        let mut pad = Pad {
            handle,
            info: DeviceInfo {
                id: format!("sdl:{}", id.0),
                arrival: u64::from(id.0),
                can_takeover: false,
                name: String::new(),
                model: None,
                connection: Connection::Unknown,
                capabilities: Default::default(),
            },
            sample: Sample::default(),
            report_count: 0,
            battery: None,
            contacts: BTreeMap::new(),
        };
        for sensor in [SDL_SENSOR_GYRO, SDL_SENSOR_ACCEL] {
            if unsafe { (self.api.has_sensor)(handle.as_ptr(), sensor) } {
                unsafe { (self.api.enable_sensor)(handle.as_ptr(), sensor, true) };
            }
        }
        pad.read_state(&self.api);
        self.open_errors.remove(&id.0);
        if let Some((path, arrival)) = physical {
            let known_xbox = pad.info.model.is_some_and(DeviceDefinition::is_xbox);
            if let Some(path) = platform_discovery::controller_path(path, known_xbox) {
                if self
                    .pads
                    .values()
                    .any(|other| platform_discovery::same_path(&other.info.id, &path))
                {
                    unsafe { (self.api.close)(handle.as_ptr()) };
                    self.revision += 1;
                    return;
                }
                pad.info.id = path;
                pad.info.arrival = arrival;
                pad.info.can_takeover = pad.info.model.is_some();
            }
        }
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
                    let kind = unsafe { (self.api.kind)(pad.handle.as_ptr()) };
                    let battery = battery_reading(&pad.info, kind, event.state, event.percent);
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
                        pad.info.model.map(|model| model.kind),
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
                        SDL_SENSOR_GYRO => {
                            pad.sample.gyro = event.data;
                            // SDL 的 PS5 驱动每份扩展报告都发送一对陀螺仪和加速度事件。
                            if matches!(
                                pad.info.model.map(|model| model.kind),
                                Some(DeviceKind::DualSense5 | DeviceKind::DualSenseEdge)
                            ) {
                                pad.report_count = pad.report_count.saturating_add(1);
                            }
                        }
                        SDL_SENSOR_ACCEL => pad.sample.accel = event.data,
                        _ => return,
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

fn identify_model(
    vendor: u16,
    product: u16,
    kind: SDL_GamepadType,
) -> Option<&'static DeviceDefinition> {
    let id = match (vendor, product) {
        (0x054c, 0x0ce6) => "dualsense_5",
        (0x054c, 0x0df2) => "dualsense_edge",
        (0x045e, 0x028e | 0x0719) => "xbox_360",
        _ if kind == SDL_GAMEPAD_TYPE_XBOX360 => "xbox_360",
        _ => return None,
    };
    models::find(id)
}

fn battery_reading(
    info: &DeviceInfo,
    kind: SDL_GamepadType,
    state: SDL_PowerState,
    percent: i32,
) -> Option<Battery> {
    if !matches!(
        state,
        SDL_POWERSTATE_ON_BATTERY | SDL_POWERSTATE_CHARGING | SDL_POWERSTATE_CHARGED
    ) {
        return None;
    }
    let xbox = info.model.is_some_and(DeviceDefinition::is_xbox)
        || matches!(kind, SDL_GAMEPAD_TYPE_XBOX360 | SDL_GAMEPAD_TYPE_XBOXONE);
    if xbox
        && (info.connection == Connection::Wired
            || (state == SDL_POWERSTATE_CHARGING
                && !platform_discovery::trust_xbox_charging(
                    info.connection != Connection::Unknown,
                )))
    {
        return None;
    }
    Some(if !(0..=100).contains(&percent) {
        Battery::UnknownLevel
    } else if xbox {
        // Xbox 的电量读数为离散档位估值。
        Battery::Estimated(percent as u8)
    } else {
        Battery::Percent(percent as u8)
    })
}

struct Pad {
    handle: NonNull<SDL_Gamepad>,
    info: DeviceInfo,
    sample: Sample,
    report_count: u32,
    battery: Option<Battery>,
    contacts: BTreeMap<(i32, i32), [f32; 2]>,
}

impl Pad {
    fn read_state(&mut self, api: &Api) {
        let handle = self.handle.as_ptr();
        let kind = unsafe { (api.kind)(handle) };
        self.info.model =
            unsafe { identify_model((api.vendor)(handle), (api.product)(handle), kind) };
        self.info.name = NonNull::new(unsafe { (api.name)(handle) }.cast_mut()).map_or_else(
            String::new,
            |name| {
                unsafe { CStr::from_ptr(name.as_ptr()) }
                    .to_string_lossy()
                    .into_owned()
            },
        );
        self.info.connection = match unsafe { (api.connection)(handle) } {
            SDL_JOYSTICK_CONNECTION_WIRED => Connection::Wired,
            SDL_JOYSTICK_CONNECTION_WIRELESS => Connection::Wireless,
            _ => Connection::Unknown,
        };
        let mut percent = -1;
        let state = unsafe { (api.power_info)(handle, &mut percent) };
        self.battery = battery_reading(&self.info, kind, state, percent);
        self.sample.input = Default::default();
        for index in 0..SDL_GAMEPAD_BUTTON_COUNT.0 {
            let sdl = SDL_GamepadButton(index);
            if let Some(button) = input::button(sdl, self.info.model.map(|model| model.kind))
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
        self.sample.input.touched = [false; 2];
        for [x, _] in self.contacts.values() {
            self.sample.input.touched[usize::from(*x >= 0.5)] = true;
        }
        self.sample.contacts = [0, 1].map(|finger| self.contacts.get(&(0, finger)).copied());
    }
}
