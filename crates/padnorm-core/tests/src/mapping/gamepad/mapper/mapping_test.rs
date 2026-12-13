#![expect(clippy::disallowed_macros, reason = "测试输出截图、性能或失败诊断")]
#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::collections::BTreeMap;

use padnorm_gamepad::models::DeviceDefinition;
use padnorm_viiper::test_support::OutputReport as XboxReport;

use super::*;
use crate::mapping::StickConfig;
use crate::mapping::gamepad::outputs::tests::DualSenseReport as DsReport;
use crate::mapping::gamepad::outputs::tests::dualsense_input;
use crate::mapping::gamepad::outputs::tests::encode_dualsense;
use crate::mapping::gamepad::outputs::tests::xbox_input;
use crate::settings::profile::PluginSlot;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TestReport {
    DualSense(DsReport),
    Xbox(XboxReport),
}

impl TestReport {
    fn input(self, controls: &[GamepadButton]) -> Input {
        self.read(controls, &mut Default::default())
    }

    fn read(
        self,
        controls: &[GamepadButton],
        touchpad: &mut padnorm_gamepad::inputs::Touchpad,
    ) -> Input {
        match self {
            Self::DualSense(report) => dualsense_input(&report, controls, touchpad),
            Self::Xbox(report) => xbox_input(&report),
        }
    }

    fn encode(self, controls: &[GamepadButton], output: &GamepadOutput) -> Self {
        match self {
            Self::DualSense(report) => Self::DualSense(encode_dualsense(&report, controls, output)),
            Self::Xbox(_) => Self::Xbox(XboxReport::from_mapped(output)),
        }
    }
}

pub(crate) struct ReportMapper {
    mapper: Mapper,
    input_buttons: &'static [GamepadButton],
    output_buttons: &'static [GamepadButton],
    last: Option<TestReport>,
    touchpad: padnorm_gamepad::inputs::Touchpad,
    contributions: Vec<padnorm_plugin_api::OutputFrame>,
}

impl ReportMapper {
    fn new(profile: Profile, device: &DeviceDefinition, registry: Arc<Registry>) -> Self {
        Self {
            mapper: Mapper::new(profile, device.input_capabilities(), registry),
            input_buttons: device.input_buttons,
            output_buttons: device.default_output.output_buttons(),
            last: None,
            touchpad: Default::default(),
            contributions: Vec::new(),
        }
    }

    pub(crate) fn apply(&mut self, report: &TestReport) -> TestReport {
        let input = report.read(self.input_buttons, &mut self.touchpad);
        self.apply_input(*report, input)
    }

    fn apply_input(&mut self, report: TestReport, input: Input) -> TestReport {
        self.last = Some(report);
        report.encode(
            self.output_buttons,
            &self.mapper.apply(input, &self.contributions),
        )
    }

    pub(crate) fn remix(&mut self) -> TestReport {
        self.last
            .unwrap()
            .encode(self.output_buttons, &self.mapper.remix(&self.contributions))
    }
}

impl std::ops::Deref for ReportMapper {
    type Target = Mapper;
    fn deref(&self) -> &Self::Target {
        &self.mapper
    }
}

impl std::ops::DerefMut for ReportMapper {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.mapper
    }
}

impl Mapper {
    pub(crate) fn apply_test_at(
        &mut self,
        input: Input,
        now: Duration,
        contributions: &[padnorm_plugin_api::OutputFrame],
    ) -> GamepadOutput {
        self.apply_at(input, now, contributions)
    }
}

#[test]
fn live_buttons_follow_sdl_capabilities_across_remaps() {
    use GamepadButton::*;

    let mut input = Input::default();
    for button in [DpadUp, DpadDown, Misc2, Touchpad, LeftPaddle2] {
        input.raw.set_control(
            button,
            ButtonState {
                pressed: true,
                value: 255,
            },
        );
    }
    let device = &padnorm_gamepad::models::STANDARD;
    let mut profile = Profile::for_device(device);
    let layer = &mut profile.layers[0];
    layer.binding_mut(Misc2).unwrap().target = South.into();
    layer.binding_mut(Touchpad).unwrap().target = East.into();
    layer.touchpad.whole.press = Some(ButtonBinding::identity(West));
    layer.touchpad.left.touch = Some(ButtonBinding::identity(North));
    let mut mapper = Mapper::new(
        profile.clone(),
        input.raw.capabilities(false),
        Arc::default(),
    );
    let output = mapper.apply(input, &[]);
    assert!(output.button(South).pressed);
    assert!(output.button(East).pressed);
    assert!(!output.button(West).pressed);
    assert!(output.button(LeftPaddle2).pressed);
    mapper.set_input_capabilities(input.raw.capabilities(true));
    let output = mapper.apply(input, &[]);
    assert!(!output.button(East).pressed);
    assert!(output.button(West).pressed);
    assert!(!output.button(Touchpad).pressed);
    profile.touchpad_split = true;
    mapper.replace(profile);
    let output = mapper.apply(input, &[]);
    assert!(!output.button(East).pressed);
    assert!(!output.button(West).pressed);
    assert!(output.button(Touchpad).pressed);
    let mut touch_only = Input::default();
    touch_only.touchpad.update([[0.25, 0.5]]);
    mapper.set_input_capabilities(touch_only.raw.capabilities(true));
    let output = mapper.apply(touch_only, &[]);
    assert!(output.button(North).pressed);
    assert!(!output.button(Touchpad).pressed);
    mapper.set_input_capabilities(InputCapabilities::new([DpadUp, DpadDown], [], false));
    let output = mapper.apply(input, &[]);
    assert!(!output.button(South).pressed);
    assert!(!output.button(East).pressed);
    assert!(!output.button(LeftPaddle2).pressed);
    assert!(output.button(DpadUp).pressed && output.button(DpadDown).pressed);

    let mut profile = Profile::for_device(device);
    let shift = ButtonBinding {
        toggle: true,
        ..ButtonBinding::identity(Target::System {
            system: system::Button::Shift1,
        })
    };
    profile.touchpad_split = true;
    for (button, capabilities) in [
        (Misc2, InputCapabilities::default()),
        (Touchpad, input.raw.capabilities(true)),
    ] {
        let mut profile = profile.clone();
        *profile.layers[0].binding_mut(button).unwrap() = shift.clone();
        let mut mapper = Mapper::new(profile, input.raw.capabilities(false), Arc::default());
        mapper.apply(input, &[]);
        mapper.apply(Input::default(), &[]);
        assert_eq!(mapper.state.shifts.layer, 1);
        mapper.set_input_capabilities(capabilities);
        mapper.apply(Input::default(), &[]);
        assert_eq!(mapper.state.shifts.layer, 0);
    }
}

#[test]
fn reload_uses_the_same_registry_and_device_capabilities() {
    let device = padnorm_gamepad::models::DEVICES[0];
    let mut registry = Registry::default();
    registry
        .register(serde_saphyr::from_str(
            "id: reload_probe\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: Reload}\nbuttons: [{id: action, name: {en: Action}}]\nsticks: [{id: aim, name: {en: Aim}}]\n",
        ).unwrap())
        .unwrap();
    let plugin = registry.button_targets()[0].clone();
    let stick = registry.sticks()[0].clone();
    let capabilities =
        InputCapabilities::new([GamepadButton::South, GamepadButton::Touchpad], [], true);
    let mut profile = Profile::for_device(device);
    let mut mapper = Mapper::new(profile.clone(), capabilities, Arc::new(registry));
    let layer = &mut profile.layers[0];
    layer.binding_mut(GamepadButton::Touchpad).unwrap().target = Target::Plugin {
        plugin: plugin.clone(),
    };
    layer.edit_axis(Axis::LeftStick).stick_mut().plugin = Some(stick);
    mapper.replace(profile.clone());
    assert!(mapper.take_invalidated_plugins().is_empty());
    let mut input = Input::default();
    for button in [
        GamepadButton::South,
        GamepadButton::East,
        GamepadButton::Touchpad,
    ] {
        input.raw.set_control(
            button,
            ButtonState {
                pressed: true,
                value: 255,
            },
        );
    }
    input.raw.set_control(
        Axis::LeftStick,
        AxisInput::Stick(padnorm_plugin_api::StickInput {
            position: [0.5, 0.0],
        }),
    );
    let output = mapper.apply(input, &[]);
    assert!(output.button(GamepadButton::South).pressed);
    assert!(output.button(GamepadButton::Touchpad).pressed);
    assert_eq!(output.stick(Axis::LeftStick).position, [0.0; 2]);
    assert!(mapper.plugin_inputs()[0].sources.is_empty());
    profile.layers[0]
        .binding_mut(GamepadButton::South)
        .unwrap()
        .target = Target::Plugin { plugin };

    mapper.replace(profile);

    assert_eq!(mapper.take_invalidated_plugins(), BTreeSet::from([0]));
    let output = mapper.reapply(&[]).unwrap();
    assert!(output.button(GamepadButton::South).pressed);
    assert_eq!(output.button(GamepadButton::East), ButtonState::default());
}

