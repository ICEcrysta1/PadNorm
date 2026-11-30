//! 触摸板整板和左右分区的配置与轻触、按压状态。

use serde::Deserialize;
use serde::Serialize;

use crate::mapping::gamepad::ButtonBinding;
use crate::mapping::gamepad::Target;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum TouchpadSide {
    Left,
    Right,
    Whole,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum TouchpadAction {
    Touch,
    Press,
}

impl TouchpadSide {
    pub(crate) const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Whole];
    pub(in crate::mapping::gamepad) const HALVES: [Self; 2] = [Self::Left, Self::Right];

    pub(crate) const fn is_active(self, split: bool) -> bool {
        matches!(self, Self::Left | Self::Right) == split
    }

    pub(in crate::mapping::gamepad) fn accepts_binding(
        self,
        split: bool,
        binding: &ButtonBinding,
    ) -> bool {
        self.is_active(split)
            || self != Self::Whole && matches!(binding.target, Target::Plugin { .. })
    }

    pub(in crate::mapping::gamepad) const fn index(self) -> usize {
        self as usize
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Whole => "whole",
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

impl TouchpadRegionConfig {
    pub(crate) fn is_empty(&self) -> bool {
        self.touch.is_none() && self.press.is_none()
    }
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
    #[serde(default)]
    pub(crate) left: TouchpadRegionConfig,
    #[serde(default)]
    pub(crate) right: TouchpadRegionConfig,
    #[serde(default, skip_serializing_if = "TouchpadRegionConfig::is_empty")]
    pub(crate) whole: TouchpadRegionConfig,
}

impl TouchpadConfig {
    pub(crate) fn region(&self, side: TouchpadSide) -> &TouchpadRegionConfig {
        match side {
            TouchpadSide::Left => &self.left,
            TouchpadSide::Right => &self.right,
            TouchpadSide::Whole => &self.whole,
        }
    }

    pub(crate) fn region_mut(&mut self, side: TouchpadSide) -> &mut TouchpadRegionConfig {
        match side {
            TouchpadSide::Left => &mut self.left,
            TouchpadSide::Right => &mut self.right,
            TouchpadSide::Whole => &mut self.whole,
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
    /// 返回各槽的轻触与按压，以及双槽模式下无法定位的原始按压。
    pub(in crate::mapping::gamepad) fn process(
        &mut self,
        regions: [bool; 2],
        pressed: bool,
        split: bool,
    ) -> ([[bool; 2]; TouchpadSide::ALL.len()], bool) {
        let touched = regions.into_iter().any(|active| active);
        if touched {
            self.recent = regions;
        }
        let press_regions = if pressed { self.recent } else { [false; 2] };
        let [left, right] = TouchpadSide::HALVES.map(|side| {
            let side = side.index();
            [regions[side] && !pressed, press_regions[side]]
        });
        let whole = [!split && touched && !pressed, !split && pressed];
        let fallback = split && pressed && !press_regions.into_iter().any(|active| active);
        ([left, right, whole], fallback)
    }
}
