use super::*;
use crate::mapping::gamepad::outputs::{dualsense::decode_stick, xbox::decode_i16};

impl StickConfig {
    /// 死区与曲线作用于整体半径，统一缩放两个分量，保持原方向。
    pub(crate) fn apply_u8(&self, position: [u8; 2]) -> [u8; 2] {
        apply_u8(self, position, StickContribution::default())
    }
}

#[test]
fn deadzone_edits_stop_at_boundaries_without_rewriting_valid_fractions() {
    for (inner, outer, index, value, expected) in [
        (5.0, 80.0, 0, 80.0, [79.0, 80.0]),
        (5.0, 80.0, 0, 95.0, [79.0, 80.0]),
        (5.0, 80.0, 1, 5.0, [5.0, 6.0]),
        (5.0, 80.0, 1, 0.0, [5.0, 6.0]),
        (0.0, 100.0, 0, 100.0, [99.0, 100.0]),
        (0.0, 100.0, 1, 0.0, [0.0, 1.0]),
        (0.0, 100.0, 0, -10.0, [0.0, 100.0]),
        (0.0, 100.0, 1, 110.0, [0.0, 100.0]),
        (0.0, 0.5, 0, 1.0, [0.0, 0.5]),
        (99.5, 100.0, 1, 99.0, [99.5, 100.0]),
        (12.5, 12.75, 0, 12.625, [12.625, 12.75]),
        (12.5, 12.75, 1, 12.625, [12.5, 12.625]),
        (12.5, 12.75, 0, 12.75, [11.75, 12.75]),
        (12.5, 12.75, 1, 12.5, [12.5, 13.5]),
        (12.5, 12.75, 0, f32::NAN, [12.5, 12.75]),
        (12.5, 12.75, 1, f32::NAN, [12.5, 12.75]),
        (12.5, 12.75, 0, f32::INFINITY, [12.5, 12.75]),
        (12.5, 12.75, 1, f32::INFINITY, [12.5, 12.75]),
        (12.5, 12.75, 0, f32::NEG_INFINITY, [12.5, 12.75]),
        (12.5, 12.75, 1, f32::NEG_INFINITY, [12.5, 12.75]),
    ] {
        let mut stick = StickConfig {
            inner_deadzone: inner,
            outer_deadzone: outer,
            ..StickConfig::default()
        };
        let mut trigger = TriggerConfig {
            inner_deadzone: inner,
            outer_deadzone: outer,
            ..TriggerConfig::default()
        };
        StickConfig::NUMBER_PARAMETERS[index].edit(&mut stick, value);
        TriggerConfig::NUMBER_PARAMETERS[index].edit(&mut trigger, value);
        assert_eq!([stick.inner_deadzone, stick.outer_deadzone], expected);
        assert_eq!([trigger.inner_deadzone, trigger.outer_deadzone], expected);
        assert!(stick.validate().is_ok());
        assert!(trigger.validate().is_ok());
    }
}

#[test]
fn numeric_edits_preserve_sensitivity_precision_and_optional_actuation() {
    let sensitivity = StickConfig::NUMBER_PARAMETERS[2];
    let mut stick = StickConfig {
        inner_deadzone: 12.5,
        outer_deadzone: 12.75,
        sensitivity: 3.125,
        ..StickConfig::default()
    };
    assert_eq!((sensitivity.value)(&stick), Some(3.125));
    assert_eq!(*((sensitivity.range)(&stick)).end(), 3.125);
    sensitivity.edit(&mut stick, 1.236);
    assert_eq!(stick.sensitivity, 1.24);
    assert_eq!((sensitivity.display)(stick.sensitivity), "1.24×");
    sensitivity.edit(&mut stick, 0.0);
    assert_eq!(stick.sensitivity, 0.01);
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        sensitivity.edit(&mut stick, invalid);
        assert_eq!(stick.sensitivity, 0.01);
    }
    assert_eq!([stick.inner_deadzone, stick.outer_deadzone], [12.5, 12.75]);
    assert!(stick.validate().is_ok());

    let actuation = TriggerConfig::NUMBER_PARAMETERS[2];
    let mut trigger = TriggerConfig::default();
    assert_eq!((actuation.value)(&trigger), None);
    actuation.edit(&mut trigger, 30.5);
    assert_eq!(trigger.actuation, None);
    trigger.actuation = Some(15.0);
    actuation.edit(&mut trigger, 30.5);
    assert_eq!(trigger.actuation, Some(30.5));
    assert_eq!((actuation.display)(30.5), "30.5%");
    for (value, expected) in [(-1.0, 0.0), (101.0, 100.0), (12.625, 12.625)] {
        actuation.edit(&mut trigger, value);
        assert_eq!(trigger.actuation, Some(expected));
        assert!(trigger.validate().is_ok());
    }
}

