use iced_controls::interaction::Event;
use iced_controls::interaction::Shell;
use iced_controls::interaction::clipboard;
use iced_controls::interaction::mouse;
use iced_controls::layout::Point;
use iced_controls::layout::Rectangle;
use iced_controls::layout::Size;
use iced_controls::layout::Vector;
use iced_controls::render::CoreRenderer as _;
use iced_controls::render::Layout;
use iced_controls::render::Renderer;
use iced_controls::render::layout;
use iced_controls::render::renderer;
use iced_controls::render::widget;
use iced_controls::style::Theme;

use super::*;
use crate::ui::app::theme;

fn finish_transition<M>(
    panel: &mut dyn iced_controls::render::overlay::Overlay<M, Theme, Renderer>,
    renderer: &Renderer,
    viewport: Size,
    now: &mut std::time::Instant,
) {
    let duration = iced_controls::style::Style::from(theme::Palette::default())
        .popup_transition
        .duration;
    for instant in [*now, *now + duration] {
        let node = panel.layout(renderer, viewport);
        panel.update(
            &Event::Window(iced_controls::runtime::window::Event::RedrawRequested(
                instant,
            )),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut Vec::new()),
        );
    }
    *now += duration;
}

#[test]
#[ignore = "需要GPU的配置菜单消息、关闭及定位回归"]
fn menu_targets_its_profile_and_closes_after_each_action() {
    let palette = crate::ui::app::theme::Palette::default();
    let previous_language = padnorm_i18n::language();
    padnorm_i18n::set_language(padnorm_core::settings::Language::ZhHans);
    let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            theme::Palette::default().font(),
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .expect("配置菜单回归需要可用的GPU");
    let viewport = Rectangle::with_size(Size::new(480.0, 320.0));
    let mut now = std::time::Instant::now();
    let mut menu_size = Size::ZERO;
    for (index, expected) in [
        (0, Action::Rename),
        (1, Action::Copy),
        (2, Action::Export),
        (4, Action::Reset),
        (5, Action::Delete),
    ] {
        let mut menu = view(palette, "待操作配置.yaml", true, true);
        let mut tree = widget::Tree::new(&menu);
        let node = menu
            .as_widget_mut()
            .layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, viewport.size()),
            )
            .move_to(Point::new(80.0, 20.0));
        let mut messages = Vec::new();
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            menu.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(event),
                Layout::new(&node),
                mouse::Cursor::Available(node.bounds().center()),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &viewport,
            );
        }
        assert!(messages.is_empty());
        renderer.reset(viewport);
        menu.as_widget().draw(
            &tree,
            &mut renderer,
            &Theme::Dark,
            &renderer::Style {
                text_color: palette.text_primary,
            },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &viewport,
        );
        {
            let mut overlay = menu
                .as_widget_mut()
                .overlay(
                    &mut tree,
                    Layout::new(&node),
                    &renderer,
                    &viewport,
                    Vector::ZERO,
                )
                .expect("点击三点应打开菜单");
            let panel = overlay.as_overlay_mut();
            finish_transition(panel, &renderer, viewport.size(), &mut now);
            let panel_node = panel.layout(&renderer, viewport.size());
            menu_size = panel_node.size();
            let content = Layout::new(&panel_node).children().next().unwrap();
            let children: Vec<_> = content.children().collect();
            let items_height: f32 = children.iter().map(|child| child.bounds().height).sum();
            assert_eq!(
                content.bounds().height,
                items_height + 4.0 * (children.len() - 1) as f32
            );
            assert_eq!(
                panel_node.size().height,
                content.bounds().height + 2.0 * POPUP_PADDING
            );
            let bounds = panel_node.bounds();
            let empty_areas = [
                Point::new(bounds.center_x(), bounds.y + 5.0),
                Point::new(bounds.center_x(), bounds.y + bounds.height - 5.0),
                Point::new(bounds.x + 5.0, bounds.center_y()),
                Point::new(bounds.x + bounds.width - 5.0, bounds.center_y()),
                content.children().nth(3).unwrap().bounds().center(),
            ];
            for cursor in empty_areas {
                assert_eq!(
                    panel.mouse_interaction(
                        Layout::new(&panel_node),
                        mouse::Cursor::Available(cursor),
                        &renderer
                    ),
                    mouse::Interaction::Idle,
                    "弹层留白不能把光标交还给后方分栏",
                );
                for event in [
                    mouse::Event::CursorMoved { position: cursor },
                    mouse::Event::ButtonPressed(mouse::Button::Left),
                    mouse::Event::ButtonReleased(mouse::Button::Left),
                ] {
                    let mut shell = Shell::new(&mut messages);
                    panel.update(
                        &Event::Mouse(event),
                        Layout::new(&panel_node),
                        mouse::Cursor::Available(cursor),
                        &renderer,
                        &mut clipboard::Null,
                        &mut shell,
                    );
                    assert!(shell.is_event_captured());
                    assert!(shell.is_empty());
                }
            }
            assert_eq!(
                panel.mouse_interaction(
                    Layout::new(&panel_node),
                    mouse::Cursor::Available(Point::new(bounds.x + bounds.width + 10.0, bounds.y)),
                    &renderer
                ),
                mouse::Interaction::None,
            );
            assert_eq!(
                content
                    .children()
                    .next()
                    .unwrap()
                    .children()
                    .next()
                    .unwrap()
                    .bounds()
                    .x,
                Layout::new(&node).children().next().unwrap().bounds().x
            );
            assert_eq!(content.bounds().x - panel_node.bounds().x, POPUP_PADDING);
            assert_eq!(content.bounds().y - panel_node.bounds().y, POPUP_PADDING);
            let first_button = content.children().next().unwrap();
            let button_content = first_button.children().next().unwrap();
            assert_eq!(
                button_content.bounds().x - first_button.bounds().x,
                POPUP_PADDING
            );
            assert!(
                first_button.bounds().x + first_button.bounds().width
                    - button_content.bounds().x
                    - button_content.bounds().width
                    >= POPUP_PADDING
            );
            let target = content.children().nth(index).unwrap().bounds().center();
            if index == 0 {
                panel.update(
                    &Event::Mouse(mouse::Event::CursorMoved { position: target }),
                    Layout::new(&panel_node),
                    mouse::Cursor::Available(target),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut messages),
                );
                panel.draw(
                    &mut renderer,
                    &Theme::Dark,
                    &renderer::Style {
                        text_color: palette.text_primary,
                    },
                    Layout::new(&panel_node),
                    mouse::Cursor::Available(target),
                );
                let pixels = renderer::Headless::screenshot(
                    &mut renderer,
                    Size::new(720, 480),
                    1.5,
                    palette.background,
                );
                assert_eq!(pixels.len(), 720 * 480 * 4);
            }
            for event in [
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ] {
                panel.update(
                    &Event::Mouse(event),
                    Layout::new(&panel_node),
                    mouse::Cursor::Available(target),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut messages),
                );
            }
            finish_transition(panel, &renderer, viewport.size(), &mut now);
        }
        assert!(
            matches!(&messages[..], [Message::ProfileAction(name, action)]
                if name == "待操作配置.yaml" && std::mem::discriminant(action) == std::mem::discriminant(&expected))
        );
        assert!(
            menu.as_widget_mut()
                .overlay(
                    &mut tree,
                    Layout::new(&node),
                    &renderer,
                    &viewport,
                    Vector::ZERO
                )
                .is_none()
        );
    }
    for (enabled, index) in [
        (true, Some(0)),
        (true, Some(1)),
        (true, None),
        (false, None),
    ] {
        let mut menu = add(palette, enabled);
        let mut tree = widget::Tree::new(&menu);
        let node = menu
            .as_widget_mut()
            .layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, viewport.size()),
            )
            .move_to(Point::new(80.0, 20.0));
        let mut messages = Vec::new();
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            menu.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(event),
                Layout::new(&node),
                mouse::Cursor::Available(node.bounds().center()),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &viewport,
            );
        }
        assert!(messages.is_empty());
        if let Some(mut overlay) = menu.as_widget_mut().overlay(
            &mut tree,
            Layout::new(&node),
            &renderer,
            &viewport,
            Vector::ZERO,
        ) {
            assert!(enabled);
            let panel = overlay.as_overlay_mut();
            finish_transition(panel, &renderer, viewport.size(), &mut now);
            let panel_node = panel.layout(&renderer, viewport.size());
            assert_eq!(panel_node.size().width, menu_size.width);
            assert!(panel_node.size().height < menu_size.height);
            let content = Layout::new(&panel_node).children().next().unwrap();
            let items: Vec<_> = content.children().collect();
            assert_eq!(items.len(), 2);
            assert_eq!(
                content.bounds().height,
                items[0].bounds().height + items[1].bounds().height + 4.0
            );
            assert_eq!(
                panel_node.size().height,
                content.bounds().height + 2.0 * POPUP_PADDING
            );
            let target = index.map_or(Point::ORIGIN, |index| items[index].bounds().center());
            for event in [
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ] {
                panel.update(
                    &Event::Mouse(event),
                    Layout::new(&panel_node),
                    mouse::Cursor::Available(target),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut messages),
                );
            }
            finish_transition(panel, &renderer, viewport.size(), &mut now);
        } else {
            assert!(!enabled);
        }
        match index {
            Some(0) => assert!(matches!(&messages[..], [Message::NewProfile])),
            Some(1) => assert!(matches!(&messages[..], [Message::ImportProfile])),
            _ => assert!(messages.is_empty()),
        }
        assert!(
            menu.as_widget_mut()
                .overlay(
                    &mut tree,
                    Layout::new(&node),
                    &renderer,
                    &viewport,
                    Vector::ZERO,
                )
                .is_none()
        );
    }
    padnorm_i18n::set_language(previous_language);
}