#[test]
#[cfg(padnorm_desktop)]
fn disabled_plugins_skip_input_frame_construction() {
    use crate::plugins::Registry;
    let mut registry = Registry::default();
    registry
        .register(serde_saphyr::from_str("id: skip\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 停用}\nbuttons: [{id: action, name: {en: 动作}}]\nsticks: [{id: axis, name: {en: 摇杆}}]\ntriggers: [{id: pedal, name: {en: 扳机}}]\n").unwrap())
        .unwrap();
    let guid = registry.manifests()[0].guid.clone();
    let device = padnorm_gamepad::models::DEVICES[0];
    let mut profile = Profile::for_device(device);
    let layer = &mut profile.layers[0];
    layer.binding_mut(GamepadButton::South).unwrap().target = Target::Plugin {
        plugin: registry.button_targets()[0].clone(),
    };
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
        .stick_mut()
        .plugin = Some(registry.sticks()[0].clone());
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .plugin = Some(registry.triggers()[0].clone());
    let mut mapper = Mapper::new(
        profile,
        device.input_capabilities(),
        Arc::new(registry.clone()),
    );
    let mut input = Input::default();
    input.raw.set_control(
        GamepadButton::South,
        ButtonState {
            pressed: true,
            value: 255,
        },
    );
    input.raw.set_control(
        GamepadButton::LeftTrigger,
        ButtonState {
            pressed: true,
            value: 128,
        },
    );
    input.raw.set_control(
        Axis::LeftStick,
        AxisInput::Stick(padnorm_plugin_api::StickInput {
            position: [0.5, 0.0],
        }),
    );
    mapper.apply(input, &[]);
    let frames = mapper.plugin_inputs();
    assert!(frames[0].frame.controls.buttons.contains_key("action"));
    assert!(frames[0].sources.contains_key("action"));
    assert!(frames[0].curves.contains_key("axis"));
    assert!(frames[0].curves.contains_key("pedal"));
    // 停用后即使仍被绑定引用且有实体输入，占位帧也不得被写入任何动态数据，
    // 否则其变化会击穿逐帧比较门控，让启用插件白收重复输入。
    registry.preferences.entry(guid).or_default().enabled = false;
    mapper.set_plugin_registry(std::sync::Arc::new(registry));
    mapper.apply(input, &[]);
    let frames = mapper.plugin_inputs();
    assert_eq!(frames[0], crate::plugins::PluginInput::default());
}

#[test]
fn unavailable_plugin_bindings_leave_other_mappings_and_plugins_running() {
    use padnorm_plugin_api::Button;
    use padnorm_plugin_api::OutputFrame;
    use padnorm_plugin_api::StickContribution;
    use padnorm_plugin_api::TriggerContribution;

    use crate::plugins::Registry;
    let mut registry = Registry::default();
    registry.register(serde_saphyr::from_str("id: healthy\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 正常插件}\nbuttons: [{id: action, name: {en: 动作}}]\nsticks: [{id: assist, name: {en: 摇杆}}]\ntriggers: [{id: trigger, name: {en: 扳机}}]\n").unwrap()).unwrap();
    let registry = Box::leak(Box::new(registry));
    let missing: Target =
        serde_saphyr::from_str("{plugin: {plugin: __failed_plugin__, id: button}}").unwrap();
    let missing_stick: crate::plugins::StickTarget =
        serde_saphyr::from_str("{plugin: __failed_plugin__, id: axis}").unwrap();
    let missing_trigger: crate::plugins::TriggerTarget =
        serde_saphyr::from_str("{plugin: __failed_plugin__, id: trigger}").unwrap();
    for device in padnorm_gamepad::models::DEVICES {
        let mut profile = Profile::for_device(device);
        let (south, east) = (GamepadButton::South, GamepadButton::East);
        let layer = &mut profile.layers[0];
        layer.binding_mut(south).unwrap().target = missing.clone();
        layer.binding_mut(east).unwrap().target = Target::Plugin {
            plugin: registry.button_targets()[0].clone(),
        };
        layer
            .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick_mut()
            .plugin = Some(missing_stick.clone());
        layer
            .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
            .trigger_mut()
            .plugin = Some(missing_trigger.clone());
        layer
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .plugin = Some(registry.sticks()[0].clone());
        layer
            .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger_mut()
            .plugin = Some(registry.triggers()[0].clone());
        layer
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .inner_deadzone = 10.0;
        layer
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .sensitivity = 2.0;
        layer
            .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger_mut()
            .inner_deadzone = 20.0;
        let input = if !device.input_capabilities().has_touchpad() {
            TestReport::Xbox(XboxReport {
                buttons: 0x5000,
                left_stick: [1000, -2000],
                left_trigger: 50,
                ..Default::default()
            })
        } else {
            let mut bytes = [0; 64];
            bytes[0] = 1;
            bytes[1..5].copy_from_slice(&[160, 96, 128, 128]);
            bytes[5] = 50;
            bytes[8] = 0x38;
            TestReport::DualSense(DsReport::from_bytes(bytes).unwrap())
        };
        let read = |report: &TestReport| {
            padnorm_plugin_api::InputState::from(report.input(device.input_buttons).raw)
        };
        let raw = read(&input);
        let mut mapper = ReportMapper::new(profile, device, std::sync::Arc::new(registry.clone()));
        mapper.apply(&input);
        let frames = mapper.plugin_inputs();
        assert_eq!(frames.len(), 1);
        assert!(!frames[0].frame.controls.buttons["action"].pressed);
        assert_eq!(frames[0].frame.controls.sticks.len(), 1);
        assert_eq!(frames[0].frame.controls.triggers.len(), 1);
        mapper.contributions = vec![OutputFrame {
            buttons: BTreeMap::from([(
                "action".into(),
                ButtonState {
                    pressed: true,
                    value: 255,
                },
            )]),
            sticks: BTreeMap::from([(
                "assist".into(),
                StickContribution {
                    position: [0.25, 0.0],
                    ..Default::default()
                },
            )]),
            triggers: BTreeMap::from([(
                "trigger".into(),
                TriggerContribution {
                    delta: 160.0,
                    ..Default::default()
                },
            )]),
        }];
        let mapped = read(&mapper.remix());
        assert!(mapped.buttons[&Button::South].pressed);
        assert!(mapped.buttons[&Button::East].pressed);
        assert!(mapped.buttons[&Button::West].pressed);
        assert_eq!(mapped.axes[&Axis::LeftStick], raw.axes[&Axis::LeftStick]);
        assert_eq!(mapped.axes[&Axis::LeftTrigger].trigger().unwrap().value, 50);
        assert!(
            (mapped.axes[&Axis::RightStick].stick().unwrap().position[0] - 1.0 / 3.0).abs() < 0.008
        );
        assert_eq!(
            mapped.axes[&Axis::RightTrigger].trigger().unwrap().value,
            136
        );
    }
}

