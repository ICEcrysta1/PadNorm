use iced::Color;
use iced::advanced::Renderer as _;
use iced::advanced::renderer::Headless;
use iced::widget::column;
use iced::widget::container;

use super::*;
use crate::style::Dimensions;
use crate::style::Radius;
use crate::tests::TextInputState;
use crate::tests::headless_renderer;

#[test]
fn focus_and_hover_styles_preserve_the_instance_border() {
    let radius = Radius::new(9.0).bottom_left(3.0);
    let palette = ControlStyle {
        radius,
        dimensions: Dimensions {
            outline_width: 2.0,
            ..Dimensions::default()
        },
        ..ControlStyle::default()
    };
    let theme = iced::Theme::Dark;

    let hovered = style(palette, &theme, Status::Hovered);
    let focused = style(palette, &theme, Status::Focused { is_hovered: true });
    let disabled = style(palette, &theme, Status::Disabled);
    assert_eq!(hovered.border.color, palette.outline);
    assert_eq!(focused.border.color, palette.blue);
    assert_eq!(disabled.border.color, palette.control_outline);
    assert_eq!(disabled.value, palette.secondary);
    for state in [hovered, focused, disabled] {
        assert_eq!(state.border.width, 2.0);
        assert_eq!(state.border.radius, radius);
    }
}

#[test]
fn software_input_preserves_glyphs() {
    let mut renderer = iced::executor::Default::new()
        .unwrap()
        .block_on(Renderer::new(
            iced::Font::DEFAULT,
            14.0.into(),
            Some("tiny-skia"),
        ))
        .unwrap();
    check_input(&mut renderer);
}

#[test]
#[ignore = "需要 GPU 对比输入框和未裁剪的文字"]
fn gpu_input_preserves_glyphs() {
    check_input(&mut headless_renderer());
}

fn check_input(renderer: &mut Renderer) {
    let sample = "https://example.com/online_repo.yaml";
    let palette = ControlStyle {
        dimensions: Dimensions {
            input_padding: [9, 8].into(),
            ..Dimensions::default()
        },
        font: iced::Font {
            family: iced::font::Family::Name("Noto Sans SC"),
            ..iced::Font::DEFAULT
        },
        background: Color::BLACK,
        control_outline: Color::BLACK,
        accent_background: Color::BLACK,
        text_primary: Color::WHITE,
        secondary: Color::WHITE,
        ..ControlStyle::default()
    };
    // 同屏逐像素对比普通文字、占位、输入值和全选。最末行缩窄输入框，检查横向裁剪。
    let reference = container(crate::text::label(palette, sample).shaping(text::Shaping::Advanced))
        .padding(palette.dimensions.input_padding)
        .width(Fill);
    let field = |value: &str, width| {
        view(palette, sample, value, |input| {
            input.width(width).on_input(|_| ())
        })
    };
    let mut content: Element<'_, ()> = column![
        reference,
        field("", 300),
        field(sample, 300),
        field(sample, 300),
        field(sample, 96)
    ]
    .into();
    let viewport = Rectangle::with_size(Size::new(300.0, 32.0 * 5.0));
    let mut tree = Tree::new(&content);
    let node = content.as_widget_mut().layout(
        &mut tree,
        renderer,
        &layout::Limits::new(Size::ZERO, viewport.size()),
    );
    assert!(
        node.children()
            .iter()
            .all(|node| node.size().height == 32.0)
    );
    let state = tree.children[3].state.downcast_mut::<TextInputState>();
    state.focus();
    state.select_all();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        renderer.reset(viewport);
        content.as_widget().draw(
            &tree,
            renderer,
            &Theme::Dark,
            &renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &viewport,
        );
        let size = Size::new(
            (viewport.width * scale) as u32,
            (viewport.height * scale) as u32,
        );
        let pixels = renderer.screenshot(size, scale, Color::BLACK);
        let mut rows = pixels.chunks_exact(pixels.len() / 5);
        let expected = rows.next().unwrap();
        assert!(expected.iter().step_by(4).any(|&red| red != 0));
        for status in ["占位", "输入", "全选"] {
            assert!(
                rows.next().unwrap() == expected,
                "{status}文字被裁剪或偏移，缩放 {scale}"
            );
        }
        let right = ((96.0 - palette.dimensions.input_padding.right) * scale) as usize;
        assert!(
            rows.next()
                .unwrap()
                .chunks_exact(size.width as usize * 4)
                .all(|row| row[right * 4..].iter().step_by(4).all(|&red| red == 0))
        );
    }
}
