//! 触摸板左右分区配置与轻触、按压状态。

use serde::{Deserialize, Serialize};

use crate::mapping::gamepad::ButtonBinding;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TouchpadSide {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TouchpadAction {
    Touch,
    Press,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TouchpadRegionConfig {
    pub(crate) touch: Option<ButtonBinding>,
    pub(crate) press: Option<ButtonBinding>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TouchpadConfig {
    pub(crate) left: TouchpadRegionConfig,
    pub(crate) right: TouchpadRegionConfig,
}

impl TouchpadConfig {
    pub(crate) fn region(&self, side: TouchpadSide) -> &TouchpadRegionConfig {
        match side {
            TouchpadSide::Left => &self.left,
            TouchpadSide::Right => &self.right,
        }
    }

    pub(crate) fn region_mut(&mut self, side: TouchpadSide) -> &mut TouchpadRegionConfig {
        match side {
            TouchpadSide::Left => &mut self.left,
            TouchpadSide::Right => &mut self.right,
        }
    }

    pub(in crate::mapping) fn bindings(&self) -> [Option<ButtonBinding>; 4] {
        [
            self.left.touch,
            self.left.press,
            self.right.touch,
            self.right.press,
        ]
    }
}

#[derive(Default)]
pub(in crate::mapping::gamepad) struct TouchpadState {
    recent: [bool; 2],
}

impl TouchpadState {
    /// 返回左轻触、左按压、右轻触、右按压，以及完全没有定位信息的原始按压。
    pub(in crate::mapping::gamepad) fn process(
        &mut self,
        regions: [bool; 2],
        pressed: bool,
    ) -> ([bool; 4], bool) {
        if regions.iter().any(|active| *active) {
            self.recent = regions;
        }
        let press_regions = if pressed { self.recent } else { [false; 2] };
        (
            [
                regions[0] && !pressed,
                press_regions[0],
                regions[1] && !pressed,
                press_regions[1],
            ],
            pressed && !press_regions.iter().any(|active| *active),
        )
    }
}