#[test]
fn response_curve_includes_stick_sensitivity_and_saturation() {
    for sensitivity in [0.5_f64, 1.0, 2.0] {
        let config = StickConfig {
            inner_deadzone: 20.0,
            outer_deadzone: 80.0,
            curve: Curve::EaseIn,
            sensitivity,
            ..StickConfig::default()
        };
        let points = config.response_curve();
        assert_eq!(points.len(), 256);
        assert_eq!(points[0], [0.0, 0.0]);
        assert_eq!(points[255], [1.0, sensitivity.min(1.0)]);
        assert_eq!(points[51][1], 0.0);
        // 饱和平台仍经过浮点向量缩放，允许机器精度内的舍入差异。
        assert!(
            points
                .windows(2)
                .all(|pair| pair[0][1] <= pair[1][1] + f64::EPSILON)
        );
        if sensitivity == 2.0 {
            assert!((points[180][1] - 1.0).abs() <= f64::EPSILON);
        }
    }
}

#[test]
fn response_curve_preserves_trigger_activation_source_and_processed_threshold() {
    let native = TriggerConfig {
        output_mode: TriggerOutput::Digital,
        ..TriggerConfig::default()
    };
    assert!(native.response_curve(None).is_none());
    assert!(TriggerConfig::default().response_curve(None).is_some());

    let threshold = crate::mapping::gamepad::device::models::XBOX_TRIGGER_THRESHOLD;
    let points = native.response_curve(Some(threshold)).unwrap();
    assert_eq!(points[usize::from(threshold)][1], 0.0);
    assert_eq!(points[usize::from(threshold) + 1][1], 1.0);

    let custom = TriggerConfig {
        inner_deadzone: 20.0,
        outer_deadzone: 80.0,
        curve: Curve::EaseIn,
        actuation: Some(25.0),
        quick_trigger: true,
        ..native
    };
    let points = custom.response_curve(None).unwrap();
    assert_eq!(points[127][1], 0.0);
    assert_eq!(points[128][1], 1.0);
    assert_eq!(points[255], [1.0, 1.0]);
}

#[test]
fn custom_curve_round_trips_and_matches_stick_and_trigger_output() {
    let mut stick: StickConfig = serde_saphyr::from_str("curve: ease_in").unwrap();
    assert_eq!(stick.curve_parameters.strength, 1.0);
    let initial = stick.response_curve();
    stick.curve_parameters.strength = 4.0;
    assert!(stick.response_curve()[100][1] < initial[100][1]);
    stick.curve_parameters.strength = 4.01;
    assert!(stick.validate().is_err());
    stick.curve_parameters.strength = 4.0;
    stick.curve = Curve::Custom;
    assert_eq!(stick.curve_parameters.points(), &DEFAULT_POINTS);
    stick
        .curve_parameters
        .set_point(0, [None, Some(80.25)], 0.01);
    stick.curve_parameters.set_point_count(9);
    assert_eq!(stick.curve_parameters.points().len(), 5);
    assert!(stick.curve_parameters.points().contains(&[50.0, 80.25]));
    stick.curve_parameters.set_point_count(0);
    assert_eq!(stick.curve_parameters.points().len(), 1);
    let samples = stick.response_curve();

    let yaml = serde_saphyr::to_string(&stick).unwrap();
    let restored: StickConfig = serde_saphyr::from_str(&yaml).unwrap();
    assert_eq!(restored, stick);
    restored.validate().unwrap();
    let trigger = TriggerConfig {
        curve: restored.curve,
        curve_parameters: restored.curve_parameters.clone(),
        ..Default::default()
    };
    trigger.validate().unwrap();
    let points = trigger.response_curve(None).unwrap();
    for ([_, stick], [_, trigger]) in samples.into_iter().zip(points) {
        assert!((stick - trigger).abs() <= 0.5 / 255.0);
    }
    stick.curve_parameters.points[0][0] = -0.01;
    assert!(stick.validate().is_err());
}

