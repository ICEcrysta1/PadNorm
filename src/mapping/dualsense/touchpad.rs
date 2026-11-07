//! DualSense 触摸板左右分区配置与轻触、按压的原始状态识别。

use serde::{Deserialize, Serialize};

use crate::devices::gamepad::sony::dualsense::{
    InputReport, buttons::system::touchpad_click, touchpad,
};

use super::super::ButtonBinding;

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
pub(super) struct TouchpadState {
    recent: [bool; 2],
}

impl TouchpadState {
    /// 返回左轻触、左按压、右轻触、右按压，以及完全没有定位信息的原始按压。
    pub(super) fn process(
        &mut self,
        input: &InputReport,
        output: &mut InputReport,
        touch_mapped: [bool; 2],
    ) -> ([bool; 4], bool) {
        let mut regions = [false; 2];
        let pressed = touchpad_click::pressed(input);
        for (index, contact) in touchpad::contacts(input).into_iter().enumerate() {
            if contact.active {
                // DualSense触摸坐标宽度为1920；中心归右分区。
                let side = usize::from(contact.x >= 960);
                regions[side] = true;
                if !pressed && touch_mapped[side] {
                    // 映射轻触消费该原始触点，仅置活动标志，保留ID、坐标及其余字段。
                    output.as_bytes_mut()[33 + index * 4] |= 0x80;
                }
            }
        }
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
