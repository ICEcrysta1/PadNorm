use super::*;
use crate::devices::gamepad::{
    DeviceDefinition, sony::dualsense::InputReport as DsReport, xbox::InputReport as XboxReport,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TestReport {
    DualSense(DsReport),
    Xbox(XboxReport),
}

impl TestReport {
    pub(crate) fn decode(self, controls: &[GamepadButton]) -> Input {
        match self {
            Self::DualSense(report) => report.decode(controls),
            Self::Xbox(report) => report.decode(),
        }
    }

    fn encode(self, controls: &[GamepadButton], output: &GamepadOutput) -> Self {
        match self {
            Self::DualSense(report) => Self::DualSense(report.encode(controls, output)),
            Self::Xbox(report) => Self::Xbox(report.encode(output)),
        }
    }
}

pub(crate) struct ReportMapper {
    mapper: Mapper,
    controls: &'static [GamepadButton],
    last: Option<TestReport>,
}

impl ReportMapper {
    pub(crate) fn new(profile: Profile, device: &DeviceDefinition) -> Self {
        Self {
            mapper: Mapper::new(profile),
            controls: device.buttons,
            last: None,
        }
    }

    pub(crate) fn apply(&mut self, report: &TestReport) -> TestReport {
        self.apply_input(*report, report.decode(self.controls))
    }

    fn apply_input(&mut self, report: TestReport, input: Input) -> TestReport {
        self.last = Some(report);
        report.encode(self.controls, &self.mapper.apply(input))
    }

    pub(crate) fn remix(&mut self) -> TestReport {
        self.last
            .unwrap()
            .encode(self.controls, &self.mapper.remix())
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
    pub(crate) fn apply_test_at(&mut self, input: Input, now: Duration) -> GamepadOutput {
        self.last_input = Some(input);
        self.apply_at(now).unwrap()
    }
}

#[test]
fn unavailable_plugin_bindings_leave_other_mappings_and_plugins_running() {
    use crate::plugins::Registry;
    use padnorm_plugin_api::{
        Button, OutputFrame, Stick, StickContribution, Trigger, TriggerContribution,
    };
    let mut registry = Registry::default();
    registry.register(serde_saphyr::from_str("id: healthy\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 正常插件}\nbuttons: [{id: action, name: {en: 动作}}]\nsticks: [{id: assist, name: {en: 摇杆}}]\ntriggers: [{id: trigger, name: {en: 扳机}}]\n").unwrap()).unwrap();
    let registry = Box::leak(Box::new(registry));
    let missing: Target =
        serde_saphyr::from_str("{plugin: {plugin: __failed_plugin__, id: button}}").unwrap();
    let missing_stick = serde_saphyr::from_str("{plugin: __failed_plugin__, id: axis}").unwrap();
    let missing_trigger =
        serde_saphyr::from_str("{plugin: __failed_plugin__, id: trigger}").unwrap();
    for device in crate::devices::gamepad::DEVICES {
        let mut profile = Profile::for_device(device);
        let (south, east) = (GamepadButton::South, GamepadButton::East);
        let layer = &mut profile.layers[0];
        layer.binding_mut(south).unwrap().target = missing;
        layer.binding_mut(east).unwrap().target = Target::Plugin {
            plugin: registry.button_targets()[0],
        };
        layer.left_stick_mut().plugin = Some(missing_stick);
        layer.left_trigger_mut().plugin = Some(missing_trigger);
        layer.right_stick_mut().plugin = Some(registry.sticks()[0]);
        layer.right_trigger_mut().plugin = Some(registry.triggers()[0]);
        let input = if device.is_xbox() {
            TestReport::Xbox(crate::devices::gamepad::xbox::InputReport {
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
            TestReport::DualSense(
                crate::devices::gamepad::sony::dualsense::InputReport::from_bytes(bytes).unwrap(),
            )
        };
        let read = |report: &TestReport| report.decode(device.buttons).raw;
        let raw = read(&input);
        let mut mapper = ReportMapper::new(profile, device);
        mapper.output.registry = std::sync::Arc::new(registry.clone());
        mapper.apply(&input);
        let frames = mapper.plugin_inputs(registry);
        assert_eq!(frames.len(), 1);
        assert!(!frames[0].controls.buttons["action"].pressed);
        assert_eq!(frames[0].controls.sticks.len(), 1);
        assert_eq!(frames[0].controls.triggers.len(), 1);
        mapper.set_plugin_outputs(vec![OutputFrame {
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
                    value: 160,
                    ..Default::default()
                },
            )]),
        }]);
        let mapped = read(&mapper.remix());
        assert!(mapped.buttons[&Button::South].pressed);
        assert!(mapped.buttons[&Button::East].pressed);
        assert!(mapped.buttons[&Button::West].pressed);
        assert_eq!(mapped.sticks[&Stick::Left], raw.sticks[&Stick::Left]);
        assert_eq!(mapped.triggers[&Trigger::Left].value, 50);
        assert!(mapped.sticks[&Stick::Right].position[0] > 0.2);
        assert_eq!(mapped.triggers[&Trigger::Right].value, 160);
    }
}

