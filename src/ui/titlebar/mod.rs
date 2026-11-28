//! 自定义左侧顶栏，为 Windows 原生标题按钮保留透明区域。

mod native;

use iced::Element;
use iced::Fill;
use iced::Font;
use iced::Padding;
use iced::Subscription;
use iced::Task;
use iced::alignment;
use iced::font;
use iced::widget::Space;
use iced::widget::container;
use iced::widget::mouse_area;
use iced::widget::row;
use iced::widget::text;
use iced::window;

use super::theme::Palette;
use super::theme::{self};

/// 窗口是否处于后台（最小化或前台全屏），供流光停表轮询。
pub(super) fn background() -> bool {
    native::background()
}

pub(super) fn resize_state() -> (u64, bool) {
    native::resize_state()
}

pub(super) struct Titlebar {
    height: f32,
    buttons_width: f32,
    opening: Opening,
}

enum Opening {
    Ready,
    WaitingForTheme(Option<window::Id>),
}

#[derive(Debug, Clone)]
pub(super) enum Message {
    Opened(window::Id),
    Installed(window::Id, Result<(), String>),
    Refresh(window::Id),
    Measured(Result<Option<(f32, f32)>, String>),
    Drag,
    Maximize,
}

impl Titlebar {
    pub(super) fn new(wait_for_theme: bool) -> Self {
        Self {
            height: native::HEIGHT,
            buttons_width: 0.0,
            opening: if wait_for_theme {
                Opening::WaitingForTheme(None)
            } else {
                Opening::Ready
            },
        }
    }

    pub(super) fn update_theme(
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

    pub(super) fn update(
        &mut self,
        palette: Palette,
        message: Message,
    ) -> Result<Task<Message>, String> {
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
        window::run(id, move |window| {
            native::install(palette, window).map_err(|error| error.to_string())
        })
        .map(move |result| Message::Installed(id, result))
    }

    pub(super) fn subscription(&self) -> Subscription<Message> {
        window::events().filter_map(|(id, event)| match event {
            window::Event::Opened { .. } => Some(Message::Opened(id)),
            window::Event::Resized(_) | window::Event::Rescaled(_) => Some(Message::Refresh(id)),
            _ => None,
        })
    }

    fn measure(palette: Palette, id: window::Id) -> Task<Message> {
        window::run(id, move |window| {
            native::measure(palette, window).map_err(|error| error.to_string())
        })
        .map(Message::Measured)
    }

    pub(super) fn view(&self, palette: Palette) -> Element<'_, Message> {
        let content = container(
            text(crate::i18n::APP_BRAND)
                .size(theme::TEXT_SIZE)
                .font(Font {
                    weight: font::Weight::Medium,
                    ..theme::FONT
                })
                .color(palette.text),
        )
        .width(Fill)
        .height(self.height)
        .padding(Padding {
            left: 12.0,
            ..Padding::ZERO
        })
        .align_y(alignment::Vertical::Center)
        .style(move |_| container::background(palette.background));

        row![
            mouse_area(content)
                .on_press(Message::Drag)
                .on_double_click(Message::Maximize),
            // 保持透明，让 DWM 绘制和响应三枚系统按钮。
            Space::new().width(self.buttons_width).height(self.height),
        ]
        .into()
    }
}
