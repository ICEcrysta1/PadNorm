use iced::Rectangle;
use iced::Size;
use iced::Theme;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::renderer::Headless;
use iced::advanced::widget::Tree;
use iced::mouse;

use super::*;
use crate::render::image;
use crate::style::Dimensions;
use crate::style::Radius;
use crate::tests::headless_renderer;

#[test]
fn configured_border_applies_to_outlined_buttons() {
    let radius = Radius::new(6.0).top_right(2.0);
    let palette = ControlStyle {
        radius,
        dimensions: Dimensions {
            outline_width: 2.5,
            ..Dimensions::default()
        },
        ..ControlStyle::default()
    };

    let active = style(palette, Tone::Standard, Status::Active);
    assert_eq!(active.border.width, 2.5);
    assert_eq!(active.border.radius, radius);
    let disabled = style(palette, Tone::Standard, Status::Disabled);
    assert_eq!(disabled.border.width, active.border.width);
    assert_eq!(disabled.border.radius, radius);
    assert_eq!(disabled.border.color, active.border.color.scale_alpha(0.5));
    assert_eq!(disabled.text_color, palette.secondary);
    assert_eq!(style(palette, Tone::Text, Status::Active).border.width, 0.0);
}

#[test]
fn icon_buttons_use_their_own_border_and_hover_colors() {
    let palette = ControlStyle {
        secondary: Color::BLACK,
        text_primary: Color::WHITE,
        ..ControlStyle::default()
    };
    for status in [Status::Active, Status::Disabled] {
        let style = compact_style(palette, 24.0, status);
        assert_eq!(style.background, None);
        assert_eq!(style.border.width, 0.0);
        assert_eq!(style.text_color, palette.secondary);
    }
    let active = style(palette, Tone::Icon, Status::Active);
    assert_eq!(active.background, None);
    assert_eq!(active.border.width, palette.dimensions.outline_width);
    assert_eq!(active.text_color, palette.secondary);
    for status in [Status::Hovered, Status::Pressed] {
        let compact = compact_style(palette, 24.0, status);
        assert_eq!(compact.background, Some(palette.control.into()));
        assert_eq!(compact.border.width, 0.0);
        assert_eq!(compact.border.radius, Radius::new(12.0));
        assert_eq!(compact.text_color, palette.text_primary);

        let icon = style(palette, Tone::Icon, status);
        assert_eq!(icon.background, Some(palette.control.into()));
        assert_eq!(icon.border.width, 0.0);
        assert_eq!(icon.text_color, palette.text_bright);
    }
}

#[test]
#[ignore = "需要 GPU 的映射图标尺寸和透明度回归"]
fn mapping_icon_uses_instance_size_and_disabled_opacity() {
    let mut renderer = headless_renderer();
    let size = Size::new(40, 40);
    let viewport = Rectangle::with_size(Size::new(40.0, 40.0));
    #[expect(clippy::disallowed_methods, reason = "测试直接构造单个红色像素")]
    let icon = Icon::Png(image::Handle::from_rgba(1, 1, vec![255, 0, 0, 255]));
    let mut palette = ControlStyle {
        control: Color::BLACK,
        control_outline: Color::BLACK,
        panel: Color::BLACK,
        ..ControlStyle::default()
    };
    for (icon_size, on_press) in [(23, None), (32, Some(()))] {
        palette.dimensions.mapping_icon_size = icon_size;
        let mut control = mapping(palette, icon.clone(), false, false, on_press);
        let mut tree = Tree::new(&control);
        let node = control.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, viewport.size()),
        );
        let icon = &node.children()[0].children()[0];
        assert_eq!(icon.size(), Size::new(icon_size as f32, icon_size as f32));
        renderer.reset(viewport);
        control.as_widget().draw(
            &tree,
            &mut renderer,
            &Theme::Dark,
            &renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &viewport,
        );
        let pixels = Headless::screenshot(&mut renderer, size, 1.0, Color::BLACK);
        let red = pixels.as_chunks::<4>().0[20 * 40 + 20][0];
        if on_press.is_some() {
            assert_eq!(red, 255);
        } else {
            assert!((1..255).contains(&red));
        }
    }
}