#[test]
fn custom_curve_passes_movable_points_with_continuous_tangents() {
    let mut parameters = CurveParameters::default();
    parameters.set_point_count(3);
    let [left, middle, right] = <[usize; 3]>::try_from(parameters.point_ids()).unwrap();
    parameters.set_point(left, [Some(20.0), Some(15.0)], 0.01);
    parameters.set_point(middle, [None, Some(90.0)], 0.01);
    parameters.set_point(right, [Some(80.0), Some(20.0)], 0.01);
    assert_eq!(
        parameters.points(),
        &[[20.0, 15.0], [50.0, 90.0], [80.0, 20.0]]
    );
    assert_eq!(parameters.interpolate(50.0), 90.0);
    let epsilon = 0.001;
    let left_value = parameters.interpolate(50.0 - epsilon);
    let right_value = parameters.interpolate(50.0 + epsilon);
    assert!(((90.0 - left_value) / epsilon).abs() < 0.001);
    assert!(((right_value - 90.0) / epsilon).abs() < 0.001);
    assert!(
        (200..=800)
            .all(|x| { (15.0..=90.0).contains(&parameters.interpolate(f64::from(x) / 10.0)) })
    );
    assert_eq!(response(0.2, 20.0, 80.0, Curve::Custom, &parameters), 0.0);
    let (samples, markers) = parameters.preview([0.25, 0.75], 1.0, |x| {
        response(x, 25.0, 75.0, Curve::Custom, &parameters)
    });
    assert_eq!(
        markers,
        [
            (left, [0.35, 0.15]),
            (middle, [0.5, 0.9]),
            (right, [0.65, 0.2])
        ]
    );
    assert!(markers.iter().all(|(_, [x, y])| {
        samples
            .iter()
            .any(|[sx, sy]| x == sx && (y - sy).abs() < 1e-12)
    }));
    parameters.set_point(left, [Some(49.5), None], 0.01);
    let (samples, _) = parameters.preview([0.0, 1.0], 1.0, |x| {
        response(x, 0.0, 100.0, Curve::Custom, &parameters)
    });
    assert!(
        samples
            .iter()
            .filter(|point| (0.495..0.5).contains(&point[0]))
            .count()
            >= 32
    );

    let yaml = "curve: custom\ncurve_parameters:\n  points: [[10, 10], [20, 20], [30, 30], [40, 40], [50, 75], [60, 60]]";
    let config: StickConfig = serde_saphyr::from_str(yaml).unwrap();
    assert_eq!(config.curve_parameters.points().len(), 6);
    assert!(config.validate().is_err());
}

#[test]
fn custom_curve_has_no_extra_inflection_in_first_or_last_segment() {
    let mut parameters = CurveParameters::default();
    for (point, direction) in [([25.0, 75.0], -1.0), ([75.0, 25.0], 1.0)] {
        parameters.points[0] = point;
        for index in 0..=1 {
            let segment = parameters.knots().segment(index);
            let values: Vec<_> = (0..=64)
                .map(|step| segment.output(f64::from(step) / 64.0))
                .collect();
            assert!(values.windows(2).all(|pair| pair[0] <= pair[1]));
            assert!(
                values
                    .windows(3)
                    .all(|p| { direction * ((p[2] - p[1]) - (p[1] - p[0])) >= -1e-10 }),
                "控制点 {point:?} 的第 {index} 段出现反弯"
            );
        }
    }
}