mod selection {
    use iced_controls::Element;
    use iced_controls::interaction::Event;
    use iced_controls::interaction::Shell;
    use iced_controls::interaction::clipboard;
    use iced_controls::interaction::keyboard;
    use iced_controls::interaction::mouse;
    use iced_controls::layout::Point;
    use iced_controls::layout::Rectangle;
    use iced_controls::layout::Size;
    use iced_controls::layout::Vector;
    use iced_controls::render::Layout;
    use iced_controls::render::Renderer;
    use iced_controls::render::layout;
    use iced_controls::render::overlay;
    use iced_controls::render::renderer;
    use iced_controls::render::widget;
    use iced_controls::select;
    use iced_controls::slider;
    use iced_controls::style::Theme;
    use iced_controls::text as control_text;

    use crate::ui::app::theme;
    use crate::ui::test_helpers::default_snapshot;

    #[test]
    fn closed_icon_menu_only_builds_the_selected_label_and_icon() {
        let palette = crate::ui::app::theme::Palette::default();
        use padnorm_core::mapping::GamepadButton;

        use crate::assets::keys::button_icon;

        let device = padnorm_core::mapping::gamepad::models::find("dualsense_edge").unwrap();
        let labels = std::cell::RefCell::new(Vec::new());
        let icons = std::cell::RefCell::new(Vec::new());
        let menu = select::with_icon(
            palette,
            &[GamepadButton::South, GamepadButton::North],
            Some(GamepadButton::North),
            Some(|button| button),
            |button| {
                let label = match button {
                    GamepadButton::South => "叉键 / Cross",
                    GamepadButton::North => "三角形 / Triangle",
                    _ => unreachable!(),
                };
                labels.borrow_mut().push(label);
                label.to_owned()
            },
            |button| {
                icons.borrow_mut().push(button);
                iced_controls::graphics::Icon::from(button_icon(
                    button,
                    device,
                    palette.mapping_icon_foreground,
                ))
            },
        );
        let mut tree = widget::Tree::new(&menu);
        tree.diff(&menu);
        assert_eq!(*labels.borrow(), ["三角形 / Triangle"]);
        assert_eq!(*icons.borrow(), [GamepadButton::North]);
    }

