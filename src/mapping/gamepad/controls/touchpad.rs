//! 触摸板左右分区配置与轻触、按压状态。

use serde::Deserialize;
use serde::Serialize;

use crate::mapping::gamepad::ButtonBinding;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum TouchpadSide {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum TouchpadAction {
    Touch,
    Press,
}

impl TouchpadSide {
    pub(crate) const ALL: [Self; 2] = [Self::Left, Self::Right];

    pub(in crate::mapping::gamepad) const fn index(self) -> usize {
        self as usize
    }

    pub(in crate::mapping::gamepad) const fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

impl TouchpadAction {
    pub(crate) const ALL: [Self; 2] = [Self::Touch, Self::Press];

    pub(in crate::mapping::gamepad) const fn index(self) -> usize {
        self as usize
    }

    pub(in crate::mapping::gamepad) const fn name(self) -> &'static str {
        match self {
            Self::Touch => "touch",
            Self::Press => "press",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct TouchpadRegionConfig {
    pub(crate) touch: Option<ButtonBinding>,
    pub(crate) press: Option<ButtonBinding>,
}

impl std::ops::Index<TouchpadAction> for TouchpadRegionConfig {
    type Output = Option<ButtonBinding>;

    fn index(&self, action: TouchpadAction) -> &Self::Output {
        match action {
            TouchpadAction::Touch => &self.touch,
            TouchpadAction::Press => &self.press,
        }
    }
}

impl std::ops::IndexMut<TouchpadAction> for TouchpadRegionConfig {
    fn index_mut(&mut self, action: TouchpadAction) -> &mut Self::Output {
        match action {
            TouchpadAction::Touch => &mut self.touch,
            TouchpadAction::Press => &mut self.press,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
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

    pub(crate) fn bindings(&self) -> impl Iterator<Item = &ButtonBinding> {
        TouchpadSide::ALL.into_iter().flat_map(move |side| {
            TouchpadAction::ALL
                .into_iter()
                .filter_map(move |action| self.region(side)[action].as_ref())
        })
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
    ) -> ([[bool; 2]; 2], bool) {
        if regions.iter().any(|active| *active) {
            self.recent = regions;
        }
        let press_regions = if pressed { self.recent } else { [false; 2] };
        (
            std::array::from_fn(|side| [regions[side] && !pressed, press_regions[side]]),
            pressed && !press_regions.iter().any(|active| *active),
        )
    }
}