#[test]
fn trigger_plugin_preserves_independent_presses_and_remapped_sources() {
    use padnorm_gamepad::models::DEVICES;
    use padnorm_plugin_api::OutputFrame;
    use padnorm_plugin_api::TriggerContribution;

    use crate::plugins::Registry;

    let mut registry = Registry::default();
    registry
        .register(serde_saphyr::from_str("id: trigger_probe\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 扳机探针}\ntriggers: [{id: fire, name: {en: 扳机}}]\n").unwrap())
        .unwrap();

    let left = GamepadButton::LeftTrigger;
    let right = GamepadButton::RightTrigger;
    let mut profile = Profile::for_device(DEVICES[0]);
    let layer = &mut profile.layers[0];
    layer.binding_mut(left).unwrap().target = right.into();
    layer
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .inner_deadzone = 50.0;
    let trigger = layer
        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
        .trigger_mut();
    trigger.plugin = Some(registry.triggers()[0].clone());
    trigger.inner_deadzone = 20.0;
    trigger.actuation = Some(50.0);
    trigger.quick_trigger = true;
    let mut mapper = Mapper::new(profile, DEVICES[0].input_capabilities(), Arc::new(registry));

    let input = |value| {
        let mut input = Input::default();
        input.raw.set_control(
            left,
            ButtonState {
                pressed: true,
                value,
            },
        );
        input
    };
    let outputs = |pressed, delta| {
        vec![OutputFrame {
            triggers: BTreeMap::from([(
                "fire".into(),
                TriggerContribution {
                    pressed,
                    delta,
                    ..Default::default()
                },
            )]),
            ..Default::default()
        }]
    };

    assert_eq!(
        mapper.apply(input(64), &[]).button(right),
        ButtonState::default()
    );
    assert_eq!(
        mapper.remix(&outputs(false, 0.0)).button(right),
        ButtonState::default()
    );
    assert_eq!(
        mapper.remix(&outputs(true, 0.0)).button(right),
        ButtonState {
            pressed: true,
            value: 0
        }
    );
    assert_eq!(
        mapper.remix(&outputs(false, 100.0)).button(right),
        ButtonState {
            pressed: false,
            value: 61
        }
    );
    assert_eq!(
        mapper
            .apply(input(180), &outputs(false, 100.0))
            .button(right),
        ButtonState {
            pressed: true,
            value: 105
        }
    );
    assert_eq!(
        mapper.remix(&[]).button(right),
        ButtonState {
            pressed: true,
            value: 105
        }
    );
}

#[test]
fn asynchronous_trigger_delta_uses_the_previous_sample_for_quick_trigger() {
    use padnorm_gamepad::models::DEVICES;
    use padnorm_plugin_api::OutputFrame;
    use padnorm_plugin_api::TriggerContribution;

    use crate::plugins::Registry;

    let mut registry = Registry::default();
    registry
        .register(serde_saphyr::from_str("id: trigger_probe\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 扳机探针}\ntriggers: [{id: fire, name: {en: 扳机}}]\n").unwrap())
        .unwrap();
    let mut profile = Profile::for_device(DEVICES[0]);
    let trigger = profile.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut();
    trigger.plugin = Some(registry.triggers()[0].clone());
    trigger.actuation = Some(50.0);
    trigger.quick_trigger = true;
    let registry = std::sync::Arc::new(registry);
    let mut mapper = Mapper::new(
        profile.clone(),
        DEVICES[0].input_capabilities(),
        registry.clone(),
    );
    let trigger = GamepadButton::LeftTrigger;
    let input = |value| {
        let mut input = Input::default();
        input.raw.set_control(
            trigger,
            ButtonState {
                pressed: true,
                value,
            },
        );
        input
    };
    let outputs = |delta| {
        vec![OutputFrame {
            triggers: BTreeMap::from([(
                "fire".into(),
                TriggerContribution {
                    delta,
                    ..Default::default()
                },
            )]),
            ..Default::default()
        }]
    };

    assert!(
        mapper
            .apply(input(150), &outputs(0.0))
            .button(trigger)
            .pressed
    );
    assert!(
        !mapper
            .apply(input(130), &outputs(0.0))
            .button(trigger)
            .pressed
    );
    let adjusted = ButtonState {
        pressed: false,
        value: 140,
    };
    assert_eq!(mapper.remix(&outputs(10.0)).button(trigger), adjusted);
    assert_eq!(mapper.remix(&outputs(10.0)).button(trigger), adjusted);
    assert!(
        mapper
            .apply(input(131), &outputs(10.0))
            .button(trigger)
            .pressed
    );

    profile.layers[0]
        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
        .trigger_mut()
        .output_mode = crate::mapping::TriggerOutput::Digital;
    let mut mapper = Mapper::new(profile, DEVICES[0].input_capabilities(), registry);
    mapper.apply(input(100), &[]);
    for (delta, pressed, value) in [(50.0, true, 255), (0.0, false, 0), (10.0, true, 255)] {
        let actual = mapper.reapply(&outputs(delta)).unwrap().button(trigger);
        assert_eq!(actual, ButtonState { pressed, value }, "增量 {delta}");
    }
}

