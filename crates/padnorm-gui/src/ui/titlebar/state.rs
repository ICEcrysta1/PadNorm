//! 标题栏的窗口事件、主题就绪状态及原生按钮测量。

use iced_controls::runtime::Subscription;
use iced_controls::runtime::Task;
use iced_controls::runtime::window;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_platform::window as native;

use crate::ui::theme::Palette;

pub(in crate::ui) struct Titlebar {
    pub(super) height: f32,
    pub(super) buttons_width: f32,
    opening: Opening,
}

enum Opening {
    Ready,
    WaitingForTheme(Option<window::Id>),
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    Opened(window::Id),
    Installed(window::Id, Result<(), Text>),
    Refresh(window::Id),
    Measured(Result<Option<(f32, f32)>, Text>),
    Drag,
    Maximize,
}

impl Titlebar {
    pub(in crate::ui) fn new(wait_for_theme: bool) -> Self {
        Self {
            height: native::TITLEBAR_HEIGHT,
            buttons_width: 0.0,
            opening: if wait_for_theme {
                Opening::WaitingForTheme(None)
            } else {
                Opening::Ready
            },
        }
    }

    pub(in crate::ui) fn update_theme(
        &mut self,
        palette: Palette,
        loading: bool,
        changed: bool,
    ) -> Task<Message> {
        if let Opening::WaitingForTheme(id) = self.opening {
            if loading {
                return Task::none();
            }
            self.opening = Opening::Ready;
            return id.map_or_else(Task::none, |id| Self::install(palette, id));
        }
        if changed {
            window::latest().and_then(move |id| Self::measure(palette, id))
        } else {
            Task::none()
        }
    }

    pub(in crate::ui) fn update(
        &mut self,
        palette: Palette,
        message: Message,
    ) -> Result<Task<Message>, Text> {
        Ok(match message {
            Message::Opened(id) => match &mut self.opening {
                Opening::Ready => Self::install(palette, id),
                Opening::WaitingForTheme(opened) => {
                    *opened = Some(id);
                    Task::none()
                }
            },
            Message::Installed(id, result) => {
                result?;
                // 主题底色和原生边框已就绪，再让窗口可见。
                window::set_mode(id, window::Mode::Windowed)
                    .chain(window::gain_focus(id))
                    .chain(Self::measure(palette, id))
            }
            Message::Refresh(id) => Self::measure(palette, id),
            Message::Measured(result) => {
                if let Some((height, buttons_width)) = result? {
                    self.height = height;
                    self.buttons_width = buttons_width;
                }
                Task::none()
            }
            Message::Drag => window::latest().and_then(window::drag),
            Message::Maximize => window::latest().and_then(window::toggle_maximize),
        })
    }

    fn install(palette: Palette, id: window::Id) -> Task<Message> {
        let iced_controls::style::Color { r, g, b, .. } = palette.background;
        window::run(id, move |window| {
            native::install(window, [r, g, b]).map_err(native_error)
        })
        .map(move |result| Message::Installed(id, result))
    }

    pub(in crate::ui) fn subscription(&self) -> Subscription<Message> {
        window::events().filter_map(|(id, event)| match event {
            window::Event::Opened { .. } => Some(Message::Opened(id)),
            window::Event::Resized(_) | window::Event::Rescaled(_) => Some(Message::Refresh(id)),
            _ => None,
        })
    }

    fn measure(palette: Palette, id: window::Id) -> Task<Message> {
        let iced_controls::style::Color { r, g, b, .. } = palette.background;
        window::run(id, move |window| {
            native::measure(window, [r, g, b]).map_err(native_error)
        })
        .map(Message::Measured)
    }
}

fn native_error(error: native::Error) -> Text {
    match error {
        native::Error::UnsupportedHandle => message::err_ui_native_window(),
        native::Error::Frame(error) => {
            message::err_ui_native_frame(&padnorm_core::integrations::errors::to_text(&error))
        }
        native::Error::System(error) => padnorm_core::integrations::errors::to_text(&error),
    }
}
