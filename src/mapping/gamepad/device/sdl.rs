//! SDL 生命周期、热插拔和有序的实体控件事件。

use std::{
    collections::BTreeMap,
    ffi::{CStr, c_char, c_void},
    io,
    mem::MaybeUninit,
    path::Path,
    ptr::{NonNull, null_mut},
};

use sdl3_sys::{events::*, gamepad::*, hints::*, init::*, joystick::*};

use super::runtime::{Connection, DeviceStatus};
use crate::mapping::gamepad::{Input, discovery, inputs::sdl as input};

macro_rules! sdl_api {
    ($($field:ident: $symbol:ident($($arg:ty),*) $(-> $result:ty)?;)*) => {
        struct Api {
            _library: libloading::Library,
            $($field: unsafe extern "C" fn($($arg),*) $(-> $result)?,)*
        }

        impl Api {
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

sdl_api! {
    set_main_ready: SDL_SetMainReady();
    init: SDL_Init(SDL_InitFlags) -> bool;
    quit: SDL_Quit();
    set_hint: SDL_SetHint(*const c_char, *const c_char) -> bool;
    error: SDL_GetError() -> *const c_char;
    free: SDL_free(*mut c_void);
    pump_events: SDL_PumpEvents();
    peep_events: SDL_PeepEvents(*mut SDL_Event, i32, SDL_EventAction, u32, u32) -> i32;
    gamepads: SDL_GetGamepads(*mut i32) -> *mut SDL_JoystickID;
    open: SDL_OpenGamepad(SDL_JoystickID) -> *mut SDL_Gamepad;
    close: SDL_CloseGamepad(*mut SDL_Gamepad);
    name: SDL_GetGamepadName(*mut SDL_Gamepad) -> *const c_char;
    vendor: SDL_GetGamepadVendor(*mut SDL_Gamepad) -> u16;
    product: SDL_GetGamepadProduct(*mut SDL_Gamepad) -> u16;
    kind: SDL_GetGamepadType(*mut SDL_Gamepad) -> SDL_GamepadType;
    connection: SDL_GetGamepadConnectionState(*mut SDL_Gamepad) -> SDL_JoystickConnectionState;
    has_button: SDL_GamepadHasButton(*mut SDL_Gamepad, SDL_GamepadButton) -> bool;
    button: SDL_GetGamepadButton(*mut SDL_Gamepad, SDL_GamepadButton) -> bool;
    has_axis: SDL_GamepadHasAxis(*mut SDL_Gamepad, SDL_GamepadAxis) -> bool;
    axis: SDL_GetGamepadAxis(*mut SDL_Gamepad, SDL_GamepadAxis) -> i16;
    touchpads: SDL_GetNumGamepadTouchpads(*mut SDL_Gamepad) -> i32;
    fingers: SDL_GetNumGamepadTouchpadFingers(*mut SDL_Gamepad, i32) -> i32;
    finger: SDL_GetGamepadTouchpadFinger(*mut SDL_Gamepad, i32, i32, *mut bool, *mut f32, *mut f32, *mut f32) -> bool;
}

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
    pads: BTreeMap<u32, Pad>,
    // 打开失败的设备仍在 SDL 清单中。其它设备照常读入，热插拔时重新尝试。
    open_errors: BTreeMap<u32, String>,
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/device/sdl_test.rs"]
mod tests;

impl Sdl {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let api = Api::load(path).map_err(|error| {
            io::Error::other(i18n!(err_device_sdl_load, path.display(), error = error))
        })?;
        unsafe {
            // PadNorm 的窗口使用 Iced。此线程负责 SDL 的初始化、消息泵和清理。
            (api.set_main_ready)();
            (api.set_hint)(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1".as_ptr());
            if !(api.init)(SDL_INIT_GAMEPAD) {
                let error = api.error();
                (api.quit)();
                return Err(error);
            }
        }
        let mut sdl = Self {
            api,
            pads: BTreeMap::new(),
            open_errors: BTreeMap::new(),
        };
        let mut count = 0;
        let devices = NonNull::new(unsafe { (sdl.api.gamepads)(&mut count) })
            .ok_or_else(|| sdl.api.error())?;
        // 游戏手柄 ID 数组由 SDL 分配，复制后立即交回。
        let ids = unsafe { std::slice::from_raw_parts(devices.as_ptr(), count as usize) }.to_vec();
        unsafe { (sdl.api.free)(devices.as_ptr().cast()) };
        for id in ids {
            sdl.connect(id);
        }
        Ok(sdl)
    }

    pub(super) fn devices(&self) -> impl Iterator<Item = &DeviceStatus> {
        self.pads.values().map(|pad| &pad.status)
    }

    pub(super) fn discovery_error(&self) -> Option<&str> {
        self.open_errors.values().next().map(String::as_str)
    }

    fn connect(&mut self, id: SDL_JoystickID) {
        if self.pads.contains_key(&id.0) {
            return;
        }
        let Some(handle) = NonNull::new(unsafe { (self.api.open)(id) }) else {
            self.open_errors.insert(id.0, self.api.error().to_string());
            return;
        };
        let mut pad = Pad {
            handle,
            status: DeviceStatus {
                id: id.0,
                name: String::new(),
                model: None,
                connection: Connection::Unknown,
                input: Input::default(),
            },
            contacts: BTreeMap::new(),
        };
        pad.read_state(&self.api);
        self.open_errors.remove(&id.0);
        self.pads.insert(id.0, pad);
    }

    pub(super) fn poll(&mut self, mut on_input: impl FnMut(&DeviceStatus)) -> io::Result<()> {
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

    fn handle_event(&mut self, event: &SDL_Event, on_input: &mut impl FnMut(&DeviceStatus)) {
        let kind = SDL_EventType(unsafe { event.r#type });
        match kind {
            SDL_EVENT_GAMEPAD_ADDED => self.connect(unsafe { event.gdevice.which }),
            SDL_EVENT_GAMEPAD_REMOVED => {
                let id = unsafe { event.gdevice.which.0 };
                self.open_errors.remove(&id);
                if let Some(pad) = self.pads.remove(&id) {
                    unsafe { (self.api.close)(pad.handle.as_ptr()) };
                }
            }
            SDL_EVENT_GAMEPAD_REMAPPED => {
                let id = unsafe { event.gdevice.which };
                if let Some(pad) = self.pads.get_mut(&id.0) {
                    pad.read_state(&self.api);
                    on_input(&pad.status);
                } else {
                    self.connect(id);
                }
            }
            SDL_EVENT_GAMEPAD_BUTTON_DOWN | SDL_EVENT_GAMEPAD_BUTTON_UP => {
                let button = unsafe { event.gbutton };
                if let Some(pad) = self.pads.get_mut(&button.which.0)
                    && let Some(control) = input::button(
                        SDL_GamepadButton(i32::from(button.button)),
                        pad.status.model.map(|model| model.kind),
                    )
                {
                    input::set_button(&mut pad.status.input, control, button.down);
                    on_input(&pad.status);
                }
            }
            SDL_EVENT_GAMEPAD_AXIS_MOTION => {
                let axis = unsafe { event.gaxis };
                if let Some(pad) = self.pads.get_mut(&axis.which.0) {
                    input::set_axis(
                        &mut pad.status.input,
                        SDL_GamepadAxis(i32::from(axis.axis)),
                        axis.value,
                    );
                    on_input(&pad.status);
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
                        pad.contacts.insert(contact, usize::from(touch.x >= 0.5));
                    }
                    pad.update_touch();
                    on_input(&pad.status);
                }
            }
            _ => {}
        }
    }
}

impl Drop for Sdl {
    fn drop(&mut self) {
        for pad in self.pads.values() {
            unsafe { (self.api.close)(pad.handle.as_ptr()) };
        }
        unsafe { (self.api.quit)() };
    }
}

struct Pad {
    handle: NonNull<SDL_Gamepad>,
    status: DeviceStatus,
    contacts: BTreeMap<(i32, i32), usize>,
}

impl Pad {
    fn read_state(&mut self, api: &Api) {
        let handle = self.handle.as_ptr();
        self.status.model = unsafe {
            discovery::model(
                (api.vendor)(handle),
                (api.product)(handle),
                (api.kind)(handle),
            )
        };
        self.status.name = NonNull::new(unsafe { (api.name)(handle) }.cast_mut()).map_or_else(
            || i18n!(device_sdl_unknown_model).to_owned(),
            |name| {
                unsafe { CStr::from_ptr(name.as_ptr()) }
                    .to_string_lossy()
                    .into_owned()
            },
        );
        self.status.connection = match unsafe { (api.connection)(handle) } {
            SDL_JOYSTICK_CONNECTION_WIRED => Connection::Wired,
            SDL_JOYSTICK_CONNECTION_WIRELESS => Connection::Wireless,
            _ => Connection::Unknown,
        };
        let mut state = Input::default();
        for index in 0..SDL_GAMEPAD_BUTTON_COUNT.0 {
            let sdl = SDL_GamepadButton(index);
            if let Some(button) = input::button(sdl, self.status.model.map(|model| model.kind))
                && unsafe { (api.has_button)(handle, sdl) }
            {
                input::set_button(&mut state, button, unsafe { (api.button)(handle, sdl) });
            }
        }
        for index in 0..SDL_GAMEPAD_AXIS_COUNT.0 {
            let axis = SDL_GamepadAxis(index);
            if unsafe { (api.has_axis)(handle, axis) } {
                input::set_axis(&mut state, axis, unsafe { (api.axis)(handle, axis) });
            }
        }
        self.status.input = state;
        self.contacts.clear();
        for touchpad in 0..unsafe { (api.touchpads)(handle) } {
            for finger in 0..unsafe { (api.fingers)(handle, touchpad) } {
                let (mut down, mut x) = (false, 0.0);
                let read = unsafe {
                    (api.finger)(
                        handle,
                        touchpad,
                        finger,
                        &mut down,
                        &mut x,
                        null_mut(),
                        null_mut(),
                    )
                };
                if read && down {
                    self.contacts
                        .insert((touchpad, finger), usize::from(x >= 0.5));
                }
            }
        }
        self.update_touch();
    }

    fn update_touch(&mut self) {
        self.status.input.touched =
            [0, 1].map(|side| self.contacts.values().any(|value| *value == side));
    }
}