#[test]
#[cfg(padnorm_desktop)]
fn registered_contributions_merge_before_native_encoding_for_all_models() {
    use padnorm_gamepad::models::DEVICES;

    use crate::plugins::Registry;
    use crate::plugins::runtime::Runtime;
    let root = std::env::temp_dir().join(format!("padnorm-pipeline-{}", std::process::id()));
    let directory = root.join("offline/directory-is-not-id");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("manifest.yaml"), "id: test\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 测试}\nsticks: [{id: aim, name: {en: 摇杆}}]\nbuttons: [{id: action, name: {en: 按钮}}]\ntriggers: [{id: fire, name: {en: 扳机}}]\n").unwrap();
    std::fs::write(
            directory.join("main.lua"),
            r#"
            local stick_curve, trigger_curve
            local function check_curves(input)
                local stick = input.controls.sticks.aim
                local trigger = input.controls.triggers.fire
                assert(stick_curve(0) == 0 and stick_curve(1) == 1)
                assert(math.abs(stick_curve(0.321) - 0.321) < 1e-12)
                assert(math.abs(trigger_curve(0.678) - 0.678) < 1e-12)
                assert(input.raw.axes.left_stick.kind == "stick")
                assert(type(input.raw.axes.left_stick.position[1]) == "number")
                assert(input.raw.axes.left_trigger.kind == "trigger")
                assert(type(input.raw.axes.left_trigger.pressed) == "boolean")
                assert(input.raw.axes.left_stick.curve == nil)
            end
            return {
                init = function(_, host)
                    assert(jit.status())
                    stick_curve, trigger_curve = host.curves.aim, host.curves.fire
                end,
                reset = check_curves,
                process = function(input)
                    check_curves(input)
                    assert(input.controls.sticks.aim and input.controls.buttons.action)
                    return {
                        sticks = { aim = { position = {0.00003, 0.0} } },
                        buttons = { action = { pressed = true, value = input.controls.triggers.fire.value } },
                        triggers = { fire = { pressed = true, delta = 70.0 } },
                    }
                end,
                shutdown = function() end,
            }
        "#,
        )
        .unwrap();
    let registry = Box::leak(Box::new(Registry::load(&root).unwrap()));
    for device in DEVICES {
        let mut profile = Profile::for_device(device);
        let source = device.input_buttons[0];
        for layer in &mut profile.layers {
            layer
                .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
                .stick_mut()
                .plugin = Some(registry.sticks()[0].clone());
            layer
                .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
                .trigger_mut()
                .plugin = Some(registry.triggers()[0].clone());
            layer.binding_mut(source).unwrap().target = Target::Plugin {
                plugin: registry.button_targets()[0].clone(),
            };
        }
        let input = if !device.input_capabilities().has_touchpad() {
            TestReport::Xbox(XboxReport {
                left_stick: [1, -2],
                left_trigger: 50,
                ..Default::default()
            })
        } else {
            let mut bytes = [0; 64];
            bytes[0] = 1;
            bytes[1..5].copy_from_slice(&[128, 128, 128, 128]);
            bytes[5] = 50;
            bytes[8] = 8;
            TestReport::DualSense(DsReport::from_bytes(bytes).unwrap())
        };
        let mut mapper = ReportMapper::new(
            profile.clone(),
            device,
            std::sync::Arc::new(registry.clone()),
        );
        mapper.invalidate_layer_plugins([0, 1]);
        assert_eq!(
            mapper.take_invalidated_plugins(),
            std::collections::BTreeSet::from([0])
        );
        mapper.apply(&input);
        let raw = padnorm_plugin_api::InputState::from(input.input(device.input_buttons).raw);
        let cold = std::time::Instant::now();
        let mut runtime = Runtime::new(registry, padnorm_platform::wait::Wake::new().unwrap());
        runtime.submit_input(mapper.plugin_inputs(), true);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            runtime.poll(Some(Runtime::REPORT_IDLE_INTERVAL));
            assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
            if runtime.outputs()[0].buttons.contains_key("action") {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{}工作进程无结果",
                device.id
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        mapper.contributions = runtime.outputs().to_vec();
        let output = mapper.remix();
        let cold = cold.elapsed();
        match output {
            TestReport::Xbox(report) => {
                assert_eq!(report.left_stick, [2, -2]);
                assert_eq!(report.left_trigger, 120);
                assert_ne!(report.buttons & 0x1000, 0);
            }
            TestReport::DualSense(report) => {
                assert_eq!(report.as_bytes()[1], 128);
                assert_eq!(report.as_bytes()[5], 120);
                assert!(report.pressed(GamepadButton::LeftTrigger));
                assert!(report.pressed(GamepadButton::South));
            }
        }
        for _ in 0..3 {
            assert_eq!(
                mapper.remix(),
                output,
                "异步重合不得累加贡献：{}",
                device.id
            );
        }
        let frames = mapper.plugin_inputs();
        assert_eq!(*frames[0].frame.raw, raw);
        assert_eq!(frames[0].frame.controls.triggers["fire"].value, 50);
        assert!(
            !frames[0].frame.controls.buttons["action"].pressed,
            "插件输出不得反灌逻辑输入"
        );
        // 定点测量完整软件链路：原始报告→映射→Lua工作进程→最终协议报告；不含驱动提交。
        let mut samples = Vec::new();
        for sample in 0..128 {
            let value = if sample % 2 == 0 { 51 } else { 50 };
            let mut report = input;
            match &mut report {
                TestReport::Xbox(report) => report.left_trigger = value,
                TestReport::DualSense(report) => report.as_bytes_mut()[5] = value,
            }
            let started = std::time::Instant::now();
            mapper.apply(&report);
            runtime.submit_input(mapper.plugin_inputs(), true);
            loop {
                runtime.wake.clear();
                runtime.poll(Some(Runtime::REPORT_IDLE_INTERVAL));
                assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
                if runtime.outputs()[0].buttons["action"].value == value {
                    break;
                }
                assert!(started.elapsed() < Duration::from_secs(5));
                runtime.wake.wait(Duration::from_millis(1));
            }
            mapper.contributions = runtime.outputs().to_vec();
            mapper.remix();
            samples.push(started.elapsed());
        }
        samples.sort();
        eprintln!(
            "{} 软件链路：首次 {:?}，128次稳态 p50 {:?} / p95 {:?}",
            device.id, cold, samples[64], samples[121]
        );
        // 替换贡献在新实体输入到达、插件尚未回复时仍保持处理后位置。
        mapper.contributions = vec![padnorm_plugin_api::OutputFrame {
            sticks: BTreeMap::from([(
                "aim".into(),
                padnorm_plugin_api::StickContribution {
                    position: [0.25, -0.125],
                    mix: padnorm_plugin_api::StickMix::Replace,
                },
            )]),
            ..Default::default()
        }];
        let held = mapper.remix();
        let mut moved = input;
        match &mut moved {
            TestReport::Xbox(report) => report.left_stick = [i16::MAX, i16::MIN],
            TestReport::DualSense(report) => {
                report.as_bytes_mut()[1..3].copy_from_slice(&[255, 255])
            }
        }
        let pending = mapper.apply(&moved);
        let position = |report: TestReport| match report {
            TestReport::Xbox(report) => {
                xbox_input(&report)
                    .raw
                    .control(Axis::LeftStick)
                    .and_then(AxisInput::stick)
                    .unwrap()
                    .position
            }
            TestReport::DualSense(report) => {
                dualsense_input(&report, device.input_buttons, &mut Default::default())
                    .raw
                    .control(Axis::LeftStick)
                    .and_then(AxisInput::stick)
                    .unwrap()
                    .position
            }
        };
        assert_eq!(
            position(pending),
            position(held),
            "替换结果不得与新输入错位相加"
        );
        assert_eq!(position(mapper.remix()), position(held), "重合不得累积贡献");
        mapper.contributions = vec![];
        assert_eq!(mapper.remix(), moved, "撤销替换贡献应立即恢复当前实体输入");
        mapper.apply(&input);
        mapper.contributions = vec![];
        assert_eq!(
            mapper.remix(),
            input,
            "撤销贡献应恢复原始精度：{}",
            device.id
        );
        let mut changed = profile;
        changed.layers[0]
            .edit_axis(Axis::LeftStick)
            .stick_mut()
            .sensitivity = 2.0;
        mapper.replace(changed);
        assert!(!mapper.take_invalidated_plugins().is_empty());
    }
    std::fs::remove_dir_all(root).unwrap();
    let config = StickConfig {
        circular: true,
        ..Default::default()
    };
    let encoded = padnorm_viiper::test_support::encode_xbox_position(config.with_plugin(
        padnorm_plugin_api::StickInput::default(),
        padnorm_plugin_api::StickContribution {
            position: [2.0, 1.0],
            ..Default::default()
        },
    ));
    assert!((f64::from(encoded[0]) / f64::from(encoded[1]) - 2.0).abs() < 0.001);
}

