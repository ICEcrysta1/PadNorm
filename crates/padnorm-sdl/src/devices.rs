//! SDL 生命周期、热插拔和有序的实体控件事件。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::ffi::CStr;
#[cfg(test)]
use std::ffi::c_char;
#[cfg(test)]
use std::ffi::c_void;
use std::io;
use std::mem::MaybeUninit;
use std::num::NonZeroU32;
use std::ptr::NonNull;
use std::ptr::null_mut;
use std::time::Duration;
use std::time::Instant;

use padnorm_gamepad::discovery::Battery;
use padnorm_gamepad::discovery::Connection;
use padnorm_gamepad::discovery::DeviceInfo;
use padnorm_gamepad::inputs::Sample;
use padnorm_gamepad::models;
use padnorm_gamepad::models::DeviceDefinition;
use sdl3_sys::events::*;
use sdl3_sys::gamepad::*;
use sdl3_sys::hints::*;
use sdl3_sys::init::*;
use sdl3_sys::joystick::*;
use sdl3_sys::power::*;
use sdl3_sys::sensor::*;

use super::Discovery;
use super::Interface;
use super::api::Api;
use super::input;

#[cfg(target_os = "windows")]
// Windows 的 RawInput 和 XInput 互斥，隔离期间需要使用 XInput。
const SDL_HINTS: &[(&CStr, &CStr)] = &[
    (c"SDL_JOYSTICK_RAWINPUT", c"0"),
    (c"SDL_XINPUT_ENABLED", c"1"),
    (c"SDL_JOYSTICK_GAMEINPUT", c"0"),
];

#[cfg(target_os = "linux")]
// Linux 通过 evdev 或独立的 hidraw 读取。
const SDL_HINTS: &[(&CStr, &CStr)] = &[
    (c"SDL_JOYSTICK_LINUX_CLASSIC", c"0"),
    (c"SDL_HIDAPI_LIBUSB", c"0"),
];

pub struct Gamepads {
    discovery: Box<dyn Discovery>,
    api: Api,
    gamepads_open: bool,
    pads: BTreeMap<u32, Pad>,
    battery_changes: BTreeSet<u32>,
    // 打开失败的设备仍在 SDL 清单中。其它设备照常读入，热插拔时重新尝试。
    open_errors: BTreeMap<u32, String>,
    pending: BTreeMap<u32, Instant>,
    next_discovery_retry: Instant,
    // 清单或错误变化时递增，设备线程据此跳过无变化时的快照重建。
    revision: u64,
}

#[cfg(test)]
#[path = "../tests/src/devices_test.rs"]
mod tests;

