//! 三点菜单的面板样式与定位；交互生命周期由公共锚定弹层负责。

use iced::Element;
use iced::Length;
use iced::Padding;
use iced::Point;
use iced::Renderer;
use iced::Size;
use iced::Theme;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::widget;

use super::anchored::Anchor;
use super::anchored::Anchored;
use super::anchored::Content;
use crate::button;
use crate::style::Style;

/// 使用同一个按钮样式创建触发器和弹层外框。
pub fn panel<'a, Message: 'a>(
    palette: impl Into<Style>,
    trigger: impl Into<Element<'a, ()>>,
    trigger_padding: impl Into<Padding>,
    enabled: bool,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let palette = palette.into();
    let trigger = button::view(palette, trigger, button::Tone::Text)
        .padding(trigger_padding)
        .on_press_maybe(enabled.then_some(()));
    let padding = palette.dimensions.popup_padding;
    let gap = palette.dimensions.popup_gap;
    let content = content.into();
    Element::new(Anchored::new(
        trigger,
        move |anchor| Content {
            element: crate::layout::panel(
                Style {
                    panel_radius: anchor.trigger_radius(palette.button_radius),
                    ..palette
                },
                content,
                palette.panel,
            )
            .width(Length::Shrink)
            .height(Length::Shrink)
            .padding(padding)
            .into(),
            scrollbar: None,
        },
        move |content, tree, renderer, anchor, bounds| {
            position(content, tree, renderer, anchor, bounds, padding, gap)
        },
    ))
}

fn position<Message>(
    content: &mut dyn Widget<Message, Theme, Renderer>,
    tree: &mut widget::Tree,
    renderer: &Renderer,
    anchor: Anchor,
    bounds: Size,
    padding: f32,
    gap: f32,
) -> layout::Node {
    let above = (anchor.bounds.y - gap).max(0.0);
    let below = (bounds.height - anchor.bounds.y - anchor.bounds.height - gap).max(0.0);
    let node = content.layout(
        tree,
        renderer,
        &layout::Limits::new(Size::ZERO, Size::new(bounds.width, above.max(below))),
    );
    let position = Point::new(
        // 面板和菜单按钮各有一层留白，图标内容仍与触发图标对齐。
        (anchor.content.x - padding * 2.0).clamp(0.0, (bounds.width - node.size().width).max(0.0)),
        if node.size().height <= below {
            anchor.bounds.y + anchor.bounds.height + gap
        } else {
            anchor.bounds.y - gap - node.size().height
        },
    );
    node.move_to(position)
}

#[cfg(test)]
#[path = "../../tests/src/overlays/popup_test.rs"]
mod tests;