#[test]
fn curve_points_keep_identity_when_crossing_and_can_reach_both_edges() {
    let mut parameters = CurveParameters::default();
    parameters.set_point_count(3);
    let [left, middle, right] = <[usize; 3]>::try_from(parameters.point_ids()).unwrap();
    parameters.set_point(middle, [Some(75.0), Some(38.0)], 1.0);
    assert_eq!(parameters.points()[1], [74.0, 38.0]);
    parameters.set_point(middle, [Some(75.0), None], 1.0);
    assert_eq!(parameters.points()[1], [74.0, 38.0]);
    parameters.set_point(middle, [Some(100.0), None], 1.0);
    parameters.set_point(left, [Some(0.0), Some(12.0)], 0.01);
    assert_eq!(parameters.point_ids(), [left, right, middle]);
    parameters.validate().unwrap();
    assert_eq!(parameters.interpolate(0.0), 12.0);
    assert_eq!(parameters.interpolate(100.0), 38.0);
    assert_eq!(response(0.2, 20.0, 80.0, Curve::Custom, &parameters), 0.0);
    let yaml = serde_saphyr::to_string(&parameters).unwrap();
    let saved: CurveParameters = serde_saphyr::from_str(&yaml).unwrap();
    assert_eq!(saved, parameters);
    assert!(!parameters.remove_point(right));
    assert!(!parameters.remove_point(middle));
    assert!(parameters.remove_point(left));
    assert_eq!(parameters.points(), &DEFAULT_POINTS);
}

#[test]
fn default_preserves_every_stick_and_trigger_value_and_original_button_bit() {
    let stick = StickConfig::default();
    let trigger = TriggerConfig::default();
    let mut state = TriggerState::default();
    for x in 0..=255 {
        for y in 0..=255 {
            assert_eq!(stick.apply_u8([x, y]), [x, y]);
        }
        for pressed in [false, true] {
            assert_eq!(state.process(&trigger, x, pressed), (x, pressed));
        }
    }
}

#[test]
fn deadzones_saturate_and_curve_presets_have_distinct_midpoints() {
    let stick = StickConfig {
        inner_deadzone: 20.0,
        outer_deadzone: 80.0,
        ..StickConfig::default()
    };
    assert_eq!(stick.apply_u8([140, 110]), [128, 128]);
    assert_eq!(stick.apply_u8([255, 0]), [255, 0]);
    let trigger = TriggerConfig {
        inner_deadzone: 20.0,
        outer_deadzone: 80.0,
        ..TriggerConfig::default()
    };
    let mut state = TriggerState::default();
    assert_eq!(state.process(&trigger, 51, true), (0, false));
    assert_eq!(state.process(&trigger, 204, true), (255, true));
    let linear = state.process(&trigger, 128, true).0;
    let slow = state
        .process(
            &TriggerConfig {
                curve: Curve::EaseIn,
                ..trigger.clone()
            },
            128,
            true,
        )
        .0;
    let fast = state
        .process(
            &TriggerConfig {
                curve: Curve::EaseOut,
                ..trigger
            },
            128,
            true,
        )
        .0;
    assert!((127..=129).contains(&linear));
    assert!(slow < linear && linear < fast);
}

#[test]
fn radial_curves_preserve_direction_and_equal_distance_response() {
    for curve in [Curve::Linear, Curve::EaseIn, Curve::EaseOut] {
        for inner_deadzone in [0.0, 50.0, 75.0] {
            let config = StickConfig {
                curve,
                inner_deadzone,
                ..StickConfig::default()
            };
            // 60² + 80² = 100²：轴向和斜向有完全相同的输入半径。
            let [axis, _] = config.apply_u8([228, 128]).map(decode_stick);
            let [x, y] = config.apply_u8([188, 208]).map(decode_stick);
            assert!(
                (axis - x.hypot(y)).abs() < 0.01,
                "{config:?}: {axis} != [{x}, {y}]"
            );
            // 只允许最终8位舍入的误差，方向不能随曲线或死区偏向某条轴。
            assert!((0.8 * x - 0.6 * y).abs() < 0.006, "{config:?}: [{x}, {y}]");
        }
    }
}