impl Gamepads {
    pub fn open(discovery: impl Discovery + 'static) -> io::Result<Self> {
        #[cfg(not(test))]
        let path = std::env::current_exe()?.with_file_name(env!("PADNORM_SDL_LIBRARY"));
        #[cfg(test)]
        let path = std::path::PathBuf::from(env!("PADNORM_BUILT_SDL_LIBRARY"));
        let api = Api::load(&path)
            .map_err(|error| io::Error::new(error.kind(), super::LoadError(path, error)))?;
        unsafe {
            // PadNorm 的窗口使用 Iced。此线程负责 SDL 的初始化、消息泵和清理。
            (api.set_main_ready)();
            let hints = [
                (SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1"),
                (SDL_HINT_JOYSTICK_ENHANCED_REPORTS, c"1"),
            ]
            .into_iter()
            .chain(
                SDL_HINTS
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
        // 首次轮询或接管完成后再初始化。仅初始化手柄子系统就会让 XInput 持有实体句柄。
        Ok(Self {
            api,
            discovery: Box::new(discovery),
            gamepads_open: false,
            pads: BTreeMap::new(),
            battery_changes: BTreeSet::new(),
            open_errors: BTreeMap::new(),
            pending: BTreeMap::new(),
            next_discovery_retry: Instant::now(),
            revision: 0,
        })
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

    /// 关闭整个子系统才能释放 HIDAPI 缓存的句柄。无论操作结果如何都尝试重新打开。
    pub fn with_closed<T>(
        &mut self,
        cleanup: fn(io::Error, io::Result<()>) -> io::Error,
        operation: impl FnOnce() -> io::Result<T>,
    ) -> io::Result<T> {
        self.close_gamepads();
        let result = operation();
        let reopened = self.open_gamepads();
        match result {
            Ok(value) => reopened.map(|()| value),
            Err(error) => Err(cleanup(error, reopened)),
        }
    }

    pub fn revision(&self) -> u64 {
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

    pub fn devices(&self) -> impl Iterator<Item = &DeviceInfo> {
        self.pads.values().map(|pad| &pad.info)
    }

    pub fn device(&self, id: &str) -> Option<&DeviceInfo> {
        self.devices()
            .find(|device| self.discovery.same_path(&device.id, id))
    }

    pub fn inventory(&self) -> impl Iterator<Item = (&DeviceInfo, Battery)> {
        self.pads.values().map(|pad| (&pad.info, pad.battery))
    }

    pub fn take_battery_changes(&mut self) -> impl Iterator<Item = (&str, Battery)> {
        std::mem::take(&mut self.battery_changes)
            .into_iter()
            .filter_map(|id| self.pads.get(&id))
            .map(|pad| (pad.info.id.as_str(), pad.battery))
    }

    pub fn sample(&self, id: &str) -> Option<&Sample> {
        self.pads
            .values()
            .find(|pad| pad.info.id == id)
            .map(|pad| &pad.sample)
    }

    pub fn take_update_count(&mut self, id: &str) -> Option<NonZeroU32> {
        let pad = self.pads.values_mut().find(|pad| pad.info.id == id)?;
        NonZeroU32::new(std::mem::take(&mut pad.update_count))
    }

    pub fn wait_for_input(
        &mut self,
        id: &str,
        timeout: Duration,
        restarted: bool,
    ) -> io::Result<Option<()>> {
        padnorm_wait::wait_for(timeout, Duration::from_millis(50), || {
            self.poll(|_, _| {})?;
            if self.bind_path(id).is_some() {
                return Ok(Some(()));
            }
            if restarted {
                // 首次枚举时子接口可能尚未可打开。下一轮必须允许 SDL 重开实体句柄。
                self.close_gamepads();
                self.open_gamepads()?;
            } else {
                self.scan()?;
            }
            Ok(self.bind_path(id))
        })
    }

    fn bind_path(&mut self, id: &str) -> Option<()> {
        // 沿用接管时的键供会话和设置定位。
        let pad = self
            .pads
            .values_mut()
            .find(|pad| self.discovery.same_path(&pad.info.id, id))?;
        if pad.info.id != id {
            pad.info.id = id.to_owned();
            self.revision += 1;
        }
        Some(())
    }

    pub fn rumble(&self, id: &str, left: u8, right: u8) -> bool {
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

    pub fn set_led(&self, id: &str, [red, green, blue]: [u8; 3]) {
        if let Some(pad) = self.pads.values().find(|pad| pad.info.id == id) {
            unsafe { (self.api.led)(pad.handle.as_ptr(), red, green, blue) };
        }
    }

    pub fn discovery_error(&self) -> Option<&str> {
        self.open_errors.values().next().map(String::as_str)
    }

    fn clear_open_error(&mut self, id: SDL_JoystickID) {
        if self.open_errors.remove(&id.0).is_some() {
            self.revision += 1;
        }
    }

    fn connect(&mut self, id: SDL_JoystickID) {
        if self.pads.contains_key(&id.0) {
            return;
        }
        let pending_since = self.pending.remove(&id.0);

        let interface = resolve(&self.api, self.discovery.as_ref(), id);
        let (path, name, arrival, connection, can_takeover) = match interface {
            Interface::Virtual => {
                self.clear_open_error(id);
                return;
            }
            Interface::Physical { id: ref path, .. } if self.device(path).is_some() => {
                self.clear_open_error(id);
                return;
            }
            Interface::Physical {
                id: path,
                name,
                arrival,
                wireless,
            } => {
                let connection = if wireless {
                    Connection::Wireless
                } else {
                    Connection::Wired
                };
                (path, name, arrival, connection, true)
            }
            Interface::Pending
                if pending_since.is_none_or(|since| since.elapsed() < Duration::from_secs(2)) =>
            {
                // SDL 可能先看到槽位，随后 XUSB 才能报告对应的实体接口。
                self.pending
                    .insert(id.0, pending_since.unwrap_or_else(Instant::now));
                return;
            }
            // 一直无法唯一匹配时展示不可接管的卡片，下次设备树变化再解析。
            Interface::Unknown | Interface::Pending => (
                format!("sdl:{}", id.0),
                None,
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
        let (model, power) = Pad::layout(&self.api, handle);
        let mapped = NonNull::new(unsafe { (self.api.name)(handle.as_ptr()) }.cast_mut())
            .map(|ptr| {
                unsafe { CStr::from_ptr(ptr.as_ptr()) }
                    .to_string_lossy()
                    .trim()
                    .to_owned()
            })
            .filter(|name| !name.is_empty());
        // SDL 能补全产品名（如 Nintendo Switch Pro Controller），但通用协议名不能覆盖品牌型号。
        let name = match (name, mapped) {
            (Some(product), Some(mapped))
                if mapped
                    .strip_suffix(&product)
                    .is_some_and(|prefix| prefix.ends_with(' ')) =>
            {
                mapped
            }
            (product, mapped) => product.or(mapped).unwrap_or_else(|| model.name.to_owned()),
        };
        let mut pad = Pad {
            handle,
            info: DeviceInfo {
                id: path,
                arrival,
                can_takeover,
                name,
                model,
                connection,
                capabilities: Default::default(),
            },
            sample: Sample::default(),
            update_count: 0,
            last_input_timestamp: 0,
            battery: Battery::Unknown,
            power,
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

    /// SDL 可能沿用旧槽位的连接 ID，分派事件前淘汰身份已改变的句柄。
    fn revalidate(&mut self) -> io::Result<()> {
        self.pads.retain(|&id, pad| {
            let unchanged = match resolve(&self.api, self.discovery.as_ref(), SDL_JoystickID(id)) {
                Interface::Physical { id, arrival, .. } => {
                    self.discovery.same_path(&id, &pad.info.id) && arrival == pad.info.arrival
                }
                Interface::Unknown => !pad.info.can_takeover,
                Interface::Pending | Interface::Virtual => false,
            };
            if !unchanged {
                unsafe { (self.api.close)(pad.handle.as_ptr()) };
                self.revision += 1;
            }
            unchanged
        });
        self.scan()
    }

    pub fn poll(&mut self, mut on_input: impl FnMut(&DeviceInfo, &Sample)) -> io::Result<()> {
        // 重新初始化若遇到系统临时错误，下一轮继续恢复设备事件泵。
        self.open_gamepads()?;
        unsafe { (self.api.pump_events)() };
        if self.discovery.changed() {
            self.revalidate()?;
        }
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
                    (pad.info.model, pad.power) = Pad::layout(&self.api, pad.handle);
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
                    let battery =
                        battery_reading(pad.power, pad.info.connection, event.state, event.percent);
                    if pad.battery != battery {
                        pad.battery = battery;
                        self.battery_changes.insert(event.which.0);
                    }
                }
            }
            SDL_EVENT_GAMEPAD_BUTTON_DOWN | SDL_EVENT_GAMEPAD_BUTTON_UP => {
                let button = unsafe { event.gbutton };
                if let Some(pad) = self.pads.get_mut(&button.which.0)
                    && let Some(control) =
                        input::button(SDL_GamepadButton(i32::from(button.button)))
                    && pad.info.capabilities.supports(control.into())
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

impl Drop for Gamepads {
    fn drop(&mut self) {
        self.close_gamepads();
        unsafe { (self.api.quit)() };
    }
}

fn resolve(api: &Api, discovery: &dyn Discovery, id: SDL_JoystickID) -> Interface {
    let path = unsafe { (api.path)(id) };
    if path.is_null() {
        return Interface::Unknown;
    }
    let path = unsafe { CStr::from_ptr(path) }.to_string_lossy();
    discovery.resolve(&path)
}

fn identify_model(kind: SDL_GamepadType, edge_buttons: bool) -> &'static DeviceDefinition {
    match kind {
        SDL_GAMEPAD_TYPE_PS5 if edge_buttons => &models::DUALSENSE_EDGE,
        SDL_GAMEPAD_TYPE_PS3 | SDL_GAMEPAD_TYPE_PS5 => &models::DUALSENSE,
        SDL_GAMEPAD_TYPE_PS4 => &models::DUALSHOCK_4,
        SDL_GAMEPAD_TYPE_XBOX360 => &models::XBOX_360,
        SDL_GAMEPAD_TYPE_XBOXONE => &models::XBOX_ONE,
        SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_PRO => &models::SWITCH_PRO,
        _ => &models::STANDARD,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PowerSource {
    Xbox,
    Standard,
}
impl PowerSource {
    fn from_kind(kind: SDL_GamepadType) -> Self {
        if matches!(kind, SDL_GAMEPAD_TYPE_XBOX360 | SDL_GAMEPAD_TYPE_XBOXONE) {
            Self::Xbox
        } else {
            Self::Standard
        }
    }
}

fn battery_reading(
    source: PowerSource,
    connection: Connection,
    state: SDL_PowerState,
    percent: i32,
) -> Battery {
    match state {
        SDL_POWERSTATE_NO_BATTERY => Battery::NoBattery,
        // SDL 的 Xbox 驱动将有线供电标为充电，电池档位也只是估计。
        SDL_POWERSTATE_CHARGING
            if source == PowerSource::Xbox && connection == Connection::Wired =>
        {
            Battery::NoBattery
        }
        SDL_POWERSTATE_ON_BATTERY | SDL_POWERSTATE_CHARGING | SDL_POWERSTATE_CHARGED => {
            if (0..=100).contains(&percent) {
                if source == PowerSource::Xbox {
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
    power: PowerSource,
    contacts: BTreeMap<(i32, i32), [f32; 2]>,
}

impl Pad {
    fn layout(api: &Api, handle: NonNull<SDL_Gamepad>) -> (&'static DeviceDefinition, PowerSource) {
        let handle = handle.as_ptr();
        let kind = unsafe { (api.kind)(handle) };
        let edge_buttons = kind == SDL_GAMEPAD_TYPE_PS5
            && unsafe {
                (api.has_button)(handle, SDL_GAMEPAD_BUTTON_LEFT_PADDLE2)
                    && (api.has_button)(handle, SDL_GAMEPAD_BUTTON_RIGHT_PADDLE2)
            };
        (
            identify_model(kind, edge_buttons),
            PowerSource::from_kind(kind),
        )
    }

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
        self.read_connection(api);
        let mut percent = -1;
        let state = unsafe { (api.power_info)(handle, &mut percent) };
        self.battery = battery_reading(self.power, self.info.connection, state, percent);
        self.sample.input = Default::default();
        for index in 0..SDL_GAMEPAD_BUTTON_COUNT.0 {
            let sdl = SDL_GamepadButton(index);
            if let Some(button) = input::button(sdl)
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
        self.sample
            .input
            .touchpad
            .update(self.contacts.values().copied());
        self.sample.contacts = [0, 1].map(|finger| self.contacts.get(&(0, finger)).copied());
    }
}
