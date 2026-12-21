use iced::Color;
use iced::Event;
use iced::Rectangle;
use iced::Size;
use iced::Theme;
use iced::advanced::Layout;
use iced::advanced::Renderer as _;
use iced::advanced::Shell;
use iced::advanced::clipboard;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::renderer::Headless;
use iced::advanced::widget::Tree;
use iced::mouse;
use iced::widget::column;
use iced::widget::space;

use super::*;
use crate::button;
use crate::layout::collapsible;
use crate::style::Dimensions;
use crate::style::Radius;
use crate::tests::TextInputState;
use crate::tests::headless_renderer;

#[test]
fn hover_brightens_input_content_and_focus_also_brightens_the_border() {
    let radius = Radius::new(9.0).bottom_left(3.0);
    let palette = ControlStyle {
        radius,
        foreground: Color::WHITE,
        foreground_secondary: Color::BLACK,
        dimensions: Dimensions {
            outline_width: 2.0,
            ..Dimensions::default()
        },
        ..ControlStyle::default()
    };
    let theme = iced::Theme::Dark;

    let normal = palette.outline_secondary;
    let focused = palette.outline;
    let bright = palette.foreground;
    for (status, color, border) in [
        (Status::Active, palette.foreground_secondary, normal),
        (Status::Hovered, bright, normal),
        (Status::Disabled, palette.foreground_secondary, normal),
        (Status::Focused { is_hovered: true }, bright, focused),
        (Status::Focused { is_hovered: false }, bright, focused),
    ] {
        let state = style(palette, &theme, status);
        assert_eq!(state.background, palette.background.into());
        assert_eq!(state.border.color, border);
        assert_eq!(state.border.width, 2.0);
        assert_eq!(state.border.radius, radius);
        assert_eq!([state.icon, state.placeholder, state.value], [color; 3]);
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
            button_padding: 8.into(),
            section_padding: [9, 8].into(),
            compact_spacing: 4.0,
            ..Dimensions::default()
        },
        font: iced::Font {
            family: iced::font::Family::Name("Noto Sans SC"),
            ..iced::Font::DEFAULT
        },
        background: Color::BLACK,
        outline: Color::BLACK,
        outline_secondary: Color::BLACK,
        accent: Color::BLACK,
        foreground: Color::WHITE,
        foreground_secondary: Color::WHITE,
        ..ControlStyle::default()
    };
    // 同屏逐像素对比普通文字、占位、输入值、全选、横向裁剪和搜索图标。
    let reference = container(crate::text::label(palette, sample).shaping(text::Shaping::Advanced))
        .padding(palette.dimensions.input_padding)
        .width(Fill);
    let field = |value: &str, width| {
        view(palette, sample, value, |input| {
            input.width(width).on_input(|_| ())
        })
    };
    let search_field = |with_action: bool| {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><path d="M0 0h1v1H0z"/></svg>"#;
        let palette = ControlStyle {
            foreground: [1.0, 0.0, 0.0].into(),
            ..palette
        };
        let action = with_action.then(|| operation_icon(svg, 24, Color::WHITE).into());
        search(palette, sample, "", svg, |_| (), action)
    };
    let action = || Some(button::compact(palette, space()).on_press(()).into());
    let section = |action| {
        collapsible(palette, "Online plugins", None, (), action, || {
            space().into()
        })
    };
    let mut content: Element<'_, ()> = column![
        reference,
        field("", 300),
        field(sample, 300),
        field(sample, 300),
        field(sample, 96),
        search_field(false),
        search_field(true),
        section(None),
        section(action()),
        button::navigation(
            palette,
            false,
            space().width(0).height(16),
            "Online plugins",
            action()
        ),
        section(action()).width(96)
    ]
    .into();
    let viewport = Rectangle::with_size(Size::new(300.0, 32.0 * 11.0));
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
    for (index, right) in [(5, 4.0), (6, 32.0)] {
        let text = node.children()[index].children()[0].children()[0].bounds();
        assert_eq!(text.x, 32.0);
        assert_eq!(text.x + text.width, viewport.width - right);
    }
    let state = tree.children[3].state.downcast_mut::<TextInputState>();
    state.focus();
    state.select_all();
    tree.children[6].children[0]
        .state
        .downcast_mut::<TextInputState>()
        .focus();
    content.as_widget_mut().update(
        &mut tree,
        &Event::Window(iced::window::Event::RedrawRequested(
            iced::time::Instant::now(),
        )),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        renderer,
        &mut clipboard::Null,
        &mut Shell::new(&mut Vec::new()),
        &viewport,
    );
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
        let mut rows = pixels.chunks_exact(pixels.len() / node.children().len());
        let expected = rows.next().unwrap();
        assert!(expected.iter().step_by(4).any(|&red| red != 0));
        for status in ["占位", "输入", "全选"] {
            assert!(
                rows.next().unwrap() == expected,
                "{status}文字被裁剪或偏移，缩放 {scale}"
            );
        }
        let check_width = |pixels: &[u8], right: f32| {
            let right = (right * scale) as usize;
            assert!(pixels.iter().step_by(4).any(|&red| red != 0));
            assert!(
                pixels
                    .chunks_exact(size.width as usize * 4)
                    .all(|row| row[right * 4..].iter().step_by(4).all(|&red| red == 0)),
                "文字越过横向边界 {right}，缩放 {scale}"
            );
        };
        check_width(
            rows.next().unwrap(),
            96.0 - palette.dimensions.input_padding.right,
        );
        let center = (16.0 * scale) as usize * (size.width as usize + 1);
        for color in [[255, 255, 255, 255], [255, 0, 0, 255]] {
            assert_eq!(rows.next().unwrap().as_chunks::<4>().0[center], color);
        }
        let title = rows.next().unwrap();
        assert!(title.iter().step_by(4).any(|&red| red != 0));
        for kind in ["折叠标题", "导航"] {
            assert!(
                rows.next().unwrap() == title,
                "{kind}带行尾操作时文字被裁剪或偏移，缩放 {scale}"
            );
        }
        // 窄栏末端预留 24 像素的操作按钮及两侧间距。
        check_width(
            rows.next().unwrap(),
            96.0 - 24.0 - 2.0 * palette.dimensions.compact_spacing,
        );
    }
}