#[test]
fn plugin_local_values_follow_input_arbitration() {
    use padnorm_gamepad::models::DEVICES;
    use padnorm_plugin_api::ConfigValue;
    use padnorm_plugin_api::InputFrame;
    use padnorm_plugin_api::StickInput;

    use crate::plugins::Registry;

    const GUID: &str = "00000000-0000-4000-8000-00000000000c";
    let root = std::env::temp_dir().join(format!("padnorm-local-bindings-{}", std::process::id()));
    let directory = root.join("offline/example");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("manifest.yaml"),
        format!("id: example\nguid: {GUID}\nname: {{en: Example}}\nconfig: config.yaml\nbuttons: [{{id: action, name: {{en: Action}}}}]\nsticks: [{{id: axis, name: {{en: Axis}}}}]\ntriggers: [{{id: pedal, name: {{en: Pedal}}}}]\n"),
    ).unwrap();
    std::fs::write(
        directory.join("config.yaml"),
        "fields: [{id: speed, name: {en: Speed}, scope: binding, type: slider, min: 1, max: 300, value: 50, step: 1}]",
    ).unwrap();
    let mut registry = Registry::load(&root).unwrap();
    registry.register(serde_saphyr::from_str(
        "id: other\nguid: 00000000-0000-4000-8000-00000000000d\nname: {en: Other}\nsticks: [{id: axis, name: {en: Axis}}]\n",
    ).unwrap()).unwrap();
    let registry = std::sync::Arc::new(registry);
    let action = registry.button_targets()[0].clone();
    let axis = registry.sticks()[0].clone();
    let pedal = registry.triggers()[0].clone();

    for device in DEVICES {
        let mut profile = Profile::for_device(device);
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick_mut()
            .plugin = Some(axis.clone());
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .plugin = Some(axis.clone());
        assert!(Profile::parse_for_device(&profile.to_yaml().unwrap(), device).is_err());
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .plugin = Some(registry.sticks()[1].clone());
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .inner_deadzone = 60.0;
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
            .trigger_mut()
            .plugin = Some(pedal.clone());
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger_mut()
            .plugin = Some(pedal.clone());
        assert!(Profile::parse_for_device(&profile.to_yaml().unwrap(), device).is_err());
        profile.layers[0]
            .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
            .trigger_mut()
            .plugin = None;
        profile.layers[1]
            .edit_axis(crate::mapping::gamepad::Axis::RightStick)
            .stick_mut()
            .plugin = Some(axis.clone());

        let layer = &mut profile.layers[0];
        for (button, speed) in device.input_buttons[..2].iter().zip([21.0, 42.0]) {
            layer.binding_mut(*button).unwrap().target = Target::Plugin {
                plugin: action.clone(),
            };
            layer.set_plugin_value(
                crate::settings::profile::PluginSlot::Button((*button).into()),
                action.key().clone(),
                "speed".into(),
                ConfigValue::Slider(speed),
                &registry,
            );
        }
        // 局部插件获得原始摇杆向量，主体映射仍各自应用死区。
        layer
            .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
            .stick_mut()
            .inner_deadzone = 60.0;
        layer.set_plugin_value(
            PluginSlot::Axis(crate::mapping::gamepad::Axis::LeftStick),
            axis.key().clone(),
            "speed".into(),
            ConfigValue::Slider(110.0),
            &registry,
        );
        let right_trigger = layer
            .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
            .trigger_mut();
        right_trigger.actuation = Some(80.0);
        right_trigger.quick_trigger = true;
        let button = *device
            .input_buttons
            .iter()
            .find(|button| button.trigger_axis() == Some(Axis::RightTrigger))
            .unwrap();
        layer.binding_mut(button).unwrap().target = Target::Plugin {
            plugin: action.clone(),
        };
        let yaml = profile.to_yaml().unwrap();
        let profile = Profile::parse_for_device(&yaml, device).unwrap();
        assert!(profile.layers[1].plugin_config().is_empty());
        let mut mapper = ReportMapper::new(profile, device, registry.clone());
        let report = |pressed: u8, left_trigger, right_trigger| {
            if !device.input_capabilities().has_touchpad() {
                TestReport::Xbox(XboxReport {
                    buttons: u32::from(pressed) << 12,
                    left_trigger,
                    right_trigger,
                    ..Default::default()
                })
            } else {
                let mut bytes = [0; 64];
                bytes[0] = 1;
                bytes[1..5].fill(128);
                bytes[5] = left_trigger;
                bytes[6] = right_trigger;
                bytes[8] = (pressed << 5) | 8;
                TestReport::DualSense(DsReport::from_bytes(bytes).unwrap())
            }
        };
        for (pressed, left, right, button_speed) in [
            (2, 0.501, 0.500, Some(42.0)),
            (3, 0.500, 0.501, Some(42.0)),
            (1, 0.500, 0.560, Some(21.0)),
            (0, 0.501, 0.500, None),
        ] {
            let report = report(pressed, 0, 0);
            let mut input = report.input(device.input_buttons);
            input.raw.set_control(
                Axis::LeftStick,
                AxisInput::Stick(StickInput {
                    position: [left, 0.0],
                }),
            );
            input.raw.set_control(
                Axis::RightStick,
                AxisInput::Stick(StickInput {
                    position: [-right, 0.0],
                }),
            );
            mapper.apply_input(report, input);
            let frames = mapper.plugin_inputs();
            let frame = &frames[0].frame;
            assert_eq!(frame.controls.sticks["axis"].position, [left, 0.0]);
            assert_eq!(
                frames[1].frame.controls.sticks["axis"].position,
                [-right, 0.0]
            );
            assert_eq!(
                frame.binding_config["axis"].values["speed"],
                ConfigValue::Slider(110.0)
            );
            assert_eq!(
                frame.controls.buttons["action"].pressed,
                button_speed.is_some()
            );
            assert_eq!(
                frame
                    .binding_config
                    .get("action")
                    .map(|config| config.values["speed"].clone()),
                button_speed.map(ConfigValue::Slider),
            );
            let transported: InputFrame =
                serde_json::from_slice(&serde_json::to_vec(frame).unwrap()).unwrap();
            assert_eq!(
                transported.binding_config.iter().collect::<Vec<_>>(),
                frame
                    .binding_config
                    .iter()
                    .map(|(id, config)| (id, config.as_ref()))
                    .collect::<Vec<_>>(),
            );
        }
        for (value, pressed) in [(128, false), (230, true), (160, false), (0, false)] {
            let report = report(0, 0, value);
            let raw = padnorm_plugin_api::InputState::from(report.input(device.input_buttons).raw);
            mapper.apply(&report);
            let frames = mapper.plugin_inputs();
            let frame = &frames[0].frame;
            assert_eq!(
                frame.controls.triggers["pedal"],
                raw.axes[&Axis::RightTrigger].trigger().unwrap()
            );
            assert_eq!(
                frame.controls.buttons["action"],
                ButtonState { pressed, value }
            );
            assert_eq!(frame.binding_config.contains_key("action"), value != 0);
            let binding = frame.binding_config.get("pedal");
            assert_eq!(
                binding.map(|binding| binding.source.as_str()),
                (value != 0).then_some("right_trigger"),
            );
            if let Some(binding) = binding {
                assert_eq!(binding.values["speed"], ConfigValue::Slider(50.0));
            }
        }
    }
    std::fs::remove_file(directory.join("manifest.yaml")).unwrap();
    std::fs::remove_file(directory.join("config.yaml")).unwrap();
    std::fs::remove_dir(directory).unwrap();
    std::fs::remove_dir(root.join("offline")).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn plugin_targets_collect_many_sources_and_preserve_native_input_for_all_models() {
    let mut registry = crate::plugins::Registry::default();
    registry
            .register(
                serde_saphyr::from_str(
                    "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nbuttons: [{id: action, name: {en: 动作}}]\n",
                )
                .unwrap(),
            )
            .unwrap();
    let plugin = registry.button_targets()[0].clone();
    for device in padnorm_gamepad::models::DEVICES {
        let mut profile = Profile::for_device(device);
        for source in &device.input_buttons[..2] {
            profile.layers[0].binding_mut(*source).unwrap().target = Target::Plugin {
                plugin: plugin.clone(),
            };
        }
        let mut mapper = ReportMapper::new(profile, device, Arc::new(registry.clone()));
        for (pressed, expected) in [(3, true), (1, true), (0, false)] {
            let input = if !device.input_capabilities().has_touchpad() {
                TestReport::Xbox(XboxReport {
                    buttons: u32::from(pressed) << 12,
                    ..Default::default()
                })
            } else {
                let mut bytes = [0; 64];
                bytes[0] = 1;
                bytes[1..5].fill(128);
                bytes[8] = (pressed << 5) | 8;
                TestReport::DualSense(DsReport::from_bytes(bytes).unwrap())
            };
            let output = mapper.apply(&input);
            assert_eq!(
                mapper.output.plugins[&plugin],
                ButtonState {
                    pressed: expected,
                    value: if expected { 255 } else { 0 }
                }
            );
            // 声明阶段曾只收集目标并吞掉实体输出；完整接入按主体加贡献的契约保留主体。
            assert_eq!(output, input);
        }
        mapper.replace(Profile::for_device(device));
        assert!(mapper.output.plugins.is_empty());
    }
}

