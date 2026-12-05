#![expect(
    clippy::disallowed_methods,
    reason = "测试构造独立的 RGB 值以验证主题覆盖"
)]

use std::sync::Arc;

use iced_controls::graphics::SvgGeometry;
use iced_controls::graphics::SvgImage;
use padnorm_core::integrations::output::Output;

use super::*;

#[test]
fn theme_radii_apply_to_each_component_group() {
    use iced_controls::style::Radius;

    let mut palette = Palette::default();
    let defaults = Style::from(palette);
    assert_eq!(defaults.segment_radius, Radius::from(4.0));
    assert_eq!(defaults.select_option_radius, Radius::from(4.0));
    assert_eq!(defaults.toggle_thumb_radius, Radius::from(6.0));

    palette.apply(
        Palette::from_plugin(ThemeAppearance {
            radii: ThemeRadii {
                control: Some(0.0),
                card: Some(12.0),
                segment_option: Some(3.5),
                select_option: Some(1.5),
                toggle: Some(2.0),
                track: Some(1.0),
                ..ThemeRadii::default()
            },
            ..ThemeAppearance::default()
        })
        .unwrap(),
    );
    assert_eq!(palette.revision(), 1);

    let style = Style::from(palette);
    assert_eq!(
        [
            style.button_radius,
            style.input_radius,
            style.number_radius,
            style.segment_group_radius,
            style.select_trigger_radius,
            style.curve_radius,
        ],
        [Radius::from(0.0); 6],
    );
    assert_eq!(palette.radii.card, 12.0);
    assert_eq!(style.summary_radius, Radius::from(12.0));
    assert_eq!(style.panel_radius, Radius::from(10.0));
    assert_eq!(style.segment_radius, Radius::from(3.5));
    assert_eq!(style.select_option_radius, Radius::from(1.5));
    assert_eq!(style.toggle_track_radius, Radius::from(2.0));
    assert_eq!(style.toggle_thumb_radius, Radius::from(0.0));
    assert_eq!(
        [
            style.slider_radius,
            style.read_only_slider_radius,
            style.scrollbar_radius,
        ],
        [Radius::from(1.0); 3],
    );
}

#[test]
#[ignore = "需要GPU的光晕主题回归"]
fn gpu_glow_refreshes_theme_colors() {
    use iced_controls::Element;
    use iced_controls::interaction::mouse;
    use iced_controls::layout::Rectangle;
    use iced_controls::layout::Size;
    use iced_controls::render::CoreRenderer as _;
    use iced_controls::render::Layout;
    use iced_controls::render::Renderer;
    use iced_controls::render::layout;
    use iced_controls::render::renderer;
    use iced_controls::render::renderer::Headless;
    use iced_controls::render::widget::Tree;
    use iced_controls::style::Theme;
    const ISOLATED: &str = "PADNORM_TEST_GPU_THEME";
    if std::env::var_os(ISOLATED).is_none() {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "ui::theme::tests::gpu_glow_refreshes_theme_colors",
                "--include-ignored",
                "--nocapture",
            ])
            .env(ISOLATED, "1");
        let status = padnorm_platform::process::background(&mut command)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let geometry = SvgGeometry::from_line_art(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path d="M10 10H90V90H10Z" fill="none" stroke="black"/></svg>"#,
        ).unwrap();
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as Headless>::new(
            FONT,
            TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let controller_size = Size::new(100.0, 100.0);
    let padding = 2.0 * SvgImage::padding(100.0);
    let size = Size::new(
        controller_size.width + padding,
        controller_size.height + padding,
    );
    let bounds = Rectangle::with_size(size);
    for color in [
        iced_controls::style::Color::from_rgb8(0x45, 0x67, 0x89),
        iced_controls::style::Color::from_rgb8(0xa0, 0x50, 0x30),
    ] {
        let palette = Palette {
            controller_glow: color,
            controller_flow: color,
            ..Palette::default()
        };
        let image = geometry
            .prepare(controller_style(palette), 100.0, None)
            .unwrap();
        let mut view: Element<'_, ()> = image.view(controller_size);
        let mut tree = Tree::new(&view);
        let node =
            view.as_widget_mut()
                .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
        renderer.reset(bounds);
        view.as_widget().draw(
            &tree,
            &mut renderer,
            &Theme::Dark,
            &renderer::Style {
                text_color: iced_controls::style::Color::WHITE,
            },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &bounds,
        );
        let pixels = Headless::screenshot(
            &mut renderer,
            Size::new(size.width.ceil() as u32, size.height.ceil() as u32),
            1.0,
            iced_controls::style::Color::TRANSPARENT,
        );
        let channels = color.into_rgba8();
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| (20..=100).contains(&pixel[3])
                    && pixel[..3]
                        .iter()
                        .zip(channels)
                        .all(|(actual, expected)| (*actual as f32
                            - expected as f32 * pixel[3] as f32 / 255.0)
                            .abs()
                            <= 3.0)),
            "GPU外发光必须随主题刷新颜色"
        );
    }
}

