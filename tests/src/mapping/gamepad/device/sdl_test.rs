use super::*;

use padnorm_plugin_api::{Button, Stick, Trigger};

#[test]
fn sdl_reads_virtual_gamepad_hotplug_and_keeps_edges_in_order() {
    let mut sdl = Sdl::open(&Path::new(env!("PADNORM_RUNTIME_DIR")).join("SDL3.dll")).unwrap();
    let library = &sdl.api._library;
    let attach = unsafe {
        *library
            .get::<unsafe extern "C" fn(*const SDL_VirtualJoystickDesc) -> SDL_JoystickID>(
                b"SDL_AttachVirtualJoystick\0",
            )
            .unwrap()
    };
    let detach = unsafe {
        *library
            .get::<unsafe extern "C" fn(SDL_JoystickID) -> bool>(b"SDL_DetachVirtualJoystick\0")
            .unwrap()
    };
    let joystick = unsafe {
        *library
            .get::<unsafe extern "C" fn(*mut SDL_Gamepad) -> *mut SDL_Joystick>(
                b"SDL_GetGamepadJoystick\0",
            )
            .unwrap()
    };
    let set_button = unsafe {
        *library
            .get::<unsafe extern "C" fn(*mut SDL_Joystick, i32, bool) -> bool>(
                b"SDL_SetJoystickVirtualButton\0",
            )
            .unwrap()
    };
    let set_axis = unsafe {
        *library
            .get::<unsafe extern "C" fn(*mut SDL_Joystick, i32, i16) -> bool>(
                b"SDL_SetJoystickVirtualAxis\0",
            )
            .unwrap()
    };
    let descriptor = SDL_VirtualJoystickDesc {
        version: std::mem::size_of::<SDL_VirtualJoystickDesc>() as u32,
        r#type: SDL_JOYSTICK_TYPE_GAMEPAD.0 as u16,
        vendor_id: 0x054c,
        product_id: 0x0df2,
        naxes: SDL_GAMEPAD_AXIS_COUNT.0 as u16,
        nbuttons: SDL_GAMEPAD_BUTTON_COUNT.0 as u16,
        name: c"PadNorm Test Edge".as_ptr(),
        ..Default::default()
    };
    let id = unsafe { attach(&descriptor) };
    assert_ne!(id.0, 0, "{}", sdl.api.error());
    sdl.poll(|_| {}).unwrap();
    let pad = &sdl.pads[&id.0];
    assert_eq!(pad.status.model.unwrap().id, "dualsense_edge");
    assert!(!pad.status.name.is_empty());
    let joystick = unsafe { joystick(pad.handle.as_ptr()) };
    assert!(!joystick.is_null());

    let south = SDL_GAMEPAD_BUTTON_SOUTH.0;
    unsafe {
        assert!(set_button(joystick, south, true));
        (sdl.api.pump_events)();
        assert!(set_button(joystick, south, false));
        (sdl.api.pump_events)();
    }
    let mut edges = Vec::new();
    sdl.poll(|pad| {
        if pad.id == id.0 {
            let down = pad.input.raw.buttons[&Button::South].pressed;
            if edges.last() != Some(&down) {
                edges.push(down);
            }
        }
    })
    .unwrap();
    assert!(
        edges.windows(2).any(|pair| pair == [true, false]),
        "{edges:?}"
    );

    unsafe {
        assert!(set_axis(joystick, SDL_GAMEPAD_AXIS_LEFTY.0, i16::MIN));
        assert!(set_axis(
            joystick,
            SDL_GAMEPAD_AXIS_LEFT_TRIGGER.0,
            i16::MAX
        ));
        assert!(set_axis(
            joystick,
            SDL_GAMEPAD_AXIS_RIGHT_TRIGGER.0,
            i16::MIN
        ));
    }
    sdl.poll(|_| {}).unwrap();
    let state = &sdl.pads[&id.0].status.input.raw;
    assert_eq!(state.sticks[&Stick::Left].position[1], 1.0);
    assert_eq!(state.triggers[&Trigger::Left].value, 255);
    assert_eq!(state.triggers[&Trigger::Right].value, 0);

    assert!(unsafe { detach(id) });
    sdl.poll(|_| {}).unwrap();
    assert!(!sdl.pads.contains_key(&id.0));
}

#[test]
fn sdl_identifies_ds5_edge_and_xbox_without_assigning_unknown_models() {
    use crate::mapping::gamepad::{GamepadButton, device::models::DeviceKind};

    for (vendor, product, kind, model) in [
        (0x054c, 0x0ce6, SDL_GAMEPAD_TYPE_PS5, Some("dualsense_5")),
        (0x054c, 0x0df2, SDL_GAMEPAD_TYPE_PS5, Some("dualsense_edge")),
        (0x045e, 0x028e, SDL_GAMEPAD_TYPE_XBOX360, Some("xbox_360")),
        (0x057e, 0x2009, SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_PRO, None),
    ] {
        assert_eq!(
            discovery::model(vendor, product, kind).map(|model| model.id),
            model
        );
    }
    assert_eq!(
        input::button(
            SDL_GAMEPAD_BUTTON_LEFT_PADDLE2,
            Some(DeviceKind::DualSenseEdge)
        ),
        Some(GamepadButton::LeftFunction)
    );
    assert_eq!(input::button(SDL_GAMEPAD_BUTTON_MISC1, None), None);
}
