//! 按四组控件的顺序计算映射图参考画布上的按钮位置。

use std::io;

use iced_controls::graphics::leader::Side;
use iced_controls::layout::Point;
use iced_controls::layout::Rectangle;
use iced_controls::layout::Size;
use iced_controls::style::DEFAULT_MAPPING_BUTTON_SIZE;
use padnorm_message::message;
use serde::Deserialize;

use super::super::Selection;

pub(super) const CANVAS: Size = Size::new(720.0, 446.0);
pub(super) const IMAGE_WIDTH: f32 = 476.0;
pub(super) const IMAGE_TOP: f32 = 22.0;
pub(super) const BUTTON_PITCH: f32 = 50.0;
const BUTTON: Size = Size::new(DEFAULT_MAPPING_BUTTON_SIZE, DEFAULT_MAPPING_BUTTON_SIZE);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Groups {
    top: Vec<String>,
    left: Vec<String>,
    right: Vec<String>,
    bottom: Vec<String>,
}

impl Groups {
    pub(super) fn positions(
        self,
        selections: &[Selection],
        touchpad_split: bool,
    ) -> io::Result<Vec<(Side, Rectangle)>> {
        let mut positions = vec![None; selections.len()];
        for (side, group) in [
            (Side::Top, self.top),
            (Side::Left, self.left),
            (Side::Right, self.right),
            (Side::Bottom, self.bottom),
        ] {
            let mut group = group
                .iter()
                .map(|name| Selection::parse(name))
                .collect::<io::Result<Vec<_>>>()?;
            group.retain(|item| item.is_active(touchpad_split));
            let first_x =
                (CANVAS.width - BUTTON.width - group.len().saturating_sub(1) as f32 * BUTTON_PITCH)
                    / 2.0;
            for (index, selection) in group.into_iter().enumerate() {
                let control = selections
                    .iter()
                    .position(|&item| item == selection)
                    .ok_or_else(|| io::Error::other(message::err_ui_layout_unsupported()))?;
                let offset = index as f32 * BUTTON_PITCH;
                let x = first_x + offset;
                let y = 10.0 + offset;
                let position = match side {
                    Side::Top => Point::new(x, 0.0),
                    Side::Left => Point::new(16.0, y),
                    Side::Right => Point::new(CANVAS.width - BUTTON.width - 16.0, y),
                    Side::Bottom => Point::new(x, CANVAS.height - BUTTON.height - 2.0),
                };
                if positions[control]
                    .replace((side, Rectangle::new(position, BUTTON)))
                    .is_some()
                {
                    return Err(io::Error::other(message::err_ui_layout_duplicate()));
                }
            }
        }
        // 组内顺序决定坐标，返回时恢复控件定义顺序，供引线依次计算避让。
        positions
            .into_iter()
            .collect::<Option<_>>()
            .ok_or_else(|| io::Error::other(message::err_ui_layout_incomplete()))
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/mapping/view/positions_test.rs"]
mod tests;
