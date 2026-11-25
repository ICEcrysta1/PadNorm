//! 抽象按键绑定、连发与切换处理。

use std::{
    hash::{BuildHasher, RandomState},
    io,
    time::Duration,
};

use padnorm_plugin_api::{ButtonState, Processor};
use serde::{Deserialize, Serialize};

use crate::mapping::gamepad::{NumberParameter, Target};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct ButtonBinding {
    pub(crate) target: Target,
    #[serde(default)]
    pub(crate) turbo: bool,
    /// 一个按下加松开的完整周期；默认 100ms，即每秒 10 次，按下占一半。
    #[serde(default = "default_turbo_interval_ms")]
    pub(crate) turbo_interval_ms: u32,
    /// 每个完整周期独立采样的正负偏移；0 保持固定周期。
    #[serde(default)]
    pub(crate) turbo_jitter_ms: u32,
    #[serde(default)]
    pub(crate) toggle: bool,
    /// Shift 激活期间，将触发它的输入继续交给目标层映射。
    #[serde(default)]
    pub(crate) pass_through_shift: bool,
}

const fn default_turbo_interval_ms() -> u32 {
    100
}

impl ButtonBinding {
    pub(crate) const TURBO_PARAMETERS: [NumberParameter<Self>; 2] = [
        NumberParameter {
            label: || i18n!(mapping_turbo_period),
            step: 1.0,
            display: |value| format!("{value} ms"),
            value: |binding| Some(f64::from(binding.turbo_interval_ms)),
            range: |binding| 2.0..=f64::from(binding.turbo_interval_ms.max(1000)),
            write: |binding, value| {
                binding.turbo_interval_ms = value.round() as u32;
                binding.turbo_jitter_ms = binding
                    .turbo_jitter_ms
                    .min(Self::max_turbo_jitter(binding.turbo_interval_ms));
            },
        },
        NumberParameter {
            label: || i18n!(mapping_turbo_jitter),
            step: 1.0,
            display: |value| format!("{value} ms"),
            value: |binding| Some(f64::from(binding.turbo_jitter_ms)),
            range: |binding| 0.0..=f64::from(Self::max_turbo_jitter(binding.turbo_interval_ms)),
            write: |binding, value| binding.turbo_jitter_ms = value.round() as u32,
        },
    ];

    pub(crate) fn identity(target: impl Into<Target>) -> Self {
        Self {
            target: target.into(),
            turbo: false,
            turbo_interval_ms: default_turbo_interval_ms(),
            turbo_jitter_ms: 0,
            toggle: false,
            pass_through_shift: false,
        }
    }

    fn max_turbo_jitter(interval: u32) -> u32 {
        interval.saturating_sub(2).min(u32::MAX - interval)
    }

    pub(crate) fn validate(&self) -> io::Result<()> {
        Self::validate_turbo_target(self.target, self.turbo)?;
        Self::validate_turbo_timing(self.turbo_interval_ms, self.turbo_jitter_ms)
    }

    pub(crate) fn validate_turbo_target(target: Target, turbo: bool) -> io::Result<()> {
        if matches!(target, Target::System { .. }) && turbo {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_mapping_shift_turbo),
            ));
        }
        Ok(())
    }

    pub(crate) fn validate_turbo_timing(interval: u32, jitter: u32) -> io::Result<()> {
        if interval < 2 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_mapping_turbo_interval),
            ));
        }
        if jitter > Self::max_turbo_jitter(interval) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_mapping_turbo_jitter),
            ));
        }
        Ok(())
    }
}

/// 连发、切换和按下沿只维护一份行为实现，不依赖报告协议。
#[derive(Default)]
pub(in crate::mapping::gamepad) struct ButtonBehavior {
    previous: bool,
    latched: bool,
    latched_values: [u8; 2],
    turbo_cycle: Option<(Duration, Duration)>,
    random: RandomState,
}

impl Processor for ButtonBehavior {
    const ID: &'static str = "builtin_button";
    const NAME: &'static str = "内置按键";

    type Config = ButtonBinding;
    type Input = ButtonState;
    type Output = ButtonState;

    fn validate_config(binding: &ButtonBinding) -> io::Result<()> {
        ButtonBinding::validate_turbo_timing(binding.turbo_interval_ms, binding.turbo_jitter_ms)
    }

    fn reset(&mut self, baseline: ButtonState) {
        self.previous = baseline.pressed;
        self.latched = false;
        self.latched_values = [0; 2];
        self.turbo_cycle = None;
    }

    fn process(
        &mut self,
        input: ButtonState,
        binding: &ButtonBinding,
        now: std::time::Duration,
    ) -> ButtonState {
        self.process_with_travel(input, input.value, binding, now).0
    }
}

impl ButtonBehavior {
    /// 扳机的已校准行程与原始行程共用按键切换和连发状态。
    pub(in crate::mapping::gamepad) fn process_with_travel(
        &mut self,
        input: ButtonState,
        raw_value: u8,
        binding: &ButtonBinding,
        now: Duration,
    ) -> (ButtonState, u8) {
        let ButtonState {
            pressed: down,
            value: source_value,
        } = input;
        let values = [source_value, raw_value];
        if binding.toggle && down && !self.previous {
            self.latched = !self.latched;
            self.latched_values = values;
        }
        let active = if binding.toggle { self.latched } else { down };
        let pulse = if binding.turbo && active {
            let sample = |started| {
                let jitter = u64::from(binding.turbo_jitter_ms);
                let interval = u64::from(binding.turbo_interval_ms);
                let millis = if jitter == 0 {
                    interval
                } else {
                    interval - jitter + self.random.hash_one(started) % (2 * jitter + 1)
                };
                Duration::from_millis(millis)
            };
            let (started, period) = self.turbo_cycle.get_or_insert_with(|| (now, sample(now)));
            if binding.turbo_jitter_ms != 0 && now.saturating_sub(*started) >= *period {
                *started += *period;
                *period = sample(*started);
                // 长暂停不补发错过的脉冲，也不逐周期循环追赶。
                if now.saturating_sub(*started) >= *period {
                    *started = now;
                    *period = sample(now);
                }
            }
            let period = period.as_nanos();
            now.saturating_sub(*started).as_nanos() % period < period / 2
        } else {
            self.turbo_cycle = None;
            active
        };
        let [value, raw_value] = if (binding.toggle || binding.turbo) && !pulse {
            [0; 2]
        } else if binding.toggle {
            self.latched_values
        } else {
            values
        };
        self.previous = down;
        (
            ButtonState {
                pressed: pulse,
                value,
            },
            raw_value,
        )
    }

    pub(in crate::mapping::gamepad) fn held(&self, binding: &ButtonBinding) -> bool {
        if binding.toggle {
            self.latched
        } else {
            self.previous
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/controls/buttons_test.rs"]
mod tests;
