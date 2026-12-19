//! 标题栏的窗口事件、主题就绪状态与最大化状态。

use std::time::Instant;

use iced_controls::layout::Size;
use iced_controls::runtime::Subscription;
use iced_controls::runtime::Task;
use iced_controls::runtime::window;
use iced_controls::style::Animation;
use iced_controls::style::Easing;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_platform::window as native;

use crate::ui::app::theme::Palette;
use crate::ui::app::theme::installed_font_family;

pub(in crate::ui) struct Titlebar {
    pub(super) maximized: bool,
    pub(super) focused: bool,
    pub(super) caption: Option<Caption>,
    opening: Opening,
}

pub(super) struct Caption {
    pub(super) buttons: native::CaptionButtons,
    pub(super) hover: [Animation<bool>; 3],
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
    Prepared(window::Id, bool),
    Redrawn,
    Revealed(window::Id, Result<(), Text>),
    Refresh(window::Id),
    ThemeUpdated(Result<(), Text>),
    Maximized(bool),
    ButtonSize(Size),
    Minimize,
    Focused(bool),
    Hover(usize, bool),
    Drag,
    Maximize,
}

impl Titlebar {
    pub(in crate::ui) fn new(wait_for_theme: bool) -> Self {
        Self {
            maximized: false,
            focused: true,
            caption: native::caption_buttons(installed_font_family).map(|buttons| Caption {
                hover: std::array::from_fn(|_| {
                    Animation::new(false)
                        .duration(buttons.fade)
                        .easing(Easing::EaseOutCubic)
                }),
                buttons,
            }),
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
            let iced_controls::style::Color { r, g, b, .. } = palette.background;
            window::latest().and_then(move |id| {
                window::run(id, move |window| {
                    native::update_theme(window, [r, g, b]).map_err(native_error)
                })
                .map(Message::ThemeUpdated)
            })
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
                    show.chain(
                        window::is_maximized(id)
                            .map(move |maximized| Message::Prepared(id, maximized)),
                    )
                } else {
                    show.chain(window::gain_focus(id))
                }
            }
            Message::Prepared(id, maximized) => {
                self.maximized = maximized;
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
                window::gain_focus(id)
            }
            Message::ThemeUpdated(result) => {
                result?;
                Task::none()
            }
            Message::Refresh(id) => window::is_maximized(id).map(Message::Maximized),
            Message::Maximized(maximized) => {
                self.maximized = maximized;
                Task::none()
            }
            Message::ButtonSize(size) => {
                native::set_caption_button_size(size.width, size.height);
                Task::none()
            }
            Message::Focused(focused) => {
                self.focused = focused;
                Task::none()
            }
            Message::Hover(index, entered) => {
                if let Some(caption) = &mut self.caption {
                    caption.hover[index].go_mut(entered, Instant::now());
                }
                Task::none()
            }
            Message::Minimize => window::latest().and_then(|id| window::minimize(id, true)),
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
        let events = window::events().with(self.caption.is_some()).filter_map(
            |(has_buttons, (id, event))| match event {
                window::Event::Opened { .. } => Some(Message::Opened(id)),
                window::Event::Resized(_) | window::Event::Rescaled(_) if has_buttons => {
                    Some(Message::Refresh(id))
                }
                window::Event::Focused if has_buttons => Some(Message::Focused(true)),
                window::Event::Unfocused if has_buttons => Some(Message::Focused(false)),
                _ => None,
            },
        );
        let now = Instant::now();
        if matches!(self.opening, Opening::WaitingForFrame(_))
            || self.caption.as_ref().is_some_and(|caption| {
                caption
                    .hover
                    .iter()
                    .any(|animation| animation.is_animating(now))
            })
        {
            Subscription::batch([events, window::frames().map(|_| Message::Redrawn)])
        } else {
            events
        }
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
