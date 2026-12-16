#![expect(
    clippy::disallowed_methods,
    reason = "测试构造独立的 RGB 值以验证主题覆盖"
)]

use std::sync::Arc;

use iced_controls::graphics::SvgGeometry;
use padnorm_core::integrations::output::Output;
use padnorm_plugin_api::ThemeRadii;

use super::*;

fn plugin_palette(appearance: ThemeAppearance) -> io::Result<Palette> {
    from_plugin(appearance).map(Palette::from_theme)
}

impl std::ops::DerefMut for Palette {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.theme
    }
}

#[test]
fn theme_radii_apply_to_each_component_group() {
    use iced_controls::style::Radius;

    let mut palette = Palette::default();
    let defaults = Style::from(palette);
    assert_eq!(defaults.segment_radius, Radius::from(4.0));
    assert_eq!(defaults.select_option_radius, Radius::from(4.0));
    assert_eq!(defaults.toggle_thumb_radius, Radius::from(6.0));

    palette.apply(
        plugin_palette(ThemeAppearance {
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
fn plugin_font_refresh_respects_user_override_and_missing_fonts() {
    let mut runtime = Runtime::default();
    let plugin_font = |name: &str| {
        from_plugin(ThemeAppearance {
            font_family: Some(name.into()),
            ..Default::default()
        })
        .unwrap()
    };
    let mut installed = system_font_families()
        .iter()
        .map(String::as_str)
        .filter(|name| *name != padnorm_theme::FONT_FAMILY);
    if let Some(family) = installed.next() {
        runtime.update(plugin_font(family));
        assert_eq!(runtime.palette().font_family, family);
        if let Some(user) = installed.next() {
            runtime.set_font(Some(user));
            runtime.update(plugin_font("PadNorm Missing Font"));
            assert_eq!(runtime.palette().font_family, user);
            runtime.update(plugin_font(family));
            assert_eq!(runtime.palette().font_family, user);
            runtime.set_font(None);
            assert_eq!(runtime.palette().font_family, family);
        }
    }
    runtime.update(plugin_font("PadNorm Missing Font"));
    assert_eq!(runtime.palette().font_family, padnorm_theme::FONT_FAMILY);
}

#[test]
fn motion_reaches_buttons_reordering_and_controller_effects() {
    let theme = from_plugin(ThemeAppearance {
        motion: padnorm_plugin_api::ThemeMotion {
            theme_duration_ms: Some(400),
            theme_easing: Some(padnorm_theme::Easing::Linear),
            selection_duration_ms: Some(250),
            selection_easing: Some(padnorm_theme::Easing::Linear),
            toggle_duration_ms: Some(210),
            toggle_easing: Some(padnorm_theme::Easing::Linear),
            popup_duration_ms: Some(120),
            popup_easing: Some(padnorm_theme::Easing::Linear),
            reorder_duration_ms: Some(320),
            reorder_easing: Some(padnorm_theme::Easing::EaseOutCubic),
            controller_flow_period_ms: Some(9_000),
            controller_breath_period_ms: Some(2_500),
        },
        ..Default::default()
    })
    .unwrap();
    let mut palette = Palette::default();
    palette.apply(Palette::from_theme(theme));
    assert_eq!(palette.revision(), 1);
    assert_eq!(palette.theme_transition().duration.as_millis(), 400);
    assert_eq!(palette.theme_transition().easing, Easing::Linear);
    let style = Style::from(palette);
    assert_eq!(style.selection_transition.duration.as_millis(), 250);
    assert_eq!(style.selection_transition.easing, Easing::Linear);
    assert_eq!(style.toggle_transition.duration.as_millis(), 210);
    assert_eq!(style.toggle_transition.easing, Easing::Linear);
    assert_eq!(style.popup_transition.duration.as_millis(), 120);
    assert_eq!(style.popup_transition.easing, Easing::Linear);
    assert_eq!(style.reorder_transition.duration.as_millis(), 320);
    assert_eq!(style.reorder_transition.easing, Easing::EaseOutCubic);
    let svg = controller_style(palette);
    assert_eq!(svg.flow_period.as_millis(), 9_000);
    assert_eq!(svg.breath_period.as_millis(), 2_500);
}

#[test]
fn theme_colors_reach_toggle_thumb_and_input_placeholder() {
    use iced_controls::input;
    use iced_controls::style::Theme as IcedTheme;

    let defaults = Palette::default();
    let mut palette = defaults;
    let input_style = |palette| input::style(palette, &IcedTheme::Dark, input::Status::Active);
    assert_eq!(input_style(palette).placeholder, defaults.text_tertiary);
    assert_eq!(Style::from(palette).active_thumb, Color::WHITE);

    palette.apply(
        plugin_palette(ThemeAppearance {
            active_thumb: Some(0x123456),
            text_tertiary: Some(0xabcd12),
            ..ThemeAppearance::default()
        })
        .unwrap(),
    );
    let themed_input = input_style(palette);
    assert_eq!(
        themed_input.placeholder.into_rgba8(),
        [0xab, 0xcd, 0x12, 255]
    );
    assert_eq!(themed_input.icon, defaults.text);
    assert_eq!(themed_input.value, defaults.text_primary);
    assert_eq!(
        Style::from(palette).active_thumb.into_rgba8(),
        [0x12, 0x34, 0x56, 255],
    );

    palette.apply(defaults);
    assert_eq!(input_style(palette).placeholder, defaults.text_tertiary);
    assert_eq!(Style::from(palette).active_thumb, Color::WHITE);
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
            Palette::default().font(),
            TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .unwrap();
    let controller_size = Size::new(100.0, 100.0);
    let defaults = Palette::default();
    for color in [
        iced_controls::style::Color::from_rgb8(0x45, 0x67, 0x89),
        iced_controls::style::Color::from_rgb8(0xa0, 0x50, 0x30),
    ] {
        let palette = Palette {
            theme: padnorm_theme::Theme {
                controller_glow: color,
                controller_flow: color,
                ..defaults.theme
            },
            ..defaults
        };
        let image = geometry
            .prepare(controller_style(palette), 100.0, None)
            .unwrap();
        let padding = 2.0 * image.display_padding(controller_size.width);
        let size = Size::new(
            controller_size.width + padding,
            controller_size.height + padding,
        );
        let bounds = Rectangle::with_size(size);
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
    let defaults = Palette::default();
    let mut palette = defaults;
    let selected = geometry
        .prepare(controller_style(palette), 100.0, Some(&shape))
        .unwrap()
        .highlight()
        .unwrap()
        .1
        .id();
    let warning_only = Palette {
        theme: padnorm_theme::Theme {
            warning: Color::BLACK,
            ..defaults.theme
        },
        ..defaults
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
    palette.apply(defaults);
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
            &padnorm_core::mapping::gamepad::models::DUALSENSE_EDGE,
            palette.mapping_icon_foreground,
        )
    };
    let original_icon = dpad_icon(palette);
    let selected_theme = from_plugin(ThemeAppearance {
        text_bright: Some(0xabcdef),
        control_outline: Some(0x010203),
        mapping_line: Some(0x789abc),
        mapping_icon_foreground: Some(0x234567),
        controller_foreground: Some(0x345678),
        controller_glow: Some(0x112233),
        controller_inner_glow: Some(0x789abc),
        controller_flow: Some(0x9876ba),
        controller_fill: Some(0x456789),
        blue: Some(0x123456),
        success_foreground: Some(0x0a0c10),
        ..Default::default()
    })
    .unwrap();
    let selected_palette = Palette::from_theme(selected_theme);
    assert_eq!(selected_palette.background, defaults.background);
    let previous_revision = palette.revision();
    palette.apply(selected_palette);
    assert!(palette.revision() > previous_revision);
    assert_eq!(palette.text_bright.into_rgba8(), [0xab, 0xcd, 0xef, 255]);
    assert_eq!(
        palette.control_outline.into_rgba8(),
        [0x01, 0x02, 0x03, 255]
    );
    assert_eq!(palette.mapping_line.into_rgba8(), [0x78, 0x9a, 0xbc, 255]);
    let style = controller_style(palette);
    assert_eq!(style.outer_glow.into_rgba8(), [0x11, 0x22, 0x33, 255]);
    assert_eq!(style.selection_glow.into_rgba8(), [0x78, 0x9a, 0xbc, 255]);
    assert_eq!(style.flow.into_rgba8(), [0x98, 0x76, 0xba, 255]);
    assert_eq!(style.selection_fill.into_rgba8(), [0x45, 0x67, 0x89, 19]);
    assert_eq!(style.selection_outline, palette.blue);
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
    let rgba = pixels.as_chunks::<4>().0;
    assert!(rgba.contains(&palette.controller_foreground.into_rgba8()));
    assert!(rgba.contains(&palette.blue.into_rgba8()));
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
    let padding = inner.display_padding(320.0);
    let y = ((padding + (50.0 - inner_geometry.bounds.y) * scale) * 2.0) as usize;
    let pixel = |x: f32| {
        let x = ((padding + (x - inner_geometry.bounds.x) * scale) * 2.0) as usize;
        pixels.as_chunks::<4>().0[(y - origin_y as usize) * *width as usize + x - origin_x as usize]
    };
    // 透明线稿下的均匀底色按预乘 RGBA 存储，内缘叠加独立的内发光。
    let fill = pixel(35.0);
    assert_eq!(fill, pixel(65.0));
    assert_eq!(fill[3], style.selection_fill.into_rgba8()[3]);
    for (actual, channel) in fill[..3].iter().zip([0x45, 0x67, 0x89]) {
        let expected = (u16::from(fill[3]) * channel).div_euclid(255) as u8;
        assert!(actual.abs_diff(expected) <= 1);
    }
    assert!(pixel(14.0)[3] > fill[3]);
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
    let selection = PluginItemRef {
        plugin: "4d6a812c-2fc9-48e5-9084-7288db269218".into(),
        id: "sample".into(),
    };
    let mut page = crate::ui::pages::setting::Page::new(
        "unused".into(),
        Default::default(),
        padnorm_core::settings::Language::En,
        true,
        &crate::ui::configuration::GuiSettings {
            theme: Some(selection),
            ..Default::default()
        },
        Output::new(|_| {}),
    );
    drop(page.load_theme());
    assert!(page.set_registry(Arc::new(padnorm_core::plugins::Registry::default())));
    page.theme.update(selected_theme);
    drop(page.load_theme());
    let restored = page.theme.palette();
    assert_eq!(restored.text_bright, defaults.text_bright);
    assert_eq!(restored.success_foreground, Color::WHITE);
    assert_eq!(
        restored.controller_foreground,
        defaults.controller_foreground
    );
    assert_eq!(restored.controller_glow, defaults.controller_glow);
    assert_eq!(
        restored.controller_inner_glow.into_rgba8(),
        [0x62, 0x6e, 0xab, 255]
    );
    assert_eq!(restored.controller_flow, defaults.controller_flow);
    assert_eq!(restored.controller_fill, defaults.controller_inner_glow);
    assert_eq!(restored.mapping_line, defaults.mapping_line);
    assert_eq!(defaults.mapping_line, defaults.control_outline);
    assert_eq!(restored.mapping_icon_foreground, Color::WHITE);
    let restored_icon = dpad_icon(restored);
    assert_ne!(restored_icon.id(), changed_icon.id());
    let iced_controls::render::svg_renderer::Data::Bytes(bytes) = restored_icon.data() else {
        panic!("按钮图标必须来自内存");
    };
    assert!(std::str::from_utf8(bytes).unwrap().contains("#ffffff"));
    let border_only = plugin_palette(ThemeAppearance {
        control_outline: Some(0x010203),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(border_only.mapping_line, defaults.mapping_line);
    let line_only = plugin_palette(ThemeAppearance {
        mapping_line: Some(0x789abc),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(line_only.mapping_line.into_rgba8(), [0x78, 0x9a, 0xbc, 255]);
    assert_eq!(line_only.control_outline, defaults.control_outline);
    assert_eq!(line_only.blue, defaults.blue);
    assert!(
        plugin_palette(ThemeAppearance {
            mapping_line: Some(0x1000000),
            ..Default::default()
        })
        .is_err()
    );
    let outer_only = plugin_palette(ThemeAppearance {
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
        defaults.controller_inner_glow
    );
    let inner_only = plugin_palette(ThemeAppearance {
        controller_inner_glow: Some(0xabcdef),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(
        inner_only.controller_inner_glow.into_rgba8(),
        [0xab, 0xcd, 0xef, 255]
    );
    assert_eq!(inner_only.controller_glow, defaults.controller_glow);
    assert_eq!(inner_only.controller_fill, defaults.controller_fill);
    assert!(
        plugin_palette(ThemeAppearance {
            controller_inner_glow: Some(0x1000000),
            ..Default::default()
        })
        .is_err()
    );
    assert!(
        plugin_palette(ThemeAppearance {
            danger: Some(0x1000000),
            ..Default::default()
        })
        .is_err()
    );
    palette.apply(defaults);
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
