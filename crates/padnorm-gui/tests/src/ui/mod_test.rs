//! GUI 测试共用的配置准备、事件收集和弹层动画推进。

use std::path::Path;
use std::sync::mpsc;

use iced_controls::interaction::Event as UiEvent;
use iced_controls::interaction::Shell;
use iced_controls::interaction::clipboard;
use iced_controls::interaction::mouse;
use iced_controls::layout::Size;
use iced_controls::render::Layout;
use iced_controls::render::Renderer;
use iced_controls::style::Theme;
use padnorm_core::files::catalog::Snapshot;
use padnorm_core::integrations::output::Event;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::settings::profile::Profile;

use crate::ui::app::theme;

pub(super) fn default_snapshot(directory: &Path, device: &'static DeviceDefinition) -> Snapshot {
    let path = directory.join(device.id).join("default.yaml");
    fs_kit::read_or_create_text(&path, || Profile::default().to_yaml()).unwrap();
    Snapshot::read(directory, device).unwrap()
}

pub(super) fn capture_output() -> (Output, mpsc::Receiver<Event>) {
    let (sender, receiver) = mpsc::channel();
    let output = Output::new(move |event| {
        let _ = sender.send(event);
    });
    (output, receiver)
}

pub(super) fn finish_popup_transition<M>(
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
            &UiEvent::Window(iced_controls::runtime::window::Event::RedrawRequested(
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