#[test]
#[cfg(windows)]
fn registered_contributions_merge_before_native_encoding_for_all_models() {
    use crate::{devices::gamepad::DEVICES, plugins::Registry};
    let root = std::env::temp_dir().join(format!("padnorm-pipeline-{}", std::process::id()));
    let directory = root.join("offline/directory-is-not-id");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("manifest.yaml"), "id: test\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 测试}\nsticks: [{id: aim, name: {en: 摇杆}}]\nbuttons: [{id: action, name: {en: 按钮}}]\ntriggers: [{id: fire, name: {en: 扳机}}]\n").unwrap();
    std::fs::write(
            directory.join("main.lua"),
            r#"
            return {
                init = function() assert(jit.status()) end,
                reset = function() end,
                process = function(input)
                    assert(input.controls.sticks.aim and input.controls.buttons.action)
                    return {
                        sticks = { aim = { position = {0.00003, 0.0} } },
                        buttons = { action = { pressed = true, value = input.controls.triggers.fire.value } },
                        triggers = { fire = { pressed = true, value = 100, delta = 20.0 } },
                    }
                end,
                shutdown = function() end,
            }
        "#,
        )
        .unwrap();
    let registry = Box::leak(Box::new(Registry::load(&root).unwrap()));
    for device in DEVICES {
        let mut profile = Profile {
            layers: std::array::from_fn(|_| Layer::for_device(device)),
        };
        let source = device.buttons[0];
        for layer in &mut profile.layers {
            layer.left_stick_mut().plugin = Some(registry.sticks()[0]);
            layer.left_trigger_mut().plugin = Some(registry.triggers()[0]);
            layer.binding_mut(source).unwrap().target = Target::Plugin {
                plugin: registry.button_targets()[0],
            };
        }
        let input = if device.is_xbox() {
            TestReport::Xbox(crate::devices::gamepad::xbox::InputReport {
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
            TestReport::DualSense(
                crate::devices::gamepad::sony::dualsense::InputReport::from_bytes(bytes).unwrap(),
            )
        };
        let mut mapper = ReportMapper::new(profile.clone(), device);
        mapper.output.registry = std::sync::Arc::new(registry.clone());
        mapper.apply(&input);
        mapper.take_plugin_reset();
        let raw = input.decode(device.buttons).raw;
        let cold = std::time::Instant::now();
        let mut runtime = crate::plugins::runtime::Runtime::new(
            registry,
            crate::plugins::runtime::Wake::new().unwrap(),
        );
        runtime.input(mapper.plugin_inputs(registry));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            runtime.poll();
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
        mapper.set_plugin_outputs(runtime.outputs());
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
                assert!(
                    crate::devices::gamepad::sony::dualsense::buttons::shoulder::l2::pressed(
                        &report
                    )
                );
                assert!(
                    crate::devices::gamepad::sony::dualsense::buttons::face::cross::pressed(
                        &report
                    )
                );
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
        let frames = mapper.plugin_inputs(registry);
        assert_eq!(frames[0].raw, raw);
        assert_eq!(frames[0].controls.triggers["fire"].value, 50);
        assert!(
            !frames[0].controls.buttons["action"].pressed,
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
            runtime.input(mapper.plugin_inputs(registry));
            loop {
                runtime.wake.clear();
                runtime.poll();
                assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
                if runtime.outputs()[0].buttons["action"].value == value {
                    break;
                }
                assert!(started.elapsed() < Duration::from_secs(5));
                unsafe {
                    windows_sys::Win32::System::Threading::WaitForSingleObject(
                        runtime.wake.handle(),
                        1,
                    );
                }
            }
            mapper.set_plugin_outputs(runtime.outputs());
            mapper.remix();
            samples.push(started.elapsed());
        }
        samples.sort();
        eprintln!(
            "{} 软件链路：首次 {:?}，128次稳态 p50 {:?} / p95 {:?}",
            device.id, cold, samples[64], samples[121]
        );
        // 替换贡献在新实体输入到达、插件尚未回复时仍保持处理后位置。
        mapper.set_plugin_outputs(vec![padnorm_plugin_api::OutputFrame {
            sticks: BTreeMap::from([(
                "aim".into(),
                padnorm_plugin_api::StickContribution {
                    position: [0.25, -0.125],
                    mix: padnorm_plugin_api::StickMix::Replace,
                },
            )]),
            ..Default::default()
        }]);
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
            TestReport::Xbox(report) => report.decode().raw.sticks[&Stick::Left].position,
            TestReport::DualSense(report) => {
                report.decode(device.buttons).raw.sticks[&Stick::Left].position
            }
        };
        assert_eq!(
            position(pending),
            position(held),
            "替换结果不得与新输入错位相加"
        );
        assert_eq!(position(mapper.remix()), position(held), "重合不得累积贡献");
        mapper.set_plugin_outputs(vec![]);
        assert_eq!(mapper.remix(), moved, "撤销替换贡献应立即恢复当前实体输入");
        mapper.apply(&input);
        mapper.set_plugin_outputs(vec![]);
        assert_eq!(
            mapper.remix(),
            input,
            "撤销贡献应恢复原始精度：{}",
            device.id
        );
        mapper.replace(profile);
        assert!(mapper.take_plugin_reset());
        assert!(mapper.output.contributions.is_empty());
    }
    std::fs::remove_dir_all(root).unwrap();
    let config = StickConfig {
        circular: true,
        ..Default::default()
    };
    let encoded = crate::devices::gamepad::xbox::encode_position(config.with_plugin(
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
    use crate::{devices::gamepad::DEVICES, plugins::Registry};
    use padnorm_plugin_api::{ConfigValue, InputFrame, Stick, StickInput};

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
    let action = registry.button_targets()[0];
    let axis = registry.sticks()[0];
    let pedal = registry.triggers()[0];

    for device in DEVICES {
        let mut profile = Profile::for_device(device);
        profile.layers[0].left_stick_mut().plugin = Some(axis);
        profile.layers[0].right_stick_mut().plugin = Some(axis);
        assert!(Profile::parse_for_device(&profile.to_yaml().unwrap(), device).is_err());
        profile.layers[0].right_stick_mut().plugin = Some(registry.sticks()[1]);
        profile.layers[0].left_trigger_mut().plugin = Some(pedal);
        profile.layers[0].right_trigger_mut().plugin = Some(pedal);
        assert!(Profile::parse_for_device(&profile.to_yaml().unwrap(), device).is_err());
        profile.layers[0].left_trigger_mut().plugin = None;
        profile.layers[1].right_stick_mut().plugin = Some(axis);

        let layer = &mut profile.layers[0];
        for (button, speed) in device.buttons[..2].iter().zip([21.0, 42.0]) {
            layer.binding_mut(*button).unwrap().target = Target::Plugin { plugin: action };
            layer.set_plugin_value(
                button.plugin_slot(),
                action.key(&registry),
                "speed".into(),
                ConfigValue::Slider(speed),
                &registry,
            );
        }
        // 局部插件获得原始摇杆向量，主体映射仍各自应用死区。
        layer.left_stick_mut().inner_deadzone = 60.0;
        layer.set_plugin_value(
            PluginSlot::Stick(0),
            axis.key(&registry),
            "speed".into(),
            ConfigValue::Slider(110.0),
            &registry,
        );
        let right_trigger = layer.right_trigger_mut();
        right_trigger.actuation = Some(80.0);
        right_trigger.quick_trigger = true;
        let button = *device
            .buttons
            .iter()
            .find(|button| button.trigger_index() == Some(1))
            .unwrap();
        layer.binding_mut(button).unwrap().target = Target::Plugin { plugin: action };
        let yaml = profile.to_yaml().unwrap();
        let profile = Profile::parse_for_device(&yaml, device).unwrap();
        assert!(profile.layers[1].plugin_config().is_empty());
        let mut mapper = ReportMapper::new(profile, device);
        mapper.set_plugin_registry(registry.clone());
        let report = |pressed: u8, left_trigger, right_trigger| {
            if device.is_xbox() {
                TestReport::Xbox(crate::devices::gamepad::xbox::InputReport {
                    buttons: u16::from(pressed) << 12,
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
                TestReport::DualSense(
                    crate::devices::gamepad::sony::dualsense::InputReport::from_bytes(bytes)
                        .unwrap(),
                )
            }
        };
        for (pressed, left, right, button_speed) in [
            (2, 0.501, 0.500, Some(42.0)),
            (3, 0.500, 0.501, Some(42.0)),
            (1, 0.500, 0.560, Some(21.0)),
            (0, 0.501, 0.500, None),
        ] {
            let report = report(pressed, 0, 0);
            let mut input = report.decode(device.buttons);
            input.raw.sticks = [
                (
                    Stick::Left,
                    StickInput {
                        position: [left, 0.0],
                    },
                ),
                (
                    Stick::Right,
                    StickInput {
                        position: [-right, 0.0],
                    },
                ),
            ]
            .into();
            mapper.apply_input(report, input);
            let frames = mapper.plugin_inputs(&registry);
            let frame = &frames[0];
            assert_eq!(frame.controls.sticks["axis"].position, [left, 0.0]);
            assert_eq!(frames[1].controls.sticks["axis"].position, [-right, 0.0]);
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
            assert_eq!(transported.binding_config, frame.binding_config);
        }
        for (value, pressed) in [(128, false), (230, true), (160, false), (0, false)] {
            mapper.apply(&report(0, 0, value));
            let frame = &mapper.plugin_inputs(&registry)[0];
            assert_eq!(
                frame.controls.triggers["pedal"],
                ButtonState { pressed, value }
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
    let plugin = registry.button_targets()[0];
    for device in crate::devices::gamepad::DEVICES {
        let mut profile = Profile::for_device(device);
        for source in &device.buttons[..2] {
            profile.layers[0].binding_mut(*source).unwrap().target = Target::Plugin { plugin };
        }
        let mut mapper = ReportMapper::new(profile, device);
        for (pressed, expected) in [(3, true), (1, true), (0, false)] {
            let input = if device.is_xbox() {
                TestReport::Xbox(crate::devices::gamepad::xbox::InputReport {
                    buttons: u16::from(pressed) << 12,
                    ..Default::default()
                })
            } else {
                let mut bytes = [0; 64];
                bytes[0] = 1;
                bytes[1..5].fill(128);
                bytes[8] = (pressed << 5) | 8;
                TestReport::DualSense(
                    crate::devices::gamepad::sony::dualsense::InputReport::from_bytes(bytes)
                        .unwrap(),
                )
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
fn turbo_jitter_is_stable_within_each_cycle_and_independent_between_bindings() {
    let binding = ButtonBinding {
        turbo: true,
        turbo_jitter_ms: 10,
        ..ButtonBinding::identity(Target::Keyboard {
            keyboard: KeyboardKey::N,
        })
    };
    let input = ButtonState {
        pressed: true,
        value: 73,
    };
    let sequences: [Vec<Duration>; 4] = std::array::from_fn(|_| {
        let mut behavior = ButtonBehavior::default();
        let mut now = Duration::ZERO;
        let mut sequence = Vec::new();
        for _ in 0..64 {
            assert_eq!(behavior.process(input, &binding, now), input);
            let cycle = behavior.turbo_cycle.unwrap();
            assert_eq!(cycle.0, now);
            assert!((Duration::from_millis(90)..=Duration::from_millis(110)).contains(&cycle.1));
            for (elapsed, pressed) in [
                (cycle.1 / 2 - Duration::from_nanos(1), true),
                (cycle.1 / 2, false),
                (cycle.1 - Duration::from_nanos(1), false),
            ] {
                let output = behavior.process(input, &binding, now + elapsed);
                assert_eq!(output.pressed, pressed);
                assert_eq!(output.value, if pressed { 73 } else { 0 });
                assert_eq!(behavior.turbo_cycle, Some(cycle));
            }
            sequence.push(cycle.1);
            now += cycle.1;
        }
        // 长暂停后立即恢复当前周期，不重放错过的输入或循环追赶。
        now += Duration::from_secs(3600);
        assert!(behavior.process(input, &binding, now).pressed);
        assert_eq!(behavior.turbo_cycle.unwrap().0, now);
        behavior.process(ButtonState::default(), &binding, now);
        assert!(behavior.turbo_cycle.is_none());
        behavior.process(input, &binding, now);
        behavior.reset(input);
        assert!(behavior.turbo_cycle.is_none());
        assert!(
            !behavior
                .process(
                    input,
                    &ButtonBinding {
                        toggle: true,
                        ..binding
                    },
                    now
                )
                .pressed
        );
        sequence
    });
    assert!(sequences[0].iter().any(|period| *period != sequences[0][0]));
    for sequence in &sequences[1..] {
        assert_ne!(sequence, &sequences[0]);
    }
}

#[test]
fn turbo_parameter_edits_and_validation_keep_all_sampled_periods_valid() {
    let mut binding = ButtonBinding::identity(Target::Keyboard {
        keyboard: KeyboardKey::N,
    });
    for (interval, jitter, valid) in [
        (100, 10, true),
        (100, 98, true),
        (100, 99, false),
        (2, 0, true),
        (2, 1, false),
        (1, 0, false),
        (0, 0, false),
        (u32::MAX, 0, true),
        (u32::MAX, 1, false),
        (u32::MAX - 10, 10, true),
        (u32::MAX - 10, 11, false),
    ] {
        binding.turbo_interval_ms = interval;
        binding.turbo_jitter_ms = jitter;
        assert_eq!(binding.validate().is_ok(), valid, "{interval} ± {jitter}");
    }
    binding = ButtonBinding::identity(Target::Keyboard {
        keyboard: KeyboardKey::N,
    });
    let [interval, jitter] = ButtonBinding::TURBO_PARAMETERS;
    jitter.edit(&mut binding, 10.0);
    assert_eq!(binding.turbo_jitter_ms, 10);
    interval.edit(&mut binding, 5.0);
    assert_eq!((binding.turbo_interval_ms, binding.turbo_jitter_ms), (5, 3));
    jitter.edit(&mut binding, 100.0);
    assert_eq!(binding.turbo_jitter_ms, 3);
    interval.edit(&mut binding, 2.0);
    assert_eq!((binding.turbo_interval_ms, binding.turbo_jitter_ms), (2, 0));
    assert_eq!((jitter.range)(&binding), 0.0..=0.0);
    assert!(binding.validate().is_ok());
    let before = binding;
    interval.edit(&mut binding, f32::NAN);
    assert_eq!(binding, before);
}