#[test]
fn radial_deadzone_keeps_small_axis_components_outside_the_center() {
    let config = StickConfig {
        inner_deadzone: 50.0,
        ..StickConfig::default()
    };
    assert_eq!(config.apply_u8([168, 168]), [128, 128]);
    // 两个分量各自不足50%，但合成半径已超出死区，应一起开始输出。
    assert_ne!(config.apply_u8([178, 178]), [128, 128]);
    let [x, y] = config.apply_u8([148, 228]).map(decode_stick);
    assert!(x > 0.0 && y > 0.0);
    assert!((x - 0.2 * y).abs() < 0.005);
    assert!(config.apply_u8([129, 228])[0] > 128);
}

#[test]
fn stick_sensitivity_inversion_and_circle_are_opt_in() {
    let tuned = StickConfig {
        sensitivity: 2.0,
        invert_y: true,
        ..StickConfig::default()
    };
    assert_eq!(tuned.apply_u8([160, 128]), [192, 128]);
    assert_eq!(tuned.apply_u8([160, 255]), [160, 0]);
    assert_eq!(StickConfig::default().apply_u8([255, 255]), [255, 255]);
    let circular = StickConfig {
        circular: true,
        ..StickConfig::default()
    };
    for corner in [[0, 0], [0, 255], [255, 0], [255, 255]] {
        let [x, y] = circular.apply_u8(corner).map(decode_stick);
        assert!(x.hypot(y) <= 1.0);
    }
    assert_eq!(circular.apply_u8([128, 0]), [128, 0]);
    assert_eq!(circular.apply_u8([128, 128]), [128, 128]);
    assert_eq!(circular.apply_u8([159, 128]), [159, 128]);
}

#[test]
fn replacement_quantization_is_independent_of_physical_stick_position() {
    for circular in [false, true] {
        let config = StickConfig {
            circular,
            ..Default::default()
        };
        let fixed = StickContribution {
            position: [0.25, -0.125],
            mix: StickMix::Replace,
        };
        assert_eq!(apply_u8(&config, [128, 128], fixed), [160, 144]);
        assert_eq!(apply_i16(&config, [0, 0], fixed), [8192, -4096]);
        for position in [[0.25, -0.125], [1.0, 0.0], [0.707, 0.707], [2.0, 1.0]] {
            let contribution = StickContribution {
                position,
                mix: StickMix::Replace,
            };
            let ds = apply_u8(&config, [128, 128], contribution);
            let xbox = apply_i16(&config, [0, 0], contribution);
            for input in [[0, 0], [0, 255], [255, 0], [255, 255], [160, 144]] {
                assert_eq!(
                    apply_u8(&config, input, contribution),
                    ds,
                    "DS替换输出不得继承实体输入的量化方式：{input:?}, {position:?}"
                );
            }
            for input in [
                [i16::MIN, i16::MIN],
                [i16::MIN, i16::MAX],
                [i16::MAX, i16::MIN],
                [i16::MAX, i16::MAX],
            ] {
                assert_eq!(
                    apply_i16(&config, input, contribution),
                    xbox,
                    "Xbox替换输出不得继承实体输入的量化方式：{input:?}, {position:?}"
                );
            }
            if circular {
                let [x, y] = ds.map(decode_stick);
                assert!(x.hypot(y) <= 1.0);
                let [x, y] = xbox.map(decode_i16);
                assert!(x.hypot(y) <= 1.0);
            }
        }
    }
}

