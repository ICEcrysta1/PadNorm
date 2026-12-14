//! 动态加载官方 SDL3 ABI，运行库随函数表一起释放。
use std::ffi::CStr;
use std::ffi::c_char;
use std::ffi::c_void;
use std::io;
use std::path::Path;

use sdl3_sys::events::*;
use sdl3_sys::gamepad::*;
use sdl3_sys::hints::*;
use sdl3_sys::init::*;
use sdl3_sys::joystick::*;
use sdl3_sys::power::*;
use sdl3_sys::properties::*;
use sdl3_sys::sensor::*;
macro_rules! sdl_api {
    ($api:ident { $($field:ident: $symbol:ident($($arg:ty),*) $(-> $result:ty)?;)* }) => {
        pub(crate) struct $api {
            pub(crate) _library: libloading::Library,
            $(pub(crate) $field: unsafe extern "C" fn($($arg),*) $(-> $result)?,)*
        }

        impl $api {
            pub(crate) fn load(path: &Path) -> io::Result<Self> {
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
    properties: SDL_GetGamepadProperties(*mut SDL_Gamepad) -> SDL_PropertiesID;
    boolean: SDL_GetBooleanProperty(SDL_PropertiesID, *const c_char, bool) -> bool;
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
    pub(crate) fn error(&self) -> io::Error {
        // SDL_GetError 返回当前线程持有的非空 NUL 结尾字符串。
        io::Error::other(
            unsafe { CStr::from_ptr((self.error)()) }
                .to_string_lossy()
                .into_owned(),
        )
    }
}
