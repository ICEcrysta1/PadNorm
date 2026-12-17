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
use std::time::Duration;
use std::time::Instant;

use padnorm_gamepad::GamepadButton;
use padnorm_gamepad::TouchpadId;
use padnorm_gamepad::discovery::Battery;
use padnorm_gamepad::discovery::Connection;
use padnorm_gamepad::discovery::DeviceInfo;
use padnorm_gamepad::inputs::RawInput;
use padnorm_gamepad::models;
use padnorm_gamepad::models::DeviceDefinition;
use padnorm_gamepad::models::TouchpadCapability;
use padnorm_plugin_api::TouchpadContact;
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

    fn pad(&self, id: &str) -> Option<&Pad> {
        self.pads
            .values()
            .find(|pad| self.discovery.same_path(&pad.info.id, id))
    }

    pub fn device(&self, id: &str) -> Option<&DeviceInfo> {
        self.pad(id).map(|pad| &pad.info)
    }

    pub fn inventory(&self) -> impl Iterator<Item = (&DeviceInfo, Battery)> {
        self.pads.values().map(|pad| (&pad.info, pad.battery()))
    }

    pub fn take_battery_changes(&mut self) -> impl Iterator<Item = (&str, Battery)> {
        std::mem::take(&mut self.battery_changes)
            .into_iter()
            .filter_map(|id| self.pads.get(&id))
            .map(|pad| (pad.info.id.as_str(), pad.battery()))
    }

    pub fn sample(&self, id: &str) -> Option<&RawInput> {
        self.pad(id).map(|pad| &pad.sample)
    }

    pub fn take_update_count(&mut self, id: &str) -> Option<NonZeroU32> {
        let pad = self
            .pads
            .values_mut()
            .find(|pad| self.discovery.same_path(&pad.info.id, id))?;
        NonZeroU32::new(std::mem::take(&mut pad.update_count))
    }

    pub fn wait_for_input(
        &mut self,
        id: &str,
        timeout: Duration,
        restarted: bool,
    ) -> io::Result<Option<()>> {
        fs_kit::wait::wait_for(timeout, Duration::from_millis(50), || {
            self.poll(|_, _| {})?;
            if self.pad(id).is_some() {
                return Ok(Some(()));
            }
            if restarted {
                // 首次枚举时子接口可能尚未可打开。下一轮必须允许 SDL 重开实体句柄。
                self.close_gamepads();
                self.open_gamepads()?;
            } else {
                self.scan()?;
            }
            Ok(self.pad(id).map(|_| ()))
        })
    }

    pub fn rumble(&self, id: &str, [left, right]: [u8; 2]) -> io::Result<()> {
        let duration = if left == 0 && right == 0 { 0 } else { 5000 };
        self.feedback(
            id,
            &[SDL_PROP_GAMEPAD_CAP_RUMBLE_BOOLEAN],
            |handle| unsafe {
                (self.api.rumble)(
                    handle,
                    u16::from(left) * 257,
                    u16::from(right) * 257,
                    duration,
                )
            },
        )
    }

    pub fn set_led(&self, id: &str, [red, green, blue]: [u8; 3]) -> io::Result<()> {
        self.feedback(
            id,
            &[
                SDL_PROP_GAMEPAD_CAP_RGB_LED_BOOLEAN,
                SDL_PROP_GAMEPAD_CAP_MONO_LED_BOOLEAN,
            ],
            |handle| unsafe { (self.api.led)(handle, red, green, blue) },
        )
    }

    fn feedback(
        &self,
        id: &str,
        capabilities: &[*const std::ffi::c_char],
        send: impl FnOnce(*mut SDL_Gamepad) -> bool,
    ) -> io::Result<()> {
        let handle = self
            .pad(id)
            .ok_or(io::ErrorKind::NotConnected)?
            .handle
            .as_ptr();
        if send(handle) {
            return Ok(());
        }
        // 仅失败时查询当前句柄的能力，避免把重连期间的暂时失败视为不支持。
        let error = self.api.error();
        let properties = unsafe { (self.api.properties)(handle) };
        if properties.0 != 0
            && !capabilities
                .iter()
                .any(|&key| unsafe { (self.api.boolean)(properties, key, false) })
        {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Err(error)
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
            sample: RawInput::default(),
            update_count: 0,
            last_input_timestamp: 0,
            power_state: SDL_POWERSTATE_UNKNOWN,
            power_percent: -1,
            power,
            next_contact: 0,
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

    pub fn poll(&mut self, mut on_input: impl FnMut(&DeviceInfo, &RawInput)) -> io::Result<()> {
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

    fn handle_event(
        &mut self,
        event: &SDL_Event,
        on_input: &mut impl FnMut(&DeviceInfo, &RawInput),
    ) {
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
                    let previous = pad.battery();
                    pad.power_state = event.state;
                    pad.power_percent = event.percent;
                    if pad.battery() != previous {
                        self.battery_changes.insert(event.which.0);
                    }
                }
            }
            SDL_EVENT_GAMEPAD_BUTTON_DOWN | SDL_EVENT_GAMEPAD_BUTTON_UP => {
                let button = unsafe { event.gbutton };
                if let Some(pad) = self.pads.get_mut(&button.which.0)
                    && let Some(control) =
                        input::button(SDL_GamepadButton(i32::from(button.button)))
                    // 已归属物理板的按压仍由 SDL 按键事件更新，但不再作为普通映射源。
                    && pad.sample.control(control).is_some()
                {
                    input::set_button(&mut pad.sample, control, button.down);
                    on_input(&pad.info, &pad.sample);
                }
            }
            SDL_EVENT_GAMEPAD_AXIS_MOTION => {
                let axis = unsafe { event.gaxis };
                if let Some(pad) = self.pads.get_mut(&axis.which.0) {
                    input::set_axis(
                        &mut pad.sample,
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
                if let Some(pad) = self.pads.get_mut(&touch.which.0)
                    && let Some(&id) = TouchpadId::ALL.get(touch.touchpad as usize)
                    && (touch.finger as u32)
                        < u32::from(pad.sample.touchpads[id].capability.fingers)
                {
                    let board = &mut pad.sample.touchpads[id];
                    let mut contacts = board.contacts;
                    let slot = &mut contacts[touch.finger as usize];
                    *slot = (kind != SDL_EVENT_GAMEPAD_TOUCHPAD_UP).then(|| {
                        contact(
                            &mut pad.next_contact,
                            *slot,
                            touch.x,
                            touch.y,
                            touch.pressure,
                        )
                    });
                    board.update(contacts);
                    on_input(&pad.info, &pad.sample);
                }
            }
            SDL_EVENT_GAMEPAD_SENSOR_UPDATE => {
                let event = unsafe { event.gsensor };
                if let Some(pad) = self.pads.get_mut(&event.which.0) {
                    match SDL_SensorType(event.sensor) {
                        SDL_SENSOR_GYRO => pad.sample.gyro = Some(event.data),
                        SDL_SENSOR_ACCEL => pad.sample.accel = Some(event.data),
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

fn identify_model(
    kind: SDL_GamepadType,
    usb: (u16, u16),
    has: impl Fn(SDL_GamepadButton) -> bool,
) -> &'static DeviceDefinition {
    match kind {
        // SDL 3.4.22 的 Triton、BLE 与两种接收器共用一套控件布局。
        SDL_GAMEPAD_TYPE_STEAM if matches!(usb, (0x28de, 0x1302..=0x1305)) => {
            &models::STEAM_CONTROLLER
        }
        // 部分输入后端只暴露标准按键，仍可通过厂商和产品 ID 识别 Edge。
        SDL_GAMEPAD_TYPE_PS5
            if usb == (0x054c, 0x0df2)
                || (has(SDL_GAMEPAD_BUTTON_LEFT_PADDLE2)
                    && has(SDL_GAMEPAD_BUTTON_RIGHT_PADDLE2)) =>
        {
            &models::DUALSENSE_EDGE
        }
        SDL_GAMEPAD_TYPE_PS3 | SDL_GAMEPAD_TYPE_PS5 => &models::DUALSENSE,
        SDL_GAMEPAD_TYPE_PS4 => &models::DUALSHOCK_4,
        SDL_GAMEPAD_TYPE_XBOX360 => &models::XBOX_360,
        SDL_GAMEPAD_TYPE_XBOXONE => &models::XBOX_ONE_S,
        // SDL 将两代 Pro 归为同一类型，二代映射额外提供 C、GL 和 GR。
        SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_PRO
            if has(SDL_GAMEPAD_BUTTON_MISC2)
                && has(SDL_GAMEPAD_BUTTON_LEFT_PADDLE1)
                && has(SDL_GAMEPAD_BUTTON_RIGHT_PADDLE1) =>
        {
            &models::NINTENDO_SWITCH_2_PRO
        }
        SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_PRO => &models::NINTENDO_SWITCH_PRO,
        _ => &models::STANDARD_GAMEPAD,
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

struct Pad {
    handle: NonNull<SDL_Gamepad>,
    info: DeviceInfo,
    sample: RawInput,
    update_count: u32,
    last_input_timestamp: u64,
    power: PowerSource,
    power_state: SDL_PowerState,
    power_percent: i32,
    next_contact: u32,
}

impl Pad {
    // 连接方式可独立变化。保留 SDL 原始读数，发布清单时按当前连接解释电量。
    fn battery(&self) -> Battery {
        match self.power_state {
            SDL_POWERSTATE_NO_BATTERY => Battery::NoBattery,
            // SDL 的 Xbox 驱动将有线供电标为充电，电池档位也只是估计。
            SDL_POWERSTATE_CHARGING
                if self.power == PowerSource::Xbox && self.info.connection == Connection::Wired =>
            {
                Battery::NoBattery
            }
            SDL_POWERSTATE_ON_BATTERY | SDL_POWERSTATE_CHARGING | SDL_POWERSTATE_CHARGED => {
                match self.power_percent {
                    0..=100 if self.power == PowerSource::Xbox => {
                        Battery::Estimated(self.power_percent as u8)
                    }
                    0..=100 => Battery::Percent(self.power_percent as u8),
                    _ => Battery::UnknownLevel,
                }
            }
            _ => Battery::Unknown,
        }
    }

    fn layout(api: &Api, handle: NonNull<SDL_Gamepad>) -> (&'static DeviceDefinition, PowerSource) {
        let handle = handle.as_ptr();
        let kind = unsafe { (api.kind)(handle) };
        (
            identify_model(
                kind,
                unsafe { ((api.vendor)(handle), (api.product)(handle)) },
                |button| unsafe { (api.has_button)(handle, button) },
            ),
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
        self.power_percent = -1;
        self.power_state = unsafe { (api.power_info)(handle, &mut self.power_percent) };
        let touchpads = unsafe { (api.touchpads)(handle) };
        // 同一连接重载 SDL 映射时，保留仍在接触的槽位和最近按压区域。
        let previous = std::mem::take(&mut self.sample);
        for index in 0..SDL_GAMEPAD_BUTTON_COUNT.0 {
            let sdl = SDL_GamepadButton(index);
            if let Some(button) = input::button(sdl)
                && unsafe { (api.has_button)(handle, sdl) }
            {
                input::set_button(&mut self.sample, button, unsafe {
                    (api.button)(handle, sdl)
                });
            }
        }
        for index in 0..SDL_GAMEPAD_AXIS_COUNT.0 {
            let axis = SDL_GamepadAxis(index);
            if unsafe { (api.has_axis)(handle, axis) } {
                input::set_axis(&mut self.sample, axis, unsafe { (api.axis)(handle, axis) });
            }
        }
        for id in TouchpadId::ALL {
            let index = id as i32;
            if index >= touchpads {
                break;
            }
            let fingers = unsafe { (api.fingers)(handle, index) }.clamp(0, 2) as u8;
            if fingers == 0 {
                continue;
            }
            let press = self
                .info
                .model
                .touchpads
                .get(id as usize)
                .map_or_else(
                    || (touchpads == 1).then_some(GamepadButton::Touchpad),
                    |pad| pad.press,
                )
                .filter(|&button| self.sample.control(button).is_some());
            let capability = TouchpadCapability { fingers, press };
            let old = &previous.touchpads[id];
            let pad = &mut self.sample.touchpads[id];
            if old.capability.fingers == fingers {
                *pad = *old;
            }
            pad.capability = capability;
            let mut contacts = [None; 2];
            for (finger, slot) in contacts.iter_mut().enumerate().take(usize::from(fingers)) {
                let (mut down, mut x, mut y, mut pressure) = (false, 0.0, 0.0, 0.0);
                let read = unsafe {
                    (api.finger)(
                        handle,
                        index,
                        finger as i32,
                        &mut down,
                        &mut x,
                        &mut y,
                        &mut pressure,
                    )
                };
                if read && down {
                    *slot = Some(contact(
                        &mut self.next_contact,
                        old.contacts[finger],
                        x,
                        y,
                        pressure,
                    ));
                }
            }
            pad.update(contacts);
        }
        self.info.capabilities = self.sample.capabilities();
        for (sensor, target) in [
            (SDL_SENSOR_GYRO, &mut self.sample.gyro),
            (SDL_SENSOR_ACCEL, &mut self.sample.accel),
        ] {
            let mut values = [0.0; 3];
            if unsafe { (api.sensor)(handle, sensor, values.as_mut_ptr(), 3) } {
                *target = Some(values);
            }
        }
    }
}

/// 相同连接内的重采样和移动复用身份，手指离开后同槽再次按下才分配新身份。
fn contact(
    next: &mut u32,
    previous: Option<TouchpadContact>,
    x: f32,
    y: f32,
    pressure: f32,
) -> TouchpadContact {
    let id = previous.map_or_else(
        || {
            *next = next.wrapping_add(1);
            *next
        },
        |point| point.id,
    );
    TouchpadContact { id, x, y, pressure }
}
