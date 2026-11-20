use super::*;
use iced::advanced::{Layout, Renderer as _, Shell, clipboard, layout, mouse, renderer, widget};
use iced::{Event, Point, Rectangle, Renderer, Size, Theme, Vector};

#[test]
#[ignore = "需要GPU的配置菜单消息、关闭及定位回归"]
fn menu_targets_its_profile_and_closes_after_each_action() {
    let previous_language = crate::i18n::language();
    crate::i18n::set_language(crate::settings::Language::ZhHans);
    let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
    let mut renderer = runtime
        .block_on(<Renderer as renderer::Headless>::new(
            theme::FONT,
            theme::TEXT_SIZE.into(),
            Some("wgpu"),
        ))
        .expect("配置菜单回归需要可用的GPU");
    let viewport = Rectangle::with_size(Size::new(480.0, 320.0));
    for (index, expected) in [
        (0, Action::Rename),
        (1, Action::Copy),
        (2, Action::Export),
        (4, Action::Reset),
        (5, Action::Delete),
    ] {
        let mut menu = view("待操作配置.yaml", true, true);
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
                text_color: theme::text_primary(),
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
            let panel_node = panel.layout(&renderer, viewport.size());
            let content = Layout::new(&panel_node).children().next().unwrap();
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
            assert_eq!(content.bounds().x - panel_node.bounds().x, 10.0);
            assert_eq!(content.bounds().y - panel_node.bounds().y, 10.0);
            let first_button = content.children().next().unwrap();
            let button_content = first_button.children().next().unwrap();
            assert_eq!(button_content.bounds().x - first_button.bounds().x, 10.0);
            assert!(
                first_button.bounds().x + first_button.bounds().width
                    - button_content.bounds().x
                    - button_content.bounds().width
                    >= 10.0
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
                        text_color: theme::text_primary(),
                    },
                    Layout::new(&panel_node),
                    mouse::Cursor::Available(target),
                );
                let pixels = renderer::Headless::screenshot(
                    &mut renderer,
                    Size::new(720, 480),
                    1.5,
                    theme::background(),
                );
                let path = std::env::temp_dir()
                    .join(format!("padnorm-profile-menu-{}.png", std::process::id()));
                resvg::tiny_skia::Pixmap::from_vec(
                    pixels,
                    resvg::tiny_skia::IntSize::from_wh(720, 480).unwrap(),
                )
                .unwrap()
                .save_png(&path)
                .unwrap();
                println!("配置菜单预览：{}", path.display());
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
    crate::i18n::set_language(previous_language);
}
