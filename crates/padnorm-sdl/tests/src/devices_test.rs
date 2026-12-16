use padnorm_gamepad::GamepadButton;
use padnorm_gamepad::PressSource;
use padnorm_gamepad::TouchpadAction;
use padnorm_gamepad::TouchpadSide;
use padnorm_gamepad::models::OutputKind;
use padnorm_plugin_api::Axis;
use padnorm_plugin_api::AxisInput;

use super::*;

struct VirtualDevices;
impl Discovery for VirtualDevices {
    fn resolve(&self, _: &str) -> Interface {
        Interface::Unknown
    }

    fn same_path(&self, left: &str, right: &str) -> bool {
        left.eq_ignore_ascii_case(right)
    }
}

#[test]
fn sdl_reads_virtual_gamepad_hotplug_and_keeps_edges_in_order() {
    let mut sdl = Gamepads::open(VirtualDevices).unwrap();
    let was_init = unsafe {
        *sdl.api
            ._library
            .get::<unsafe extern "C" fn(SDL_InitFlags) -> SDL_InitFlags>(b"SDL_WasInit\0")
            .unwrap()
    };
    assert_eq!(unsafe { was_init(SDL_INIT_GAMEPAD) }.0, 0);
    sdl.poll(|_, _| {}).unwrap();
    assert_eq!(unsafe { was_init(SDL_INIT_GAMEPAD) }.0, SDL_INIT_GAMEPAD.0);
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
    let get_joystick = unsafe {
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
        vendor_id: 0x2dc8,
        product_id: 0x6006,
        naxes: SDL_GAMEPAD_AXIS_COUNT.0 as u16,
        nbuttons: SDL_GAMEPAD_BUTTON_COUNT.0 as u16,
        name: c"PadNorm Test Gamepad".as_ptr(),
        ..Default::default()
    };
    // 标准手柄有扩展键，但缺少通常会有的 East。
    let id = unsafe {
        attach(&SDL_VirtualJoystickDesc {
            button_mask: !(1 << SDL_GAMEPAD_BUTTON_EAST.0),
            ..descriptor
        })
    };
    assert_ne!(id.0, 0, "{}", sdl.api.error());
    sdl.poll(|_, _| {}).unwrap();
    let pad = &sdl.pads[&id.0];
    let model = pad.info.model;
    assert_eq!(model.id, "standard_gamepad");
    assert!(!pad.info.can_takeover);
    assert_eq!(
        sdl.set_led(&pad.info.id, [1, 2, 3]).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
    assert!(!pad.info.name.is_empty());
    for button in GamepadButton::ALL {
        assert_eq!(
            pad.info.capabilities.supports(button.into()),
            button != GamepadButton::East,
            "{button:?}"
        );
    }
    assert!(pad.info.capabilities.has_axis(Axis::LeftStick));
    assert!(pad.info.capabilities.has_axis(Axis::RightTrigger));
    assert!(!pad.info.capabilities.supports(PressSource::Touchpad(
        TouchpadId::First.region(TouchpadSide::Left),
        TouchpadAction::Touch
    )));
    let joystick = unsafe { get_joystick(pad.handle.as_ptr()) };
    assert!(!joystick.is_null());
    let pressed = |button: SDL_GamepadButton| SDL_Event {
        gbutton: SDL_GamepadButtonEvent {
            r#type: SDL_EVENT_GAMEPAD_BUTTON_DOWN,
            which: id,
            button: button.0 as u8,
            down: true,
            ..Default::default()
        },
    };
    sdl.handle_event(&pressed(SDL_GAMEPAD_BUTTON_EAST), &mut |_, _| {
        panic!("未上报的按键不能进入采样")
    });
    sdl.handle_event(&pressed(SDL_GAMEPAD_BUTTON_MISC6), &mut |_, _| {});
    let raw = padnorm_plugin_api::RawInputSnapshot::from(&sdl.pads[&id.0].sample);
    assert!(raw.touchpads == [None; 2] && raw.gyro.is_none() && raw.accel.is_none());
    assert!(!raw.buttons.contains_key(&padnorm_plugin_api::Button::East));
    assert!(raw.buttons[&padnorm_plugin_api::Button::Misc6].pressed);

    // Xbox 有线充电期间百分比变化不影响显示，改为无线时要使用最后一次读数。
    let pad = sdl.pads.get_mut(&id.0).unwrap();
    pad.power = PowerSource::Xbox;
    pad.info.connection = Connection::Wired;
    for percent in [10, 70] {
        let event = SDL_Event {
            jbattery: SDL_JoyBatteryEvent {
                r#type: SDL_EVENT_JOYSTICK_BATTERY_UPDATED,
                which: id,
                state: SDL_POWERSTATE_CHARGING,
                percent,
                ..Default::default()
            },
        };
        sdl.handle_event(&event, &mut |_, _| panic!("电量事件不能触发映射"));
        assert_eq!(sdl.pads[&id.0].battery(), Battery::NoBattery);
    }
    let pad = sdl.pads.get_mut(&id.0).unwrap();
    pad.info.connection = Connection::Wireless;
    assert_eq!(pad.battery(), Battery::Estimated(70));
    pad.power_state = SDL_POWERSTATE_ON_BATTERY;
    assert_eq!(pad.battery(), Battery::Estimated(70));
    pad.power = PowerSource::Standard;
    for connection in [Connection::Wired, Connection::Wireless, Connection::Unknown] {
        pad.info.connection = connection;
        assert!(!pad.read_connection(&sdl.api));
        assert_eq!(pad.info.connection, connection);
    }

    let south = SDL_GAMEPAD_BUTTON_SOUTH.0;
    let path = format!("sdl:{}", id.0);
    let _ = sdl.take_update_count(&path);
    unsafe {
        assert!(set_button(joystick, south, true));
        (sdl.api.pump_events)();
        assert!(set_button(joystick, south, false));
        (sdl.api.pump_events)();
    }
    let mut edges = Vec::new();
    sdl.poll(|pad, input| {
        if pad.id == path {
            let down = input
                .control(GamepadButton::South)
                .unwrap_or_default()
                .pressed;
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
    assert_eq!(sdl.take_update_count(&path), None);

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
    let state = &sdl.pads[&id.0].sample;
    assert_eq!(
        state
            .control(Axis::LeftStick)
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
            .and_then(AxisInput::trigger),
        state.control(GamepadButton::LeftTrigger),
    );
    assert_eq!(state.control(GamepadButton::RightTrigger).unwrap().value, 0);
    assert_eq!(sdl.take_update_count(&path), None);
    // 空转不会生成实体更新，也不能把循环次数当作 Hz。
    for _ in 0..2300 {
        sdl.poll(|_, _| {}).unwrap();
    }
    assert_eq!(sdl.take_update_count(&path), None);

    assert!(unsafe { detach(id) });
    sdl.poll(|_, _| {}).unwrap();
    assert!(!sdl.pads.contains_key(&id.0));

    let touchpad = SDL_VirtualJoystickTouchpadDesc {
        nfingers: 2,
        ..Default::default()
    };
    let sensors = [SDL_SENSOR_GYRO, SDL_SENSOR_ACCEL].map(|sensor| SDL_VirtualJoystickSensorDesc {
        r#type: sensor,
        rate: 250.0,
    });
    unsafe extern "C" fn enable_sensors(_: *mut c_void, _: bool) -> bool {
        true
    }
    let edge = SDL_VirtualJoystickDesc {
        vendor_id: 0x054c,
        product_id: 0x0df2,
        name: c"PadNorm Test DualSense Edge".as_ptr(),
        ntouchpads: 1,
        nsensors: sensors.len() as u16,
        touchpads: &touchpad,
        sensors: sensors.as_ptr(),
        SetSensorsEnabled: Some(enable_sensors),
        ..descriptor
    };
    let id = unsafe { attach(&edge) };
    assert_ne!(id.0, 0);
    sdl.poll(|_, _| {}).unwrap();
    let pad = &sdl.pads[&id.0];
    assert_eq!(pad.info.model.id, "dualsense_edge");
    let joystick = unsafe { get_joystick(pad.handle.as_ptr()) };
    let library = &sdl.api._library;
    let touch = unsafe {
        *library
            .get::<unsafe extern "C" fn(*mut SDL_Joystick, i32, i32, bool, f32, f32, f32) -> bool>(
                b"SDL_SetJoystickVirtualTouchpad\0",
            )
            .unwrap()
    };
    let motion = unsafe {
        *library.get::<unsafe extern "C" fn(*mut SDL_Joystick, SDL_SensorType, u64, *const f32, i32) -> bool>(
            b"SDL_SendJoystickVirtualSensorData\0"
        ).unwrap()
    };
    let gyro = [0.5, -0.25, 1.0];
    let accel = [0.0, 9.8, 0.0];
    assert!(unsafe { touch(joystick, 0, 1, true, 0.75, 0.25, 1.0) });
    assert!(unsafe { motion(joystick, SDL_SENSOR_GYRO, 1, gyro.as_ptr(), 3) });
    assert!(unsafe { motion(joystick, SDL_SENSOR_ACCEL, 1, accel.as_ptr(), 3) });
    sdl.poll(|_, _| {}).unwrap();
    let sample = &sdl.pads[&id.0].sample;
    let raw = padnorm_plugin_api::RawInputSnapshot::from(sample);
    let first = raw.touchpads[0].unwrap().contacts[1].unwrap();
    assert_eq!(sample.touchpads.first.contacts, [None, Some(first)]);
    assert_eq!([first.x, first.y], [0.75, 0.25]);
    assert_eq!(raw.gyro, Some(gyro));
    assert_eq!(raw.accel, Some(accel));
    let path = format!("sdl:{}", id.0);
    // 接管和查询遵循发现后端的路径规则，不能改写清单里的原始路径。
    let alternate = path.to_ascii_uppercase();
    assert_eq!(sdl.sample(&alternate).unwrap().gyro, Some(gyro));
    assert_eq!(
        sdl.wait_for_input(&alternate, Duration::ZERO, false)
            .unwrap(),
        Some(())
    );
    assert_eq!(sdl.device(&alternate).unwrap().id, path);

    let revision = sdl.revision();
    for (state, percent, expected) in [
        (SDL_POWERSTATE_CHARGING, 0, Battery::Percent(0)),
        (SDL_POWERSTATE_CHARGED, 100, Battery::Percent(100)),
        (SDL_POWERSTATE_ON_BATTERY, -1, Battery::UnknownLevel),
        (SDL_POWERSTATE_ON_BATTERY, 101, Battery::UnknownLevel),
        (SDL_POWERSTATE_UNKNOWN, 0, Battery::Unknown),
        (SDL_POWERSTATE_NO_BATTERY, 100, Battery::NoBattery),
    ] {
        let event = SDL_Event {
            jbattery: SDL_JoyBatteryEvent {
                r#type: SDL_EVENT_JOYSTICK_BATTERY_UPDATED,
                which: id,
                state,
                percent,
                ..Default::default()
            },
        };
        let previous = sdl.pads[&id.0].battery();
        sdl.handle_event(&event, &mut |_, _| panic!("电量事件不能触发映射"));
        assert_eq!(sdl.revision(), revision);
        assert_eq!(
            sdl.inventory()
                .find(|(info, _)| info.id == path)
                .map(|(_, battery)| battery),
            Some(expected)
        );
        assert_eq!(
            sdl.take_battery_changes()
                .find(|(changed, _)| *changed == path),
            (previous != expected).then_some((path.as_str(), expected))
        );
    }

    // 触摸板与加速度事件独立更新，不依赖陀螺仪。
    assert!(unsafe { touch(joystick, 0, 0, true, 0.125, 0.5, 1.0) });
    assert!(unsafe { touch(joystick, 0, 1, true, 0.875, 0.75, 1.0) });
    assert!(unsafe { motion(joystick, SDL_SENSOR_ACCEL, 2, accel.as_ptr(), 3) });
    sdl.poll(|_, _| {}).unwrap();
    let current = |sdl: &Gamepads| {
        padnorm_plugin_api::RawInputSnapshot::from(&sdl.pads[&id.0].sample).touchpads[0].unwrap()
    };
    let both = current(&sdl);
    assert_eq!(both.contacts[1].unwrap().id, first.id);
    assert_eq!(both.contacts[0].unwrap().x, 0.125);
    assert!(both.contacts[0].unwrap().id > first.id);
    let remap = SDL_Event {
        gdevice: SDL_GamepadDeviceEvent {
            r#type: SDL_EVENT_GAMEPAD_REMAPPED,
            which: id,
            ..Default::default()
        },
    };
    sdl.handle_event(&remap, &mut |_, _| {});
    assert_eq!(current(&sdl), both);
    assert!(unsafe { touch(joystick, 0, 1, true, 0.25, 0.75, 1.0) });
    sdl.poll(|_, _| {}).unwrap();
    let moved = TouchpadContact {
        x: 0.25,
        y: 0.75,
        ..first
    };
    assert_eq!(current(&sdl).contacts, [both.contacts[0], Some(moved)]);
    assert!(unsafe { touch(joystick, 0, 0, false, 0.125, 0.5, 0.0) });
    sdl.poll(|_, _| {}).unwrap();
    assert_eq!(current(&sdl).contacts, [None, Some(moved)]);
    assert!(unsafe { touch(joystick, 0, 0, true, 0.125, 0.5, 1.0) });
    sdl.poll(|_, _| {}).unwrap();
    assert_ne!(
        current(&sdl).contacts[0].unwrap().id,
        both.contacts[0].unwrap().id
    );

    // 保持相同的传感器读值，新事件仍然传递给映射。
    assert!(unsafe { motion(joystick, SDL_SENSOR_GYRO, 3, gyro.as_ptr(), 3) });
    let mut sensor_updates = 0;
    sdl.poll(|info, sample| {
        if info.id == path {
            assert_eq!(sample.gyro, Some(gyro));
            sensor_updates += 1;
        }
    })
    .unwrap();
    assert!(sensor_updates > 0);

    // 各映射配置使用同一口径，每毫秒的一组连续传感器报告只计一次。
    let mut timestamp = sdl.pads[&id.0].last_input_timestamp;
    for &model in models::DEVICES {
        sdl.pads.get_mut(&id.0).unwrap().info.model = model;
        let _ = sdl.take_update_count(&path);
        for _ in 0..1000 {
            timestamp += 1_000_000;
            for event in [
                SDL_Event {
                    gbutton: SDL_GamepadButtonEvent {
                        r#type: SDL_EVENT_GAMEPAD_BUTTON_UP,
                        timestamp,
                        which: id,
                        button: SDL_GAMEPAD_BUTTON_SOUTH.0 as u8,
                        ..Default::default()
                    },
                },
                SDL_Event {
                    gaxis: SDL_GamepadAxisEvent {
                        r#type: SDL_EVENT_GAMEPAD_AXIS_MOTION,
                        timestamp,
                        which: id,
                        axis: SDL_GAMEPAD_AXIS_LEFTX.0 as u8,
                        ..Default::default()
                    },
                },
            ] {
                sdl.handle_event(&event, &mut |_, _| {});
            }
            for sensor in [SDL_SENSOR_GYRO, SDL_SENSOR_ACCEL] {
                let event = SDL_Event {
                    gsensor: SDL_GamepadSensorEvent {
                        r#type: SDL_EVENT_GAMEPAD_SENSOR_UPDATE,
                        timestamp,
                        which: id,
                        sensor: sensor.0,
                        ..Default::default()
                    },
                };
                sdl.handle_event(&event, &mut |_, _| {});
            }
        }
        assert_eq!(
            sdl.take_update_count(&alternate).map(NonZeroU32::get),
            Some(1000)
        );
        // 统计窗口清空后，重复或延迟的旧事件不能再次计数；更新完成通知也不是另一份报告。
        for event_timestamp in [timestamp, timestamp - 1] {
            let event = SDL_Event {
                gsensor: SDL_GamepadSensorEvent {
                    r#type: SDL_EVENT_GAMEPAD_SENSOR_UPDATE,
                    timestamp: event_timestamp,
                    which: id,
                    sensor: SDL_SENSOR_GYRO.0,
                    ..Default::default()
                },
            };
            sdl.handle_event(&event, &mut |_, _| {});
        }
        let completed = SDL_Event {
            gdevice: SDL_GamepadDeviceEvent {
                r#type: SDL_EVENT_GAMEPAD_UPDATE_COMPLETE,
                timestamp: timestamp + 1,
                which: id,
                ..Default::default()
            },
        };
        sdl.handle_event(&completed, &mut |_, _| panic!("完成通知不能触发映射"));
        assert_eq!(sdl.take_update_count(&path), None);
    }

    let library = &sdl.api._library;
    let get_hint = unsafe {
        *library
            .get::<unsafe extern "C" fn(*const c_char, bool) -> bool>(b"SDL_GetHintBoolean\0")
            .unwrap()
    };
    let revision = sdl.revision();
    let failure = sdl
        .with_closed(
            |error, reopened| {
                reopened.unwrap();
                error
            },
            || {
                assert_eq!(unsafe { was_init(SDL_INIT_GAMEPAD) }.0, 0);
                Err::<(), _>(io::Error::other("测试 USB 重枚举失败"))
            },
        )
        .unwrap_err();
    assert_eq!(failure.to_string(), "测试 USB 重枚举失败");
    assert_eq!(unsafe { was_init(SDL_INIT_GAMEPAD) }.0, SDL_INIT_GAMEPAD.0);
    assert!(unsafe { get_hint(SDL_HINT_JOYSTICK_ENHANCED_REPORTS, false) });
    assert!(!sdl.pads.contains_key(&id.0));
    assert!(sdl.revision() > revision);

    let id = unsafe { attach(&edge) };
    assert_ne!(id.0, 0);
    sdl.poll(|_, _| {}).unwrap();
    assert_eq!(sdl.pads[&id.0].info.model.id, "dualsense_edge");
    // 单板未知型号可以使用 SDL 点击键，明确声明仅轻触时不能覆盖该声明。
    static TOUCH_ONLY: DeviceDefinition = DeviceDefinition {
        touchpads: &[TouchpadCapability {
            fingers: 2,
            press: None,
        }],
        ..models::STANDARD_GAMEPAD
    };
    let pad = sdl.pads.get_mut(&id.0).unwrap();
    for (model, press) in [
        (&models::STANDARD_GAMEPAD, Some(GamepadButton::Touchpad)),
        (&TOUCH_ONLY, None),
    ] {
        pad.info.model = model;
        pad.read_state(&sdl.api);
        assert_eq!(pad.sample.touchpads.first.capability.press, press);
        assert_eq!(
            pad.info
                .capabilities
                .supports(GamepadButton::Touchpad.into()),
            press.is_none()
        );
        let raw = padnorm_plugin_api::RawInputSnapshot::from(&pad.sample);
        assert!(
            raw.buttons
                .contains_key(&padnorm_plugin_api::Button::TouchpadFirstWholeTouch)
        );
        assert_eq!(
            raw.buttons
                .contains_key(&padnorm_plugin_api::Button::TouchpadFirstRightPress),
            press.is_some()
        );
        assert_eq!(
            raw.buttons
                .contains_key(&padnorm_plugin_api::Button::Touchpad),
            press.is_none()
        );
    }
    // 保留连接 ID 时，重新映射事件也必须按当前控件能力重新识别。
    pad.info.model = &models::XBOX_360;
    pad.info.name = "Test Edge".into();
    let remapped = SDL_Event {
        gdevice: SDL_GamepadDeviceEvent {
            r#type: SDL_EVENT_GAMEPAD_REMAPPED,
            which: id,
            ..Default::default()
        },
    };
    sdl.handle_event(&remapped, &mut |device, _| {
        assert_eq!(device.model.id, "dualsense_edge");
        assert_eq!(device.name, "Test Edge");
    });
    assert_eq!(sdl.pads[&id.0].info.model.id, "dualsense_edge");
    assert!(unsafe { detach(id) });
    sdl.poll(|_, _| {}).unwrap();

    // 同一设备重新接入时，第二块板的槽位和按压历史从空状态开始。
    let boards = [SDL_VirtualJoystickTouchpadDesc {
        nfingers: 1,
        ..Default::default()
    }; 2];
    let dual = SDL_VirtualJoystickDesc {
        vendor_id: 0x28de,
        product_id: 0x1302,
        name: c"PadNorm Test Steam Controller".as_ptr(),
        ntouchpads: 2,
        touchpads: boards.as_ptr(),
        ..descriptor
    };
    for _ in 0..2 {
        let id = unsafe { attach(&dual) };
        assert_ne!(id.0, 0);
        sdl.poll(|_, _| {}).unwrap();
        let pad = &sdl.pads[&id.0];
        let joystick = unsafe { get_joystick(pad.handle.as_ptr()) };
        let caps = pad.info.capabilities;
        assert_eq!(caps.touchpads().count(), 2);
        assert_eq!(pad.info.model.id, "steam_controller");
        assert!(!caps.supports(GamepadButton::Misc2.into()));
        for board in TouchpadId::ALL {
            assert_eq!(pad.sample.touchpads[board].contacts, [None; 2]);
            assert!(unsafe { touch(joystick, board as i32, 0, true, 0.25, 0.75, 0.5) });
        }
        sdl.poll(|_, _| {}).unwrap();
        let before = sdl.pads[&id.0].sample.touchpads;
        assert_ne!(
            before.first.contacts[0].unwrap().id,
            before.second.contacts[0].unwrap().id
        );
        assert!(unsafe { touch(joystick, 1, 0, true, 0.25, 0.75, 0.875) });
        assert!(unsafe { touch(joystick, 0, 0, false, 0.25, 0.75, 0.0) });
        sdl.poll(|_, _| {}).unwrap();
        let after = sdl.pads[&id.0].sample.touchpads;
        assert_eq!(after.first.contacts, [None; 2]);
        let right = after.second.contacts[0].unwrap();
        assert_eq!(right.pressure, 0.875);
        assert_eq!(right.id, before.second.contacts[0].unwrap().id);
        let remap = SDL_Event {
            gdevice: SDL_GamepadDeviceEvent {
                r#type: SDL_EVENT_GAMEPAD_REMAPPED,
                which: id,
                ..Default::default()
            },
        };
        sdl.handle_event(&remap, &mut |_, _| {});
        assert_eq!(sdl.pads[&id.0].sample.touchpads, after);
        for (button, expected) in [
            (SDL_GAMEPAD_BUTTON_MISC2, [false, true]),
            (SDL_GAMEPAD_BUTTON_TOUCHPAD, [true, true]),
        ] {
            assert!(unsafe { set_button(joystick, button.0, true) });
            sdl.poll(|_, _| {}).unwrap();
            let sample = &sdl.pads[&id.0].sample;
            let raw = padnorm_plugin_api::RawInputSnapshot::from(sample);
            assert_eq!(raw.touchpads.map(|p| p.unwrap().pressed.unwrap()), expected);
            assert!(!raw.buttons.contains_key(&padnorm_plugin_api::Button::Misc2));
            assert!(
                !raw.buttons
                    .contains_key(&padnorm_plugin_api::Button::Touchpad)
            );
            let states = sample.press_states(
                caps,
                padnorm_gamepad::Touchpads {
                    first: true,
                    second: true,
                },
            );
            assert_eq!(
                TouchpadId::ALL.map(|id| states
                    [PressSource::Touchpad(id.region(TouchpadSide::Left), TouchpadAction::Press)]
                .pressed),
                expected
            );
        }
        assert!(unsafe { detach(id) });
        sdl.poll(|_, _| {}).unwrap();
        assert!(!sdl.pads.contains_key(&id.0));
    }
}

#[test]
fn sdl_selects_a_profile_for_compatible_and_standard_gamepads() {
    use OutputKind::*;
    assert_eq!(
        identify_model(SDL_GAMEPAD_TYPE_PS5, (0x054c, 0x0df2), |_| false),
        &models::DUALSENSE_EDGE
    );
    assert_eq!(
        identify_model(SDL_GAMEPAD_TYPE_PS5, (0x054c, 0x0ce6), |_| false),
        &models::DUALSENSE
    );
    for pid in 0x1302..=0x1305 {
        let model = identify_model(SDL_GAMEPAD_TYPE_STEAM, (0x28de, pid), |_| true);
        assert_eq!(model, &models::STEAM_CONTROLLER);
        assert_eq!(model.default_output, Xbox360);
    }
    for usb in [(0x28de, 0x1102), (0x28de, 0x1205), (0x045e, 0x1302)] {
        assert_eq!(
            identify_model(SDL_GAMEPAD_TYPE_STEAM, usb, |_| true),
            &models::STANDARD_GAMEPAD
        );
    }
    for (kind, extra_buttons, id, output) in [
        (
            SDL_GAMEPAD_TYPE_STANDARD,
            false,
            "standard_gamepad",
            Xbox360,
        ),
        (SDL_GAMEPAD_TYPE_UNKNOWN, false, "standard_gamepad", Xbox360),
        (SDL_GAMEPAD_TYPE_PS3, false, "dualsense", DualSense),
        (SDL_GAMEPAD_TYPE_PS4, false, "dualshock_4", DualShock4),
        (SDL_GAMEPAD_TYPE_PS5, false, "dualsense", DualSense),
        (SDL_GAMEPAD_TYPE_PS5, true, "dualsense_edge", DualSenseEdge),
        (SDL_GAMEPAD_TYPE_XBOX360, false, "xbox_360", Xbox360),
        (SDL_GAMEPAD_TYPE_XBOXONE, true, "xbox_one_s", Xbox360),
        (
            SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_PRO,
            false,
            "nintendo_switch_pro",
            NintendoSwitch2Pro,
        ),
        (
            SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_PRO,
            true,
            "nintendo_switch_2_pro",
            NintendoSwitch2Pro,
        ),
    ] {
        let model = identify_model(kind, (0, 0), |_| extra_buttons);
        assert_eq!(model.id, id);
        assert_eq!(models::find(id), Some(model));
        assert_eq!(model.default_output, output);
    }
    for button in [
        GamepadButton::Misc2,
        GamepadButton::LeftPaddle1,
        GamepadButton::RightPaddle1,
    ] {
        assert!(
            !models::NINTENDO_SWITCH_PRO
                .input_capabilities()
                .supports(button.into())
        );
        assert!(
            models::NINTENDO_SWITCH_2_PRO
                .input_capabilities()
                .supports(button.into())
        );
    }
    for (button, control) in [
        (SDL_GAMEPAD_BUTTON_MISC1, GamepadButton::Misc1),
        (SDL_GAMEPAD_BUTTON_MISC2, GamepadButton::Misc2),
        (SDL_GAMEPAD_BUTTON_MISC3, GamepadButton::Misc3),
        (SDL_GAMEPAD_BUTTON_MISC4, GamepadButton::Misc4),
        (SDL_GAMEPAD_BUTTON_MISC5, GamepadButton::Misc5),
        (SDL_GAMEPAD_BUTTON_MISC6, GamepadButton::Misc6),
        (SDL_GAMEPAD_BUTTON_TOUCHPAD, GamepadButton::Touchpad),
        (SDL_GAMEPAD_BUTTON_LEFT_PADDLE1, GamepadButton::LeftPaddle1),
        (
            SDL_GAMEPAD_BUTTON_RIGHT_PADDLE1,
            GamepadButton::RightPaddle1,
        ),
        (SDL_GAMEPAD_BUTTON_LEFT_PADDLE2, GamepadButton::LeftPaddle2),
        (
            SDL_GAMEPAD_BUTTON_RIGHT_PADDLE2,
            GamepadButton::RightPaddle2,
        ),
    ] {
        assert_eq!(input::button(button), Some(control));
    }
}
