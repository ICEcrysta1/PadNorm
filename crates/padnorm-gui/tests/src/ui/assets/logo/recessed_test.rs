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

    const LOGO_SIZE: u32 = 256;
    // 图形左边缘在 SVG 的 128 单位画布内缩 8 单位。
    const LEFT_INSET_RATIO: f32 = 8.0 / 128.0;
    const BACKGROUND: u8 = 253;
    #[expect(clippy::disallowed_methods, reason = "复现浅色背景上的固定像素灰度")]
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
        container(Graphic::square(super::handle(background), LOGO_SIZE))
            .center(Fill)
            .into();
    let mut tree = Tree::new(&view);
    let node = view
        .as_widget_mut()
        .layout(&mut tree, &renderer, &layout::Limits::new(size, size));

    // 让轮廓经过半像素位置，覆盖透明纹理缩放时曾出现的暗边。
    let left = (size.width - LOGO_SIZE as f32) / 2.0 + LOGO_SIZE as f32 * LEFT_INSET_RATIO;
    for scale in [1.0_f32, 1.25, 1.5] {
        renderer.reset(viewport);
        view.as_widget().draw(
            &tree,
            &mut renderer,
            &Theme::Dark,
            &Style {
                text_color: Color::BLACK,
            },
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