#[test]
fn circular_bound_survives_quantization_for_every_input() {
    for curve in [Curve::Linear, Curve::EaseIn, Curve::EaseOut] {
        for sensitivity in [0.8, 1.0, 1.25] {
            for (inner_deadzone, outer_deadzone) in [(0.0, 100.0), (12.5, 80.0)] {
                let config = StickConfig {
                    curve,
                    sensitivity,
                    inner_deadzone,
                    outer_deadzone,
                    invert_y: true,
                    circular: true,
                    plugin: None,
                    curve_parameters: CurveParameters::default(),
                };
                for x in 0..=255 {
                    for y in 0..=255 {
                        let output = config.apply_u8([x, y]);
                        let [dx, dy] = output.map(|value| i64::from(value) - 128);
                        let sx = if dx < 0 { 128 } else { 127 };
                        let sy = if dy < 0 { 128 } else { 127 };
                        // 用整数验证最终报告的圆形边界，避免浮点容差掩盖越界。
                        assert!(
                            dx * dx * sy * sy + dy * dy * sx * sx <= sx * sx * sy * sy,
                            "{config:?}: [{x}, {y}] -> {output:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn quick_trigger_releases_on_retreat_and_rearms_on_increase() {
    let config = TriggerConfig {
        actuation: Some(50.0),
        quick_trigger: true,
        ..TriggerConfig::default()
    };
    let mut state = TriggerState::default();
    for (value, expected) in [
        (100, false),
        (160, true),
        (160, true),
        (150, false),
        (151, true),
        (0, false),
        (100, false),
    ] {
        assert_eq!(state.process(&config, value, false), (value, expected));
    }
    assert!(state.process(&config, 160, false).1);
    state = TriggerState::default();
    assert!(!state.process(&config, 100, false).1);
}

#[test]
fn digital_trigger_uses_actuation_and_deadzones() {
    let config = TriggerConfig {
        inner_deadzone: 20.0,
        outer_deadzone: 80.0,
        actuation: Some(50.0),
        output_mode: TriggerOutput::Digital,
        ..TriggerConfig::default()
    };
    let mut state = TriggerState::default();
    assert_eq!(state.process(&config, 51, true), (0, false));
    assert_eq!(state.process(&config, 127, true), (0, false));
    assert_eq!(state.process(&config, 128, false), (255, true));
    assert_eq!(state.process(&config, 204, false), (255, true));
}

#[test]
fn invalid_deadzone_and_non_finite_parameters_are_rejected() {
    for (inner, outer) in [
        (20.0, 20.0),
        (-1.0, 100.0),
        (0.0, 101.0),
        (f64::NAN, 100.0),
        (0.0, f64::INFINITY),
    ] {
        assert!(
            StickConfig {
                inner_deadzone: inner,
                outer_deadzone: outer,
                ..StickConfig::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            TriggerConfig {
                inner_deadzone: inner,
                outer_deadzone: outer,
                ..TriggerConfig::default()
            }
            .validate()
            .is_err()
        );
    }
    assert!(
        StickConfig {
            sensitivity: f64::NAN,
            ..StickConfig::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        TriggerConfig {
            actuation: Some(f64::INFINITY),
            ..TriggerConfig::default()
        }
        .validate()
        .is_err()
    );
    // 极小但有效的区间不能在百分比换算时下溢为 0/0，导致中心跳变。
    let narrow = StickConfig {
        outer_deadzone: f64::from_bits(1),
        ..StickConfig::default()
    };
    assert!(narrow.validate().is_ok());
    assert_eq!(narrow.apply_u8([128, 128]), [128, 128]);
}

fn apply_u8(config: &StickConfig, position: [u8; 2], contribution: StickContribution) -> [u8; 2] {
    let [x, y] = position.map(decode_stick);
    crate::mapping::gamepad::outputs::dualsense::encode_position(
        config.with_plugin(StickInput { position: [x, -y] }, contribution),
    )
}

fn apply_i16(
    config: &StickConfig,
    position: [i16; 2],
    contribution: StickContribution,
) -> [i16; 2] {
    crate::mapping::gamepad::outputs::xbox::encode_position(config.with_plugin(
        StickInput {
            position: position.map(decode_i16),
        },
        contribution,
    ))
}