    #[test]
    #[ignore = "需要GPU的无窗口事件回归"]
    fn open_icon_menu_keeps_native_scroll_and_blocks_parent_scroll() {
        let palette = crate::ui::app::theme::Palette::default();
        let mut now = std::time::Instant::now();
        #[derive(Default)]
        struct Offset(f32, Rectangle);

        impl widget::Operation for Offset {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
                operate(self);
            }

            fn scrollable(
                &mut self,
                _id: Option<&widget::Id>,
                bounds: Rectangle,
                _content_bounds: Rectangle,
                translation: Vector,
                _state: &mut dyn widget::operation::Scrollable,
            ) {
                self.0 = translation.y;
                self.1 = bounds;
            }
        }

        let runtime = <iced_controls::runtime::executor::Default as iced_controls::runtime::executor::Executor>::new().unwrap();
        let mut renderer = runtime
            .block_on(<Renderer as renderer::Headless>::new(
                theme::Palette::default().font(),
                theme::TEXT_SIZE.into(),
                Some("wgpu"),
            ))
            .expect("无窗口事件回归需要可用的GPU");
        // 保存期间的下拉框与数值轨道不接受输入，也不能打开菜单。
        let mut readonly: Element<'_, usize> = iced_controls::layout::column![
            select::view(
                palette,
                &[0, 1],
                Some(0),
                None::<fn(i32) -> usize>,
                ToString::to_string,
            ),
            select::view(
                palette,
                &[0, 1],
                Some(0),
                None::<fn(i32) -> usize>,
                ToString::to_string,
            ),
            slider::view(
                palette,
                control_text::label(palette, "测试滑块"),
                0.0..=100.0,
                50.0,
                1.0,
                slider::Display {
                    text: "50".into(),
                    width_sample: "100".into()
                },
                None::<fn(f32) -> usize>,
            ),
        ]
        .spacing(8)
        .into();
        let mut readonly_tree = widget::Tree::new(&readonly);
        let readonly_bounds = Rectangle::with_size(Size::new(280.0, 120.0));
        let readonly_node = readonly.as_widget_mut().layout(
            &mut readonly_tree,
            &renderer,
            &layout::Limits::new(readonly_bounds.size(), readonly_bounds.size()),
        );
        for cursor in [
            Point::new(30.0, 20.0),
            Point::new(140.0, 67.0),
            Point::new(140.0, 97.0),
        ] {
            for event in [
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
                }),
            ] {
                let mut messages = Vec::new();
                readonly.as_widget_mut().update(
                    &mut readonly_tree,
                    &event,
                    Layout::new(&readonly_node),
                    mouse::Cursor::Available(cursor),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut messages),
                    &readonly_bounds,
                );
                assert!(messages.is_empty());
                assert!(
                    readonly
                        .as_widget_mut()
                        .overlay(
                            &mut readonly_tree,
                            Layout::new(&readonly_node),
                            &renderer,
                            &readonly_bounds,
                            Vector::ZERO,
                        )
                        .is_none()
                );
            }
        }
        use iced_controls::render::CoreRenderer as _;
        use iced_controls::render::renderer::Headless;
        use padnorm_core::mapping::GamepadButton;

        let device = padnorm_core::mapping::gamepad::models::find("dualsense_edge").unwrap();
        let make_selector = || {
            select::with_icon(
                palette,
                &[0, 1],
                Some(0),
                Some(|value| value),
                ToString::to_string,
                |_| {
                    crate::assets::keys::button_icon(
                        GamepadButton::South,
                        device,
                        palette.mapping_icon_foreground,
                    )
                    .into()
                },
            )
        };
        let mut selector = make_selector();
        let mut selector_tree = widget::Tree::new(&selector);
        let selector_viewport = Rectangle::with_size(Size::new(200.0, 400.0));
        let selector_node = selector.as_widget_mut().layout(
            &mut selector_tree,
            &renderer,
            &layout::Limits::new(Size::new(200.0, 0.0), selector_viewport.size()),
        );
        assert_eq!(selector_node.size().height, 32.0);
        let content = Layout::new(&selector_node).children().next().unwrap();
        let arrow = content.children().last().unwrap().bounds();
        assert_eq!(arrow.size(), Size::new(16.0, 16.0));
        assert_eq!(content.bounds().x, 8.0);
        assert_eq!(content.bounds().y, 8.0);
        assert_eq!(selector_node.size().width - arrow.x - arrow.width, 8.0);
        assert_eq!(arrow.center_y(), selector_node.size().height / 2.0);
        assert_eq!(content.child(0).bounds().x, 8.0);
        assert_eq!(content.child(1).bounds().x, 32.0);
        // 叉键原素材四周有留白，实际圆形轮廓应占满 16px 图标槽。
        renderer.reset(selector_viewport);
        selector.as_widget().draw(
            &selector_tree,
            &mut renderer,
            &Theme::Dark,
            &renderer::Style::default(),
            Layout::new(&selector_node),
            mouse::Cursor::Unavailable,
            &selector_viewport,
        );
        let pixels =
            Headless::screenshot(&mut renderer, Size::new(200, 400), 1.0, palette.background);
        for x in [8, 23] {
            assert!(pixels[(16 * 200 + x) * 4] > 180);
        }
        let mut selected = Vec::new();
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            selector.as_widget_mut().update(
                &mut selector_tree,
                &Event::Mouse(event),
                Layout::new(&selector_node),
                mouse::Cursor::Available(Point::new(50.0, 15.0)),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut selected),
                &selector_viewport,
            );
        }
        selector = make_selector();
        selector_tree.diff(&selector);
        {
            let mut overlay = selector
                .as_widget_mut()
                .overlay(
                    &mut selector_tree,
                    Layout::new(&selector_node),
                    &renderer,
                    &selector_viewport,
                    Vector::ZERO,
                )
                .unwrap();
            let menu = overlay.as_overlay_mut();
            super::finish_transition(menu, &renderer, selector_viewport.size(), &mut now);
            let node = menu.layout(&renderer, selector_viewport.size());
            let rows = Layout::new(&node).child(0).child(0);
            let first = rows.child(0).bounds();
            let second = rows.child(1).bounds();
            assert!((second.y - first.y - first.height - 2.0).abs() < 0.01);
            for event in [
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ] {
                menu.update(
                    &Event::Mouse(event),
                    Layout::new(&node),
                    mouse::Cursor::Available(second.center()),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut selected),
                );
            }
            super::finish_transition(menu, &renderer, selector_viewport.size(), &mut now);
        }
        assert_eq!(selected, vec![1]);
        assert!(
            selector
                .as_widget_mut()
                .overlay(
                    &mut selector_tree,
                    Layout::new(&selector_node),
                    &renderer,
                    &selector_viewport,
                    Vector::ZERO,
                )
                .is_none()
        );
        for (event, captured, expected) in [
            (
                Event::Keyboard(keyboard::Event::ModifiersChanged(
                    keyboard::Modifiers::COMMAND,
                )),
                false,
                None,
            ),
            (
                Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
                }),
                true,
                Some(1),
            ),
            (
                Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
                }),
                true,
                None,
            ),
            (
                Event::Keyboard(keyboard::Event::ModifiersChanged(
                    keyboard::Modifiers::default(),
                )),
                false,
                None,
            ),
        ] {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            selector.as_widget_mut().update(
                &mut selector_tree,
                &event,
                Layout::new(&selector_node),
                mouse::Cursor::Available(Point::new(50.0, 15.0)),
                &renderer,
                &mut clipboard::Null,
                &mut shell,
                &selector_viewport,
            );
            assert_eq!(shell.is_event_captured(), captured);
            assert_eq!(messages, expected.into_iter().collect::<Vec<_>>());
        }
        let temporary_root = std::env::temp_dir().canonicalize().unwrap();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = temporary_root.join(format!(
            "padnorm-properties-{}-{unique}",
            std::process::id()
        ));
        let device = padnorm_core::mapping::gamepad::models::find("dualsense").unwrap();
        let saved = default_snapshot(&directory, device);
        let page = crate::ui::pages::mapping::Page::new(
            &saved,
            padnorm_core::integrations::output::Output::new(|_| {}),
        );
        let registry = padnorm_core::plugins::Registry::default();
        let icons = Default::default();
        let mut properties = page.properties(palette, false, &registry, &icons);
        let mut properties_tree = widget::Tree::new(&properties);
        // 确保属性内容超过视口，两侧留白都能触发滚动。
        let viewport = Rectangle::with_size(Size::new(280.0, 220.0));
        let properties_node = properties.as_widget_mut().layout(
            &mut properties_tree,
            &renderer,
            &layout::Limits::new(viewport.size(), viewport.size()),
        );
        let mut probe = Offset::default();
        properties.as_widget_mut().operate(
            &mut properties_tree,
            Layout::new(&properties_node),
            &renderer,
            &mut probe,
        );
        let editor_bounds = probe.1;
        assert_eq!(editor_bounds.x, 0.0);
        assert_eq!(editor_bounds.width, viewport.width);
        assert_eq!(editor_bounds.y, 4.0);
        let gutters = [
            Point::new(1.0, editor_bounds.center_y()),
            Point::new(279.0, editor_bounds.center_y()),
        ];
        for cursor in gutters
            .into_iter()
            .chain([Point::new(1.0, viewport.height - 30.0)])
        {
            let before = probe.0;
            properties.as_widget_mut().update(
                &mut properties_tree,
                &Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -8.0 },
                }),
                Layout::new(&properties_node),
                mouse::Cursor::Available(cursor),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut Vec::new()),
                &viewport,
            );
            properties.as_widget_mut().operate(
                &mut properties_tree,
                Layout::new(&properties_node),
                &renderer,
                &mut probe,
            );
            if editor_bounds.contains(cursor) {
                assert!(probe.0 > before);
            } else {
                assert_eq!(probe.0, before);
            }
        }
        let options = (0_usize..64).collect::<Vec<_>>();
        let builds = std::cell::Cell::new(0);
        let mut control = select::view(
            palette,
            &options,
            None,
            Some(std::convert::identity),
            |option| {
                builds.set(builds.get() + 1);
                option.to_string()
            },
        );
        let mut control_tree = widget::Tree::new(&control);
        let trigger_node = control
            .as_widget_mut()
            .layout(
                &mut control_tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(200.0, 480.0)),
            )
            .move_to(Point::new(20.0, 20.0));
        let open_control = |control: &mut Element<'_, usize>, tree: &mut widget::Tree| {
            for event in [
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ] {
                control.as_widget_mut().update(
                    tree,
                    &Event::Mouse(event),
                    Layout::new(&trigger_node),
                    mouse::Cursor::Available(trigger_node.bounds().center()),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut Vec::new()),
                    &editor_bounds,
                );
            }
        };
        open_control(&mut control, &mut control_tree);
        assert_eq!(builds.get(), 0);
        let mut menu_overlay = control
            .as_widget_mut()
            .overlay(
                &mut control_tree,
                Layout::new(&trigger_node),
                &renderer,
                &editor_bounds,
                Vector::ZERO,
            )
            .unwrap();
        assert_eq!(builds.get(), options.len());
        let menu = menu_overlay.as_overlay_mut();
        super::finish_transition(menu, &renderer, Size::new(640.0, 480.0), &mut now);
        let node = menu.layout(&renderer, Size::new(640.0, 480.0));
        let inside = Point::new(100.0, 100.0);
        let parent = Point::new(250.0, editor_bounds.center_y());
        let outside = Point::new(500.0, 300.0);
        let dispatch =
            |menu: &mut dyn overlay::Overlay<usize, Theme, Renderer>, event: &Event, cursor| {
                let mut messages = Vec::new();
                let mut shell = Shell::new(&mut messages);
                menu.update(
                    event,
                    Layout::new(&node),
                    mouse::Cursor::Available(cursor),
                    &renderer,
                    &mut clipboard::Null,
                    &mut shell,
                );
                assert!(shell.is_empty());
                (shell.is_event_captured(), shell.is_layout_invalid())
            };
        let offset = |menu: &mut dyn overlay::Overlay<usize, Theme, Renderer>| {
            let mut offset = Offset::default();
            menu.operate(Layout::new(&node), &renderer, &mut offset);
            offset.0
        };
        let wheel = |delta| Event::Mouse(mouse::Event::WheelScrolled { delta });

        assert!(
            dispatch(
                menu,
                &wheel(mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 }),
                inside,
            )
            .0
        );
        let scrolled = offset(menu);
        assert!(scrolled > 0.0);

        for delta in [
            mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
            mouse::ScrollDelta::Pixels { x: 0.0, y: -40.0 },
        ] {
            for cursor in [parent, gutters[0], gutters[1]] {
                assert!(dispatch(menu, &wheel(delta), cursor).0);
            }
            assert!(!dispatch(menu, &wheel(delta), outside).0);
            assert_eq!(offset(menu), scrolled);
        }
        let middle = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Middle));
        assert!(dispatch(menu, &middle, parent).0);
        assert!(!dispatch(menu, &middle, outside).0);
        assert_eq!(offset(menu), scrolled);

        for y in [-10000.0, 10000.0] {
            let event = wheel(mouse::ScrollDelta::Pixels { x: 0.0, y });
            assert!(dispatch(menu, &event, inside).0);
            let edge = offset(menu);
            assert!(dispatch(menu, &event, inside).0);
            assert_eq!(offset(menu), edge);
        }

        drop(menu_overlay);
        for event in [
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                modified_key: keyboard::Key::Named(keyboard::key::Named::Escape),
                physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Escape),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::default(),
                text: None,
                repeat: false,
            }),
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        ] {
            open_control(&mut control, &mut control_tree);
            {
                let mut menu_overlay = control
                    .as_widget_mut()
                    .overlay(
                        &mut control_tree,
                        Layout::new(&trigger_node),
                        &renderer,
                        &editor_bounds,
                        Vector::ZERO,
                    )
                    .unwrap();
                let menu = menu_overlay.as_overlay_mut();
                super::finish_transition(menu, &renderer, Size::new(640.0, 480.0), &mut now);
                assert_eq!(dispatch(menu, &event, parent), (true, true));
                super::finish_transition(menu, &renderer, Size::new(640.0, 480.0), &mut now);
            }
            assert!(
                control
                    .as_widget_mut()
                    .overlay(
                        &mut control_tree,
                        Layout::new(&trigger_node),
                        &renderer,
                        &editor_bounds,
                        Vector::ZERO
                    )
                    .is_none()
            );
        }
        assert_eq!(builds.get(), options.len());
        let cleanup = directory.canonicalize().unwrap();
        assert!(cleanup.starts_with(&temporary_root) && cleanup != temporary_root);
        std::fs::remove_dir_all(cleanup).unwrap();
    }
}