#[test]
fn touchpad_plugins_receive_current_contacts_from_their_halves_in_both_modes() {
    use padnorm_plugin_api::TouchpadContact;

    let mut registry = Registry::default();
    for (id, suffix, buttons) in [
        (
            "touch",
            "c",
            "[{id: left, name: {en: Left}}, {id: right, name: {en: Right}}]",
        ),
        ("press", "d", "[{id: action, name: {en: Action}}]"),
    ] {
        registry
            .register(
                serde_saphyr::from_str(&format!(
                    "id: {id}\nguid: 00000000-0000-4000-8000-00000000000{suffix}\nname: {{en: Test}}\nbuttons: {buttons}",
                ))
                .unwrap(),
            )
            .unwrap();
    }
    let registry = Arc::new(registry);
    let targets = registry.button_targets();
    let device = &padnorm_gamepad::models::STANDARD;
    let left = Some([0.25, 0.375]);
    let moved = Some([0.375, 0.625]);
    let right = Some([0.75, 0.5]);
    for split in [false, true] {
        let mut profile = Profile::for_device(device);
        profile.touchpad_split = split;
        let touchpad = &mut profile.layers[0].touchpad;
        touchpad.left.touch = Some(ButtonBinding::identity(Target::Plugin {
            plugin: targets[0].clone(),
        }));
        touchpad.right.touch = Some(ButtonBinding::identity(Target::Plugin {
            plugin: targets[1].clone(),
        }));
        touchpad.right.press = Some(ButtonBinding::identity(Target::Plugin {
            plugin: targets[2].clone(),
        }));
        let mut input = Input::default();
        input
            .raw
            .set_control(GamepadButton::Touchpad, ButtonState::default());
        let mut mapper = Mapper::new(profile, input.raw.capabilities(true), registry.clone());
        for (contacts, click, pressed, expected) in [
            ([None, right], false, [false, true, false], [right, None]),
            ([left, right], false, [true, true, false], [right, None]),
            ([left, None], false, [true, false, false], [left, None]),
            ([moved, right], false, [true, true, false], [moved, None]),
            ([left, None], true, [false, false, false], [None, None]),
            ([left, right], true, [false, false, true], [None, right]),
            ([None, None], true, [false, false, true], [None, None]),
            ([None, None], false, [false, false, false], [None, None]),
            ([left, right], false, [true, true, false], [left, None]),
        ] {
            input.touchpad.update(contacts.into_iter().flatten());
            input.raw.set_control(
                GamepadButton::Touchpad,
                ButtonState {
                    pressed: click,
                    value: if click { 255 } else { 0 },
                },
            );
            let output = mapper.apply(input, &[]);
            assert_eq!(
                output.button(GamepadButton::Touchpad),
                ButtonState {
                    pressed: click,
                    value: if click { 255 } else { 0 },
                }
            );
            let frames = mapper.plugin_inputs();
            assert_eq!(
                [
                    frames[0].frame.controls.buttons["left"].pressed,
                    frames[0].frame.controls.buttons["right"].pressed,
                    frames[1].frame.controls.buttons["action"].pressed,
                ],
                pressed,
            );
            for (input, contact) in frames.iter().zip(expected) {
                assert_eq!(
                    input.frame.touchpad,
                    contact.map(|[x, y]| TouchpadContact { x, y }),
                );
            }
        }
    }
}

#[test]
fn shared_plugin_button_uses_touch_contact_according_to_binding_scope() {
    use padnorm_plugin_api::TouchpadContact;

    let root = std::env::temp_dir().join(format!("padnorm-shared-touchpad-{}", std::process::id()));
    let directory = root.join("offline/local");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("manifest.yaml"),
        "id: local\nguid: 00000000-0000-4000-8000-00000000000c\nname: {en: Local}\nconfig: config.yaml\nbuttons: [{id: action, name: {en: Action}}]",
    ).unwrap();
    std::fs::write(
        directory.join("config.yaml"),
        "fields: [{id: enabled, name: {en: Enabled}, scope: binding, type: toggle, value: true}]",
    )
    .unwrap();
    let mut registry = Registry::load(&root).unwrap();
    registry
        .register(serde_saphyr::from_str("id: shared\nguid: 00000000-0000-4000-8000-00000000000d\nname: {en: Shared}\nbuttons: [{id: action, name: {en: Action}}]").unwrap())
        .unwrap();
    let registry = Arc::new(registry);
    let device = padnorm_gamepad::models::DEVICES[0];
    let touch = Some([0.25, 0.5]);
    let moved = Some([0.375, 0.75]);
    for (index, local) in [true, false].into_iter().enumerate() {
        let mut profile = Profile::for_device(device);
        profile.touchpad_split = true;
        let target = Target::Plugin {
            plugin: registry.button_targets()[index].clone(),
        };
        let layer = &mut profile.layers[0];
        layer.binding_mut(GamepadButton::South).unwrap().target = target.clone();
        layer.touchpad.left.touch = Some(ButtonBinding::identity(target));
        let mut mapper = Mapper::new(profile, device.input_capabilities(), registry.clone());
        for (button, contact) in [
            (true, None),
            (true, touch),
            (true, moved),
            (true, None),
            (true, touch),
            (false, moved),
            (false, None),
        ] {
            let mut input = Input::default();
            input.touchpad.update(contact);
            let pressed = ButtonState {
                pressed: button,
                value: if button { 255 } else { 0 },
            };
            input.raw.set_control(GamepadButton::South, pressed);
            mapper.apply(input, &[]);
            let frames = mapper.plugin_inputs();
            let frame = &frames[index].frame;
            assert_eq!(
                frame.controls.buttons["action"].pressed,
                button || contact.is_some()
            );
            assert_eq!(
                frame.touchpad,
                contact
                    .filter(|_| !local || !button)
                    .map(|[x, y]| TouchpadContact { x, y }),
            );
            let source = if local && button {
                Some("button_south")
            } else if local && contact.is_some() {
                Some("touchpad_left_touch")
            } else {
                None
            };
            assert_eq!(
                frame
                    .binding_config
                    .get("action")
                    .map(|config| config.source.as_str()),
                source
            );
        }
    }
    std::fs::remove_file(directory.join("manifest.yaml")).unwrap();
    std::fs::remove_file(directory.join("config.yaml")).unwrap();
    std::fs::remove_dir(directory).unwrap();
    std::fs::remove_dir(root.join("offline")).unwrap();
    std::fs::remove_dir(root).unwrap();
}

mod shift_tests {
    use padnorm_gamepad::models::DEVICES;
    use padnorm_gamepad::models::DeviceDefinition;
    use padnorm_gamepad::models::OutputKind;
    use padnorm_viiper::test_support::OutputReport as XboxInputReport;

    use super::ReportMapper;
    use super::TestReport as InputReport;
    use crate::mapping::ButtonBinding;
    use crate::mapping::GamepadButton;
    use crate::mapping::Mapper;
    use crate::mapping::Target;
    use crate::mapping::gamepad::outputs::tests::DualSenseReport as DualSenseInputReport;
    use crate::mapping::keyboard::Key as KeyboardKey;
    use crate::mapping::mouse::Action as MouseAction;
    use crate::mapping::system::Button as SystemButton;
    use crate::settings::profile::Profile;

    const SOURCES: [GamepadButton; 3] = [
        GamepadButton::LeftShoulder,
        GamepadButton::RightShoulder,
        GamepadButton::South,
    ];

    fn input(device: &DeviceDefinition, down: [bool; 3]) -> InputReport {
        if !device.input_capabilities().has_touchpad() {
            InputReport::Xbox(XboxInputReport {
                buttons: down
                    .into_iter()
                    .zip([0x0100, 0x0200, 0x1000])
                    .filter_map(|(down, mask)| down.then_some(mask))
                    .sum(),
                ..XboxInputReport::default()
            })
        } else {
            let mut bytes = [0; 64];
            bytes[0] = 1;
            bytes[1..5].fill(128);
            bytes[8] = 8;
            bytes[33] = 0x80;
            bytes[37] = 0x80;
            let mut report = DualSenseInputReport::from_bytes(bytes).unwrap();
            report.set_button(GamepadButton::LeftShoulder, down[0]);
            report.set_button(GamepadButton::RightShoulder, down[1]);
            report.set_button(GamepadButton::South, down[2]);
            InputReport::DualSense(report)
        }
    }