#[test]
fn theme_changes_refresh_controller_textures_and_restore_default_colors() {
    let geometry = SvgGeometry::from_line_art(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path id="button" d="M10 10H90V90H10Z"/></svg>"#,
        ).unwrap();
    let shape = geometry.shape(&["button".into()], None).unwrap().unwrap();
    let mut palette = DEFAULT;
    let selected = geometry
        .prepare(controller_style(palette), 100.0, Some(&shape))
        .unwrap()
        .highlight()
        .unwrap()
        .1
        .id();
    let warning_only = Palette {
        warning: Color::BLACK,
        ..DEFAULT
    };
    palette.apply(warning_only);
    assert_eq!(
        selected,
        geometry
            .prepare(controller_style(palette), 100.0, Some(&shape))
            .unwrap()
            .highlight()
            .unwrap()
            .1
            .id()
    );
    let original = geometry
        .prepare(controller_style(palette), 100.0, None)
        .unwrap()
        .handle();
    palette.apply(DEFAULT);
    assert_eq!(
        original.id(),
        geometry
            .prepare(controller_style(palette), 100.0, None)
            .unwrap()
            .handle()
            .id()
    );
    let dpad_icon = |palette: Palette| {
        crate::assets::keys::button_icon(
            padnorm_core::mapping::GamepadButton::DpadUp,
            padnorm_core::mapping::gamepad::models::DeviceKind::DualSenseEdge,
            palette.mapping_icon_foreground,
        )
    };
    let original_icon = dpad_icon(palette);
    let selected_palette = Palette::from_plugin(ThemeAppearance {
        text_bright: Some(0xabcdef),
        control_outline: Some(0x010203),
        mapping_line: Some(0x789abc),
        mapping_icon_foreground: Some(0x234567),
        controller_foreground: Some(0x345678),
        controller_glow: Some(0x456789),
        controller_inner_glow: Some(0x789abc),
        controller_flow: Some(0x9876ba),
        blue: Some(0x123456),
        success_foreground: Some(0x0a0c10),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(selected_palette.background, DEFAULT.background);
    let previous_revision = palette.revision();
    palette.apply(selected_palette);
    assert!(palette.revision() > previous_revision);
    assert_eq!(palette.text_bright.into_rgba8(), [0xab, 0xcd, 0xef, 255]);
    assert_eq!(
        palette.control_outline.into_rgba8(),
        [0x01, 0x02, 0x03, 255]
    );
    assert_eq!(palette.mapping_line.into_rgba8(), [0x78, 0x9a, 0xbc, 255]);
    assert_eq!(
        palette.controller_glow.into_rgba8(),
        [0x45, 0x67, 0x89, 255]
    );
    assert_eq!(
        palette.controller_inner_glow.into_rgba8(),
        [0x78, 0x9a, 0xbc, 255]
    );
    assert_eq!(
        palette.controller_flow.into_rgba8(),
        [0x98, 0x76, 0xba, 255]
    );
    assert_eq!(palette.blue.into_rgba8(), [0x12, 0x34, 0x56, 255]);
    assert_eq!(
        palette.success_foreground.into_rgba8(),
        [0x0a, 0x0c, 0x10, 255]
    );
    let changed = geometry
        .prepare(controller_style(palette), 100.0, None)
        .unwrap()
        .handle();
    assert_ne!(original.id(), changed.id());
    let changed_highlight = geometry
        .prepare(controller_style(palette), 100.0, Some(&shape))
        .unwrap();
    assert_eq!(changed_highlight.handle().id(), changed.id());
    let (_, changed_highlight) = changed_highlight.highlight().unwrap();
    let iced_controls::render::image::Handle::Rgba { pixels, .. } = changed_highlight else {
        panic!("预期 RGBA 纹理");
    };
    assert!(pixels.as_chunks::<4>().0.contains(&[0x12, 0x34, 0x56, 255]));
    assert_ne!(selected, changed_highlight.id());
    let inner_geometry = SvgGeometry::from_line_art(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path id="button" d="M10 10H90V90H10Z" fill="none" stroke="black"/></svg>"#,
        ).unwrap();
    let inner_shape = inner_geometry
        .shape(&["button".into()], None)
        .unwrap()
        .unwrap();
    let inner = inner_geometry
        .prepare(controller_style(palette), 100.0, Some(&inner_shape))
        .unwrap();
    let ([origin_x, origin_y], patch) = inner.highlight().unwrap();
    let iced_controls::render::image::Handle::Rgba { width, pixels, .. } = patch else {
        panic!("预期 RGBA 纹理");
    };
    let scale = 100.0 / inner_geometry.bounds.width;
    let padding = SvgImage::padding(320.0);
    let x = ((padding + (14.0 - inner_geometry.bounds.x) * scale) * 2.0) as usize;
    let y = ((padding + (50.0 - inner_geometry.bounds.y) * scale) * 2.0) as usize;
    let pixel =
        &pixels[((y - origin_y as usize) * *width as usize + x - origin_x as usize) * 4..][..4];
    assert!(pixel[3] > 0, "内发光必须可见");
    for (actual, channel) in pixel[..3].iter().zip([0x78, 0x9a, 0xbc]) {
        let expected = (u16::from(pixel[3]) * channel).div_euclid(255) as u8;
        assert!(actual.abs_diff(expected) <= 1);
    }
    let changed = geometry
        .prepare(controller_style(palette), 100.0, None)
        .unwrap()
        .handle();
    assert_eq!(
        changed.id(),
        geometry
            .prepare(controller_style(palette), 100.0, None)
            .unwrap()
            .handle()
            .id()
    );
    let iced_controls::render::image::Handle::Rgba { pixels, .. } = &changed else {
        panic!("预期 RGBA 纹理");
    };
    assert!(pixels.as_chunks::<4>().0.contains(&[0x34, 0x56, 0x78, 255]));
    let changed_icon = dpad_icon(palette);
    assert_ne!(original_icon.id(), changed_icon.id());
    let iced_controls::render::svg_renderer::Data::Bytes(bytes) = changed_icon.data() else {
        panic!("按钮图标必须来自内存");
    };
    let tree = resvg::usvg::Tree::from_data(bytes, &Default::default()).unwrap();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(64, 64).unwrap();
    resvg::render(&tree, Default::default(), &mut pixmap.as_mut());
    for color in [[0x23, 0x45, 0x67, 255], [0xe7, 0x32, 0x46, 255]] {
        assert!(pixmap.data().as_chunks::<4>().0.contains(&color));
    }
    let selection = ControlId {
        plugin: "4d6a812c-2fc9-48e5-9084-7288db269218".into(),
        id: "sample".into(),
    };
    let mut page = crate::ui::pages::setting::Page::new(
        "unused".into(),
        Default::default(),
        padnorm_core::settings::Language::En,
        true,
        Some(selection.clone()),
        Output::new(|_| {}),
    );
    drop(page.load_theme());
    assert!(page.set_registry(Arc::new(padnorm_core::plugins::Registry::default())));
    page.palette.apply(selected_palette);
    drop(page.load_theme());
    assert_eq!(page.palette.text_bright, DEFAULT.text_bright);
    assert_eq!(page.palette.success_foreground, Color::WHITE);
    assert_eq!(
        page.palette.controller_foreground,
        DEFAULT.controller_foreground
    );
    assert_eq!(page.palette.controller_glow, DEFAULT.controller_glow);
    assert_eq!(
        page.palette.controller_inner_glow.into_rgba8(),
        [0x62, 0x6e, 0xab, 255]
    );
    assert_eq!(page.palette.controller_flow, DEFAULT.controller_flow);
    assert_eq!(page.palette.mapping_line, DEFAULT.mapping_line);
    assert_eq!(DEFAULT.mapping_line, DEFAULT.control_outline);
    assert_eq!(page.palette.mapping_icon_foreground, Color::WHITE);
    let restored_icon = dpad_icon(page.palette);
    assert_ne!(restored_icon.id(), changed_icon.id());
    let iced_controls::render::svg_renderer::Data::Bytes(bytes) = restored_icon.data() else {
        panic!("按钮图标必须来自内存");
    };
    assert!(std::str::from_utf8(bytes).unwrap().contains("#ffffff"));
    // 旧请求及停用前已算完的配色都不能再次覆盖默认主题。
    for request in [1, 2] {
        drop(page.update(crate::ui::pages::setting::Message::ThemeLoaded(
            request,
            Ok((Some(selection.clone()), Box::new(selected_palette))),
        )));
        assert_eq!(page.palette.blue, DEFAULT.blue);
    }
    let border_only = Palette::from_plugin(ThemeAppearance {
        control_outline: Some(0x010203),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(border_only.mapping_line, DEFAULT.mapping_line);
    let line_only = Palette::from_plugin(ThemeAppearance {
        mapping_line: Some(0x789abc),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(line_only.mapping_line.into_rgba8(), [0x78, 0x9a, 0xbc, 255]);
    assert_eq!(line_only.control_outline, DEFAULT.control_outline);
    assert_eq!(line_only.blue, DEFAULT.blue);
    assert!(
        Palette::from_plugin(ThemeAppearance {
            mapping_line: Some(0x1000000),
            ..Default::default()
        })
        .is_err()
    );
    let outer_only = Palette::from_plugin(ThemeAppearance {
        controller_glow: Some(0x123456),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(
        outer_only.controller_glow.into_rgba8(),
        [0x12, 0x34, 0x56, 255]
    );
    assert_eq!(
        outer_only.controller_inner_glow,
        DEFAULT.controller_inner_glow
    );
    let inner_only = Palette::from_plugin(ThemeAppearance {
        controller_inner_glow: Some(0xabcdef),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(
        inner_only.controller_inner_glow.into_rgba8(),
        [0xab, 0xcd, 0xef, 255]
    );
    assert_eq!(inner_only.controller_glow, DEFAULT.controller_glow);
    assert!(
        Palette::from_plugin(ThemeAppearance {
            controller_inner_glow: Some(0x1000000),
            ..Default::default()
        })
        .is_err()
    );
    assert!(
        Palette::from_plugin(ThemeAppearance {
            danger: Some(0x1000000),
            ..Default::default()
        })
        .is_err()
    );
    palette.apply(DEFAULT);
    let restored = geometry
        .prepare(controller_style(palette), 100.0, None)
        .unwrap()
        .handle();
    let (
        iced_controls::render::image::Handle::Rgba {
            pixels: original, ..
        },
        iced_controls::render::image::Handle::Rgba {
            pixels: restored, ..
        },
    ) = (original, restored)
    else {
        panic!("预期 RGBA 纹理");
    };
    assert_eq!(original, restored);
}

#[test]
#[ignore = "需要 GPU 的浅色凹印标志对比度和轮廓回归"]
fn recessed_logo_light_edges_and_contrast() {
    use iced_controls::Element;
    use iced_controls::graphics::Graphic;
    use iced_controls::interaction::mouse;
    use iced_controls::layout::Fill;
    use iced_controls::layout::Rectangle;
    use iced_controls::layout::Size;
    use iced_controls::layout::container;
    use iced_controls::render::CoreRenderer as _;
    use iced_controls::render::Layout;
    use iced_controls::render::Renderer;
    use iced_controls::render::layout;
    use iced_controls::render::renderer::Headless;
    use iced_controls::render::renderer::Style;
    use iced_controls::render::widget::Tree;
    use iced_controls::runtime::executor::Default as Executor;
    use iced_controls::style::Color;
    use iced_controls::style::Font;
    use iced_controls::style::Theme;

    use crate::assets::logo;

    const LOGO_SIZE: u32 = 256;
    const BACKGROUND: u8 = 253;
    let background = Color::from_rgb8(BACKGROUND, BACKGROUND, BACKGROUND);
    let executor = Executor::new().unwrap();
    let mut renderer = executor
        .block_on(<Renderer as Headless>::new(
            Font::DEFAULT,
            14.0.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let size = Size::new(939.0, 773.0);
    let viewport = Rectangle::with_size(size);
    let mut view: Element<'_, ()> =
        container(Graphic::square(logo::recessed::handle(background), LOGO_SIZE))
            .center(Fill)
            .into();
    let mut tree = Tree::new(&view);
    let node = view
        .as_widget_mut()
        .layout(&mut tree, &renderer, &layout::Limits::new(size, size));

    // 让轮廓经过半像素位置，覆盖透明纹理缩放时曾出现的暗边。
    let left = (size.width - LOGO_SIZE as f32) / 2.0
        + LOGO_SIZE as f32 * logo::PADNORM_LEFT_INSET_RATIO;
    for scale in [1.0_f32, 1.25, 1.5] {
        renderer.reset(viewport);
        view.as_widget().draw(
            &tree,
            &mut renderer,
            &Theme::Dark,
            &Style { text_color: Color::BLACK },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &viewport,
        );
        let physical = Size::new(
            (size.width * scale).round() as u32,
            (size.height * scale).round() as u32,
        );
        let pixels = Headless::screenshot(&mut renderer, physical, scale, background);
        let y = (size.height / 2.0 * scale).round() as u32;
        let sample = |x| pixels[((y * physical.width + x) * 4) as usize];
        let edge = (left * scale).floor() as u32;
        let outline = (edge - 2..=edge).map(sample).min().unwrap();
        let inner_shadow = (edge + 1..=edge + 4).map(sample).min().unwrap();
        let cavity = sample(((left + 16.0) * scale).round() as u32);

        assert_eq!(sample(edge - 12), BACKGROUND);
        assert!(
            outline.saturating_add(4) >= inner_shadow,
            "缩放 {scale} 下轮廓异常过暗：{outline}，内阴影：{inner_shadow}",
        );
        assert!(
            cavity <= BACKGROUND - 20 && inner_shadow + 10 < cavity,
            "缩放 {scale} 下凹槽对比不足：底色 {cavity}，内阴影 {inner_shadow}",
        );
    }
}
