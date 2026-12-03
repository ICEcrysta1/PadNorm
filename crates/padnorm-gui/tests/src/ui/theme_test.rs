#![expect(
    clippy::disallowed_methods,
    reason = "测试构造插件文件和独立的预期 RGB 值以验证主题覆盖"
)]

use iced_controls::graphics::SvgGeometry;
use iced_controls::graphics::SvgImage;
use padnorm::integrations::output::Output;

use super::*;

#[test]
fn theme_plugin_worker() {
    padnorm::test_support::run_plugin_worker(&Output::new(|_| {})).unwrap();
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
    const ISOLATED: &str = "PADNORM_TEST_THEME_COLORS";
    if std::env::var_os(ISOLATED).is_none() {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "ui::theme::tests::theme_changes_refresh_controller_textures_and_restore_default_colors",
                "--nocapture",
            ])
            .env(ISOLATED, "1");
        let status = padnorm_platform::process::background(&mut command)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    padnorm::test_support::configure_plugin_worker_entry("ui::theme::tests::theme_plugin_worker");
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
            padnorm::mapping::GamepadButton::DpadUp,
            padnorm::mapping::gamepad::models::DeviceKind::DualSenseEdge,
            palette.mapping_icon_foreground,
        )
    };
    let original_icon = dpad_icon(palette);
    let root = std::env::temp_dir().join(format!("padnorm-theme-ui-{}", std::process::id()));
    let directory = root.join("offline/colors");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("manifest.yaml"),
        r#"
id: colors
guid: 4d6a812c-2fc9-48e5-9084-7288db269218
name: {en: Colors}
files: [main.lua]
themes: [{id: sample, name: {en: Sample}}]
"#,
    )
    .unwrap();
    std::fs::write(
            directory.join("main.lua"),
            "return {theme=function() return {text_bright=0xabcdef, control_outline=0x010203, mapping_line=0x789abc, mapping_icon_foreground=0x234567, controller_foreground=0x345678, controller_glow=0x456789, controller_inner_glow=0x789abc, controller_flow=0x9876ba, blue=0x123456, success_foreground=0x0a0c10} end}",
        )
        .unwrap();
    let registry = padnorm::plugins::Registry::load(&root).unwrap();
    let (manifest, declared) = registry.themes().next().unwrap();
    let selection = ControlId {
        plugin: manifest.guid.clone(),
        id: declared.id.clone(),
    };
    let output = Output::new(|_| {});
    padnorm::test_support::publish_plugins(registry, &output).unwrap();
    let selected_palette = load(Some(&selection), padnorm::settings::Language::En).unwrap();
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
    let mut page = crate::ui::pages::setting::Page::new(
        root.clone(),
        Default::default(),
        padnorm::settings::Language::En,
        true,
        Some(selection.clone()),
        output.clone(),
    );
    assert!(!page.set_registry(padnorm::plugins::registry().unwrap()));
    drop(page.load_theme());
    let mut disabled = (*padnorm::plugins::registry().unwrap()).clone();
    padnorm::test_support::set_plugin_enabled(&mut disabled, &selection.plugin, false);
    padnorm::test_support::publish_plugins(disabled, &output).unwrap();
    assert!(page.set_registry(padnorm::plugins::registry().unwrap()));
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
    let border_only = Palette::from_plugin(ThemeColors {
        control_outline: Some(0x010203),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(border_only.mapping_line, DEFAULT.mapping_line);
    let line_only = Palette::from_plugin(ThemeColors {
        mapping_line: Some(0x789abc),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(line_only.mapping_line.into_rgba8(), [0x78, 0x9a, 0xbc, 255]);
    assert_eq!(line_only.control_outline, DEFAULT.control_outline);
    assert_eq!(line_only.blue, DEFAULT.blue);
    assert!(
        Palette::from_plugin(ThemeColors {
            mapping_line: Some(0x1000000),
            ..Default::default()
        })
        .is_err()
    );
    let outer_only = Palette::from_plugin(ThemeColors {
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
    let inner_only = Palette::from_plugin(ThemeColors {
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
        Palette::from_plugin(ThemeColors {
            controller_inner_glow: Some(0x1000000),
            ..Default::default()
        })
        .is_err()
    );
    assert!(
        Palette::from_plugin(ThemeColors {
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
    padnorm::test_support::publish_plugins(padnorm::plugins::Registry::default(), &output).unwrap();
    assert!(load(Some(&selection), padnorm::settings::Language::En).is_err());
    std::fs::remove_dir_all(root).unwrap();
}
