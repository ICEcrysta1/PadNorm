use super::*;

use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::Mapper;
use crate::mapping::gamepad::outputs::xbox;
use crate::settings::profile::Profile;

#[test]
fn sdl_reads_virtual_gamepad_hotplug_and_keeps_edges_in_order() {
    let path = Path::new(env!("PADNORM_RUNTIME_DIR")).join("SDL3.dll");
    let mut sdl = Sdl::open(&path).unwrap();
    let mut hid = super::super::sdl_hid::HidBackend::load(&path).unwrap();
    assert!(hid.devices(None).0.iter().all(|device| device.can_takeover));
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
        vendor_id: 0x045e,
        product_id: 0x028e,
        naxes: SDL_GAMEPAD_AXIS_COUNT.0 as u16,
        nbuttons: SDL_GAMEPAD_BUTTON_COUNT.0 as u16,
        name: c"PadNorm Test Xbox".as_ptr(),
        ..Default::default()
    };
    let id = unsafe { attach(&descriptor) };
    assert_ne!(id.0, 0, "{}", sdl.api.error());
    sdl.poll(|_, _| {}).unwrap();
    let pad = &sdl.pads[&id.0];
    let model = pad.info.model.unwrap();
    assert_eq!(model.id, "xbox_360");
    assert!(!pad.info.can_takeover);
    assert!(!pad.info.name.is_empty());
    use crate::mapping::gamepad::Axis;
    use crate::mapping::gamepad::PressSource;
    use crate::mapping::gamepad::TouchpadAction;
    use crate::mapping::gamepad::TouchpadSide;
    assert!(pad.info.capabilities.supports(GamepadButton::South.into()));
    assert!(pad.info.capabilities.has_axis(Axis::LeftStick));
    assert!(pad.info.capabilities.has_axis(Axis::RightTrigger));
    assert!(!pad.info.capabilities.supports(PressSource::Touchpad(
        TouchpadSide::Left,
        TouchpadAction::Touch
    )));
    let capabilities = pad.info.capabilities;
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
    let mut profile = Profile::for_device(model);
    profile.layers[0]
        .buttons
        .get_mut(&GamepadButton::South)
        .unwrap()
        .target = GamepadButton::East.into();
    let mut mapper = Mapper::new(profile, capabilities, Default::default());
    sdl.poll(|pad, input| {
        if pad.id == format!("sdl:{}", id.0) {
            let down = input
                .raw
                .control(GamepadButton::South)
                .unwrap_or_default()
                .pressed;
            let report = xbox::OutputReport::from_mapped(&mapper.apply(input.clone(), &[]));
            assert_eq!(report.buttons & xbox::mask(GamepadButton::South), 0);
            assert_eq!(report.buttons & xbox::mask(GamepadButton::East) != 0, down);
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
    sdl.poll(|_, _| {}).unwrap();
    let state = &sdl.pads[&id.0].input.raw;
    assert_eq!(
        state
            .control(crate::mapping::gamepad::Axis::LeftStick)
            .unwrap()
            .stick()
            .unwrap()
            .position[1],
        1.0
    );
    assert_eq!(
        state.control(GamepadButton::LeftTrigger).unwrap().value,
        255
    );
    assert_eq!(
        state
            .control(Axis::LeftTrigger)
            .and_then(crate::mapping::gamepad::AxisInput::trigger),
        state.control(GamepadButton::LeftTrigger),
    );
    assert_eq!(state.control(GamepadButton::RightTrigger).unwrap().value, 0);

    assert!(unsafe { detach(id) });
    sdl.poll(|_, _| {}).unwrap();
    assert!(!sdl.pads.contains_key(&id.0));
}

#[test]
fn sdl_identifies_ds5_edge_and_xbox_without_assigning_unknown_models() {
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
    assert_eq!(input::button(SDL_GAMEPAD_BUTTON_MISC1), None);
}