    fn profile(device: &DeviceDefinition, toggle: bool) -> Profile {
        let mut profile = Profile::for_device(device);
        let [first, second, output] = SOURCES;
        *profile.layers[0].binding_mut(first).unwrap() = ButtonBinding {
            toggle,
            ..ButtonBinding::identity(Target::System {
                system: SystemButton::Shift1,
            })
        };
        profile.layers[1].binding_mut(second).unwrap().target = Target::System {
            system: SystemButton::Shift2,
        };
        for (layer, target) in [
            Target::Keyboard {
                keyboard: KeyboardKey::W,
            },
            Target::Keyboard {
                keyboard: KeyboardKey::E,
            },
            Target::Mouse {
                mouse: MouseAction::Left,
            },
            Target::Keyboard {
                keyboard: KeyboardKey::R,
            },
        ]
        .into_iter()
        .enumerate()
        {
            profile.layers[layer].binding_mut(output).unwrap().target = target;
        }
        profile.validate().unwrap();
        profile
    }

    fn assert_output(mapper: &Mapper, layer: usize) {
        for (index, key) in [KeyboardKey::W, KeyboardKey::E, KeyboardKey::R]
            .into_iter()
            .enumerate()
        {
            let expected = [0, 1, 3][index] == layer;
            assert_eq!(
                mapper.keyboard_state().pressed(key),
                expected,
                "layer={layer}, key={key:?}"
            );
        }
        assert_eq!(mapper.mouse_state().pressed(MouseAction::Left), layer == 2);
    }

    #[cfg(padnorm_desktop)]
    #[test]
    fn output_only_change_and_release_preserve_shift_state() {
        let device = DEVICES[0];
        let mut settings = profile(device, true);
        let mut mapper = ReportMapper::new(settings.clone(), device, Default::default());
        mapper.apply(&input(device, [true, false, true]));
        mapper.apply(&input(device, [false, false, true]));
        assert_output(&mapper, 1);

        settings.output = Some(OutputKind::Xbox360);
        mapper.replace_if_changed(settings);
        mapper.apply(&input(device, [false, false, true]));
        assert_output(&mapper, 1);

        mapper.clear_output();
        assert!(!mapper.keyboard_state().pressed(KeyboardKey::E));
        mapper.apply(&input(device, [false, false, true]));
        assert_output(&mapper, 1);
    }

    #[test]
    fn nested_shifts_release_in_both_orders_and_release_old_outputs() {
        for device in DEVICES {
            for release_parent_first in [false, true] {
                let mut mapper =
                    ReportMapper::new(profile(device, false), device, Default::default());
                mapper.apply(&input(device, [false, false, true]));
                assert_output(&mapper, 0);
                mapper.apply(&input(device, [true, false, true]));
                assert_output(&mapper, 1);
                mapper.apply(&input(device, [true, true, true]));
                assert_output(&mapper, 2);
                mapper.apply(&input(
                    device,
                    [!release_parent_first, release_parent_first, true],
                ));
                assert_output(&mapper, if release_parent_first { 2 } else { 1 });
                mapper.apply(&input(device, [false, false, true]));
                assert_output(&mapper, 0);
            }
        }
    }

    #[test]
    fn toggle_shift_can_be_released_from_another_layer_and_shift0_is_temporary() {
        for device in DEVICES {
            let mut profile = profile(device, true);
            profile.layers[1].binding_mut(SOURCES[1]).unwrap().target = Target::System {
                system: SystemButton::Shift0,
            };
            let mut mapper = ReportMapper::new(profile, device, Default::default());
            mapper.apply(&input(device, [true, false, true]));
            mapper.apply(&input(device, [false, false, true]));
            assert_output(&mapper, 1);
            mapper.apply(&input(device, [false, true, true]));
            assert_output(&mapper, 0);
            mapper.apply(&input(device, [false, false, true]));
            assert_output(&mapper, 1);
            mapper.apply(&input(device, [true, false, true]));
            assert_output(&mapper, 0);
            mapper.apply(&input(device, [false, false, true]));
            assert_output(&mapper, 0);
        }
    }

    #[test]
    fn shift_edges_use_one_layer_and_reload_does_not_reactivate_held_shift() {
        for device in DEVICES {
            let profile = profile(device, false);
            let mut mapper = ReportMapper::new(profile.clone(), device, Default::default());
            mapper.apply(&input(device, [true, true, true]));
            assert_output(&mapper, 1);
            mapper.apply(&input(device, [true, true, true]));
            assert_output(&mapper, 1);
            mapper.apply(&input(device, [true, false, true]));
            mapper.apply(&input(device, [true, true, true]));
            assert_output(&mapper, 2);
            mapper.replace(profile);
            assert!(!mapper.keyboard_state().pressed(KeyboardKey::E));
            assert!(!mapper.mouse_state().pressed(MouseAction::Left));
            mapper.apply(&input(device, [true, true, true]));
            assert_output(&mapper, 0);
            mapper.apply(&input(device, [false, false, true]));
            mapper.apply(&input(device, [true, false, true]));
            assert_output(&mapper, 1);
        }
    }

    #[test]
    fn entering_a_layer_preserves_new_toggle_edges_but_does_not_replay_held_keys() {
        for device in DEVICES {
            for held_before_shift in [false, true] {
                let mut profile = profile(device, false);
                profile.layers[1].binding_mut(SOURCES[2]).unwrap().toggle = true;
                let mut mapper = ReportMapper::new(profile, device, Default::default());
                mapper.apply(&input(device, [false, false, held_before_shift]));
                mapper.apply(&input(device, [true, false, true]));
                assert_eq!(
                    mapper.keyboard_state().pressed(KeyboardKey::E),
                    !held_before_shift
                );
                assert!(!mapper.keyboard_state().pressed(KeyboardKey::W));
                mapper.apply(&input(device, [true, false, false]));
                assert_eq!(
                    mapper.keyboard_state().pressed(KeyboardKey::E),
                    !held_before_shift
                );
                mapper.apply(&input(device, [false, false, false]));
                assert!(!mapper.keyboard_state().pressed(KeyboardKey::E));
            }
        }
    }

