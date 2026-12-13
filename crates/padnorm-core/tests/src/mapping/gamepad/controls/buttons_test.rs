use super::*;
use crate::mapping::keyboard::Key as KeyboardKey;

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
            assert_eq!(
                behavior.process(input, input.value, &binding, now),
                (input, input.value)
            );
            let cycle = behavior.turbo_cycle.unwrap();
            assert_eq!(cycle.0, now);
            assert!((Duration::from_millis(90)..=Duration::from_millis(110)).contains(&cycle.1));
            for (elapsed, pressed) in [
                (cycle.1 / 2 - Duration::from_nanos(1), true),
                (cycle.1 / 2, false),
                (cycle.1 - Duration::from_nanos(1), false),
            ] {
                let (output, raw) = behavior.process(input, input.value, &binding, now + elapsed);
                assert_eq!(raw, output.value);
                assert_eq!(output.pressed, pressed);
                assert_eq!(output.value, if pressed { 73 } else { 0 });
                assert_eq!(behavior.turbo_cycle, Some(cycle));
            }
            sequence.push(cycle.1);
            now += cycle.1;
        }
        // 长暂停后立即恢复当前周期，不重放错过的输入或循环追赶。
        now += Duration::from_secs(3600);
        assert!(
            behavior
                .process(input, input.value, &binding, now)
                .0
                .pressed
        );
        assert_eq!(behavior.turbo_cycle.unwrap().0, now);
        behavior.process(ButtonState::default(), 0, &binding, now);
        assert!(behavior.turbo_cycle.is_none());
        behavior.process(input, input.value, &binding, now);
        behavior.reset(input.pressed);
        assert!(behavior.turbo_cycle.is_none());
        assert!(
            !behavior
                .process(
                    input,
                    input.value,
                    &ButtonBinding {
                        toggle: true,
                        ..binding.clone()
                    },
                    now
                )
                .0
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
    let (interval, jitter) = (ButtonBinding::TURBO_INTERVAL, ButtonBinding::TURBO_JITTER);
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
    let before = binding.clone();
    interval.edit(&mut binding, f32::NAN);
    assert_eq!(binding, before);
}
