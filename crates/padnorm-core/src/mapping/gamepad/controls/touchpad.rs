//! 触摸板整板和左右分区的轻触和按压绑定配置。

use serde::Deserialize;
use serde::Serialize;

use super::super::TouchpadAction;
use super::super::TouchpadSide;
use crate::mapping::gamepad::ButtonBinding;
use crate::mapping::gamepad::Target;

impl ButtonBinding {
    pub(in crate::mapping::gamepad) fn accepts_touch(
        &self,
        side: TouchpadSide,
        split: bool,
    ) -> bool {
        side.is_active(split)
            || side != TouchpadSide::Whole && matches!(self.target, Target::Plugin { .. })
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TouchpadRegionConfig {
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
pub struct TouchpadConfig {
    #[serde(default)]
    pub(crate) left: TouchpadRegionConfig,
    #[serde(default)]
    pub(crate) right: TouchpadRegionConfig,
    #[serde(default, skip_serializing_if = "TouchpadRegionConfig::is_empty")]
    pub(crate) whole: TouchpadRegionConfig,
}

impl TouchpadConfig {
    pub fn region(&self, side: TouchpadSide) -> &TouchpadRegionConfig {
        match side {
            TouchpadSide::Left => &self.left,
            TouchpadSide::Right => &self.right,
            TouchpadSide::Whole => &self.whole,
        }
    }

    pub fn region_mut(&mut self, side: TouchpadSide) -> &mut TouchpadRegionConfig {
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