    #[test]
    fn captured_trigger_uses_its_origin_threshold_and_never_leaks_analog_output() {
        use padnorm_plugin_api::ButtonState;

        use crate::plugins::Registry;

        let mut registry = Registry::default();
        registry.register(serde_saphyr::from_str("id: trigger_probe\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 扳机探针}\ntriggers: [{id: captured, name: {en: 系统扳机}}, {id: other, name: {en: 普通扳机}}]\n").unwrap()).unwrap();
        for device in DEVICES {
            for side in 0..2 {
                let mut profile = profile(device, false);
                let trigger = [GamepadButton::LeftTrigger, GamepadButton::RightTrigger][side];
                profile.layers[0].binding_mut(trigger).unwrap().target = Target::System {
                    system: SystemButton::Shift1,
                };
                if side == 0 {
                    profile.layers[0]
                        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
                        .trigger_mut()
                        .actuation = Some(20.0);
                    profile.layers[1]
                        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
                        .trigger_mut()
                        .actuation = Some(80.0);
                } else {
                    profile.layers[0]
                        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
                        .trigger_mut()
                        .actuation = Some(20.0);
                    profile.layers[1]
                        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
                        .trigger_mut()
                        .actuation = Some(80.0);
                }
                profile.layers[1]
                    .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
                    .trigger_mut()
                    .plugin = Some(registry.triggers()[side].clone());
                profile.layers[1]
                    .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
                    .trigger_mut()
                    .plugin = Some(registry.triggers()[1 - side].clone());
                let mut mapper =
                    ReportMapper::new(profile, device, std::sync::Arc::new(registry.clone()));
                for (travel, layer) in [(255, 1), (128, 1), (100, 1), (0, 0)] {
                    let mut input = input(device, [false, false, true]);
                    let mut values = [17; 2];
                    values[side] = travel;
                    match &mut input {
                        InputReport::DualSense(input) => {
                            input.as_bytes_mut()[5..7].copy_from_slice(&values);
                            if side == 0 {
                                input.set_button(GamepadButton::LeftTrigger, travel != 0);
                            } else {
                                input.set_button(GamepadButton::RightTrigger, travel != 0);
                            }
                        }
                        InputReport::Xbox(input) => {
                            input.left_trigger = values[0];
                            input.right_trigger = values[1];
                        }
                    }
                    let output = mapper.apply(&input);
                    assert_output(&mapper, layer);
                    let values = match output {
                        InputReport::DualSense(output) => {
                            [output.as_bytes()[5], output.as_bytes()[6]]
                        }
                        InputReport::Xbox(output) => [output.left_trigger, output.right_trigger],
                    };
                    assert_eq!(values[side], 0);
                    assert_eq!(values[1 - side], 17);
                    if layer == 1 {
                        let raw = padnorm_plugin_api::InputState::from(
                            input.input(device.input_buttons).raw,
                        );
                        let frames = mapper.plugin_inputs();
                        let frame = &frames[0].frame;
                        assert_eq!(*frame.raw, raw);
                        assert_eq!(
                            frame.raw.axes[&[
                                padnorm_plugin_api::Axis::LeftTrigger,
                                padnorm_plugin_api::Axis::RightTrigger
                            ][side]]
                                .trigger()
                                .unwrap()
                                .value,
                            travel
                        );
                        assert_eq!(
                            frame.controls.triggers["captured"],
                            ButtonState::default(),
                            "{} 第{}个扳机不应向插件泄漏Shift输入",
                            device.id,
                            side
                        );
                        assert_eq!(
                            frame.controls.triggers["other"],
                            ButtonState {
                                pressed: false,
                                value: 17
                            }
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn nested_shift_release_stays_consumed_when_plugin_outputs_are_remixed() {
        for device in DEVICES {
            for side in 0..2 {
                let mut profile = Profile::for_device(device);
                profile.layers[0].binding_mut(SOURCES[2]).unwrap().target = Target::System {
                    system: SystemButton::Shift1,
                };
                let trigger = [GamepadButton::LeftTrigger, GamepadButton::RightTrigger][side];
                profile.layers[1].binding_mut(trigger).unwrap().target = Target::System {
                    system: SystemButton::Shift2,
                };
                if side == 0 {
                    profile.layers[1]
                        .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
                        .trigger_mut()
                        .actuation = Some(20.0);
                } else {
                    profile.layers[1]
                        .edit_axis(crate::mapping::gamepad::Axis::RightTrigger)
                        .trigger_mut()
                        .actuation = Some(20.0);
                }
                let value = |report: InputReport| match report {
                    InputReport::DualSense(report) => report.as_bytes()[5 + side],
                    InputReport::Xbox(report) => [report.left_trigger, report.right_trigger][side],
                };
                let mut mapper = ReportMapper::new(profile, device, Default::default());
                for (parent, travel) in [(true, 0), (true, 255), (false, 255), (false, 40)] {
                    let mut report = input(device, [false, false, parent]);
                    match &mut report {
                        InputReport::DualSense(report) => {
                            report.as_bytes_mut()[5 + side] = travel;
                            if side == 0 {
                                report.set_button(GamepadButton::LeftTrigger, travel != 0);
                            } else {
                                report.set_button(GamepadButton::RightTrigger, travel != 0);
                            }
                        }
                        InputReport::Xbox(report) => {
                            if side == 0 {
                                report.left_trigger = travel;
                            } else {
                                report.right_trigger = travel;
                            }
                        }
                    }
                    assert_eq!(value(mapper.apply(&report)), 0);
                    if travel == 40 {
                        assert_eq!(mapper.state.shifts.layer, 0);
                        for _ in 0..3 {
                            assert_eq!(value(mapper.remix()), 0, "{} side={side}", device.id);
                            assert_eq!(
                                mapper.output.triggers[[
                                    padnorm_plugin_api::Axis::LeftTrigger,
                                    padnorm_plugin_api::Axis::RightTrigger
                                ][side]],
                                padnorm_plugin_api::ButtonState::default()
                            );
                        }
                        // 下一份实体报告即使字节相同，也应重新计算消费结果。
                        assert_eq!(value(mapper.apply(&report)), 40);
                    }
                }
            }
        }
    }

    #[test]
    fn captured_touch_obeys_shift_pass_through_for_half_plugins() {
        use std::sync::Arc;

        use crate::mapping::TouchpadSide;
        use crate::plugins::Registry;

        let mut registry = Registry::default();
        registry
            .register(serde_saphyr::from_str("id: touch_probe\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: Touch}\nbuttons: [{id: action, name: {en: Action}}]").unwrap())
            .unwrap();
        let registry = Arc::new(registry);
        for device in DEVICES
            .iter()
            .filter(|device| device.input_capabilities().has_touchpad())
        {
            for (side, pass_through_shift) in [
                (TouchpadSide::Left, false),
                (TouchpadSide::Whole, false),
                (TouchpadSide::Whole, true),
            ] {
                let mut profile = profile(device, false);
                let split = side == TouchpadSide::Left;
                profile.touchpad_split = split;
                profile.layers[0].touchpad.region_mut(side).touch = Some(ButtonBinding {
                    pass_through_shift,
                    ..ButtonBinding::identity(Target::System {
                        system: SystemButton::Shift1,
                    })
                });
                if !split {
                    profile.layers[1].touchpad.left.touch =
                        Some(ButtonBinding::identity(Target::Plugin {
                            plugin: registry.button_targets()[0].clone(),
                        }));
                }
                let mut mapper = ReportMapper::new(profile, device, registry.clone());
                let InputReport::DualSense(mut report) = input(device, [false, false, true]) else {
                    unreachable!()
                };
                report.as_bytes_mut()[33] = 0;
                report.as_bytes_mut()[34] = 100;
                for _ in 0..2 {
                    let InputReport::DualSense(output) =
                        mapper.apply(&InputReport::DualSense(report))
                    else {
                        unreachable!()
                    };
                    assert_output(&mapper, 1);
                    assert_eq!(output.as_bytes()[33] & 0x80, 0x80);
                    let frames = mapper.plugin_inputs();
                    assert_eq!(
                        frames[0].frame.controls.buttons["action"].pressed,
                        pass_through_shift
                    );
                    assert_eq!(frames[0].frame.touchpad.is_some(), pass_through_shift);
                }
                report.as_bytes_mut()[33] = 0x80;
                mapper.apply(&InputReport::DualSense(report));
                assert_output(&mapper, 0);
            }
        }
    }

    #[test]
    fn reload_keeps_the_last_touch_region_while_click_remains_held() {
        for device in DEVICES
            .iter()
            .filter(|device| device.input_capabilities().has_touchpad())
        {
            let mut profile = profile(device, false);
            profile.touchpad_split = true;
            profile.layers[0].touchpad.left.press =
                Some(ButtonBinding::identity(Target::Keyboard {
                    keyboard: KeyboardKey::W,
                }));
            let mut mapper = ReportMapper::new(profile.clone(), device, Default::default());
            let InputReport::DualSense(mut report) = input(device, [false; 3]) else {
                unreachable!()
            };
            report.as_bytes_mut()[33] = 0;
            report.as_bytes_mut()[34] = 100;
            report.set_button(GamepadButton::Touchpad, true);
            mapper.apply(&InputReport::DualSense(report));
            report.as_bytes_mut()[33] = 0x80;
            mapper.apply(&InputReport::DualSense(report));
            mapper.replace(profile);
            assert!(!mapper.keyboard_state().pressed(KeyboardKey::W));
            let InputReport::DualSense(output) = mapper.apply(&InputReport::DualSense(report))
            else {
                unreachable!()
            };
            assert!(mapper.keyboard_state().pressed(KeyboardKey::W));
            assert!(!output.pressed(GamepadButton::Touchpad));
        }
    }
}
