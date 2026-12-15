//! 标题栏的窗口事件、主题就绪状态及原生按钮测量。

use iced_controls::runtime::Subscription;
use iced_controls::runtime::Task;
use iced_controls::runtime::window;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_platform::window as native;

use crate::ui::theme::Palette;

pub(in crate::ui) struct Titlebar {
    pub(in crate::ui) height: f32,
    pub(super) buttons_width: f32,
    opening: Opening,
}

enum Opening {
    Ready,
    WaitingForTheme(Option<window::Id>),
    WaitingForFrame(window::Id),
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    Opened(window::Id),
    Installed(window::Id, Result<bool, Text>),
    Prepared(window::Id, Option<(f32, f32)>),
    Redrawn,
    Revealed(window::Id, Result<(), Text>),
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

    pub(in crate::ui) fn is_ready(&self) -> bool {
        matches!(self.opening, Opening::Ready)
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
            window::latest().and_then(move |id| Self::measure(palette, id).map(Message::Measured))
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
                Opening::WaitingForFrame(_) => Task::none(),
            },
            Message::Installed(id, result) => {
                let show = window::set_mode(id, window::Mode::Windowed);
                if result? {
                    show.chain(Self::measure(palette, id).map(move |result| {
                        // 遮蔽期间按钮范围可能还不可用，显示后会重新测量。
                        Message::Prepared(id, result.unwrap_or(None))
                    }))
                } else {
                    show.chain(Self::focus(palette, id))
                }
            }
            Message::Prepared(id, bounds) => {
                self.set_bounds(bounds);
                // 从这次更新开始订阅重绘，已在绘制中的窗口会用新布局画完当前帧。
                self.opening = Opening::WaitingForFrame(id);
                Task::none()
            }
            Message::Redrawn => {
                let Opening::WaitingForFrame(id) = self.opening else {
                    return Ok(Task::none());
                };
                self.opening = Opening::Ready;
                // 帧消息经事件队列返回。窗口线程执行任务时，当次绘制和提交尝试已结束。
                window::run(id, |window| native::reveal(window).map_err(native_error))
                    .map(move |result| Message::Revealed(id, result))
            }
            Message::Revealed(id, result) => {
                result?;
                Self::focus(palette, id)
            }
            Message::Refresh(id) => Self::measure(palette, id).map(Message::Measured),
            Message::Measured(result) => {
                self.set_bounds(result?);
                Task::none()
            }
            Message::Drag => window::latest().and_then(window::drag),
            Message::Maximize => window::latest().and_then(window::toggle_maximize),
        })
    }

    fn set_bounds(&mut self, bounds: Option<(f32, f32)>) {
        if let Some((height, buttons_width)) = bounds {
            self.height = height;
            self.buttons_width = buttons_width;
        }
    }

    fn install(palette: Palette, id: window::Id) -> Task<Message> {
        let iced_controls::style::Color { r, g, b, .. } = palette.background;
        window::run(id, move |window| {
            native::install(window, [r, g, b]).map_err(native_error)
        })
        .map(move |result| Message::Installed(id, result))
    }

    pub(in crate::ui) fn subscription(&self) -> Subscription<Message> {
        let events = window::events().filter_map(|(id, event)| match event {
            window::Event::Opened { .. } => Some(Message::Opened(id)),
            window::Event::Resized(_) | window::Event::Rescaled(_) => Some(Message::Refresh(id)),
            _ => None,
        });
        if matches!(self.opening, Opening::WaitingForFrame(_)) {
            Subscription::batch([events, window::frames().map(|_| Message::Redrawn)])
        } else {
            events
        }
    }

    fn focus(palette: Palette, id: window::Id) -> Task<Message> {
        window::gain_focus(id).chain(Self::measure(palette, id).map(Message::Measured))
    }

    fn measure(palette: Palette, id: window::Id) -> Task<Result<Option<(f32, f32)>, Text>> {
        let iced_controls::style::Color { r, g, b, .. } = palette.background;
        window::run(id, move |window| {
            native::measure(window, [r, g, b]).map_err(native_error)
        })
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
