//! 左侧导航、SDL 设备状态与选择。

use std::{
    hash::{Hash, Hasher},
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::Duration,
};

use iced::widget::{
    Space, column, container, mouse_area, rich_text, row, scrollable, span, svg, text,
};
use iced::{Border, Element, Fill, Font, Padding, Pixels, Subscription, alignment, font};

use crate::mapping::gamepad::{
    Command, DeviceStatus, Phase, Status,
    device::models::{DEVICES, DeviceDefinition},
    discovery::Connection,
};

use crate::assets::navigation;

use super::{controls, main_page::Page, theme};

use super::theme::FONT;

#[derive(Clone)]
pub(super) struct Sidebar {
    commands: mpsc::Sender<Command>,
    wake: crate::plugins::runtime::Wake,
    events: Events,
    status: Status,
    selected: Option<Selection>,
    debug: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Selection {
    Device(String),
    Preview(&'static str),
}

#[derive(Debug, Clone)]
pub(super) enum Message {
    SetEnabled(String, bool),
    Select(Selection),
    Status(Status),
    Navigate(Page),
}

// 订阅只在收到状态变更时发消息，空闲时不触发界面重绘。
#[derive(Clone)]
struct Events(Arc<Mutex<mpsc::Receiver<Status>>>);

impl Hash for Events {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

impl Sidebar {
    pub(super) fn new(
        commands: mpsc::Sender<Command>,
        events: mpsc::Receiver<Status>,
        debug: bool,
        wake: crate::plugins::runtime::Wake,
    ) -> Self {
        Self {
            commands,
            wake,
            events: Events(Arc::new(Mutex::new(events))),
            status: Status::default(),
            selected: DEVICES
                .first()
                .filter(|_| debug)
                .map(|model| Selection::Preview(model.id)),
            debug,
        }
    }

    /// 热加载全局 debug：同步预览开关；关闭时清除已失效的预览选区，回退首个已连接设备。
    pub(super) fn set_debug(&mut self, debug: bool) {
        self.debug = debug;
        if !debug && matches!(self.selected, Some(Selection::Preview(_))) {
            self.selected = self
                .status
                .devices
                .first()
                .map(|device| Selection::Device(device.info.id.clone()));
        }
    }

    pub(super) fn update(&mut self, message: Message) {
        match message {
            Message::SetEnabled(id, enabled) => {
                let Some(device) = self
                    .status
                    .devices
                    .iter_mut()
                    .find(|device| device.info.id == id)
                else {
                    return;
                };
                if enabled && !device.info.can_takeover {
                    return;
                }
                self.selected = Some(Selection::Device(id.clone()));
                device.metrics = None;
                device.phase = match self.commands.send(Command::SetEnabled { id, enabled }) {
                    Ok(()) if enabled => Phase::Starting,
                    Ok(()) => Phase::Stopping,
                    Err(_) => Phase::Failed(i18n!(device_thread_stopped).into()),
                };
                self.wake.signal();
            }
            Message::Status(status) => {
                let selected_model = self.selected_model();
                self.status = status;
                if self.selected_device().is_none() {
                    let preview = selected_model.filter(|_| self.debug);
                    self.selected = preview
                        .and_then(|model| {
                            self.status
                                .devices
                                .iter()
                                .find(|device| device.info.model == Some(model))
                        })
                        .map(|device| Selection::Device(device.info.id.clone()))
                        .or_else(|| preview.map(|model| Selection::Preview(model.id)))
                        .or_else(|| {
                            self.status
                                .devices
                                .first()
                                .map(|device| Selection::Device(device.info.id.clone()))
                        });
                }
            }
            Message::Select(selection) => {
                let available = match &selection {
                    Selection::Device(id) => self
                        .status
                        .devices
                        .iter()
                        .any(|device| &device.info.id == id),
                    Selection::Preview(id) => self.previews().any(|model| &model.id == id),
                };
                if available {
                    self.selected = Some(selection);
                }
            }
            // 页面选择交给主页面，导航不改变设备状态。
            Message::Navigate(_) => {}
        }
    }

    pub(super) fn selected_device(&self) -> Option<&DeviceStatus> {
        let Some(Selection::Device(id)) = self.selected.as_ref() else {
            return None;
        };
        self.status
            .devices
            .iter()
            .find(|device| &device.info.id == id)
    }

    pub(super) fn selected_model(&self) -> Option<&'static DeviceDefinition> {
        match self.selected.as_ref() {
            Some(Selection::Preview(id)) => crate::mapping::gamepad::device::models::find(id),
            _ => self.selected_device().and_then(|device| device.info.model),
        }
    }

    fn previews(&self) -> impl Iterator<Item = &'static DeviceDefinition> + '_ {
        DEVICES.iter().copied().filter(|model| {
            self.debug
                && !self
                    .status
                    .devices
                    .iter()
                    .any(|device| device.info.model == Some(*model))
        })
    }

    pub(super) fn subscription(&self) -> Subscription<Message> {
        iced::time::every(Duration::from_millis(100))
            .with(self.events.clone())
            .filter_map(|(events, _)| {
                events
                    .0
                    .lock()
                    .expect("设备状态接收器未发生异常")
                    .try_iter()
                    .last()
                    .map(Message::Status)
            })
    }

    pub(super) fn view<'a, M: Clone + 'a>(
        &'a self,
        active: Page,
        profiles: Element<'a, M>,
        on_message: impl Fn(Message) -> M + 'a,
    ) -> Element<'a, M> {
        let brand = row![
            gamepad(25),
            text("PadNorm / CONTROL")
                .size(15)
                .font(Font {
                    weight: font::Weight::Bold,
                    ..FONT
                })
                .line_height(Pixels(22.0))
                .color(theme::text_bright()),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center);

        let navigation = column(
            [
                (Page::Mapping, i18n!(mapping_title)),
                (Page::Plugin, i18n!(plugin_title)),
            ]
            .into_iter()
            .map(|(page, title)| {
                controls::button(
                    row![
                        navigation_icon(page).color(if active == page {
                            theme::curve()
                        } else {
                            theme::text()
                        }),
                        text(title).size(14).font(FONT).line_height(Pixels(20.0)),
                    ]
                    .spacing(10)
                    .align_y(alignment::Vertical::Center),
                    if active == page {
                        controls::ButtonTone::Navigation
                    } else {
                        controls::ButtonTone::Text
                    },
                )
                .width(Fill)
                .height(40)
                .padding(10)
                .on_press(Message::Navigate(page))
                .into()
            }),
        )
        .spacing(6);

        let devices: Element<'_, Message> = if self.status.devices.is_empty() && !self.debug {
            controls::caption(i18n!(device_not_found)).into()
        } else {
            column(
                self.status
                    .devices
                    .iter()
                    .map(|device| self.device_card(device))
                    .chain(self.previews().map(|model| self.preview_card(model))),
            )
            .spacing(8)
            .into()
        };
        let mut content = column![brand].spacing(24);
        let registry = crate::plugins::registry().expect("启动时已读取插件目录");
        if self.status.discovery_error.is_some()
            || !self.status.mapping_errors.is_empty()
            || !registry.diagnostics().is_empty()
            || !self.status.plugin_diagnostics.is_empty()
        {
            let errors = self
                .status
                .discovery_error
                .iter()
                .map(|error| {
                    controls::caption(i18n!(err_device_discover, error = error))
                        .color(theme::warning())
                        .into()
                })
                .chain(self.status.mapping_errors.iter().map(|(device, error)| {
                    let name = device
                        .and_then(crate::mapping::gamepad::device::models::find)
                        .map_or(i18n!(settings_global), |device| device.name);
                    controls::caption(i18n!(profile_load_failed, name = name, error = error))
                        .color(theme::warning())
                        .into()
                }))
                .chain(
                    registry
                        .diagnostics()
                        .iter()
                        .chain(&self.status.plugin_diagnostics)
                        .map(|diagnostic| {
                            controls::caption(diagnostic.message.clone())
                                .color(match diagnostic.level {
                                    padnorm_plugin_api::DiagnosticLevel::Warning => {
                                        theme::warning()
                                    }
                                    padnorm_plugin_api::DiagnosticLevel::Error => theme::danger(),
                                })
                                .into()
                        }),
                );
            content = content.push(column(errors).spacing(8));
        }
        let navigation: Element<'_, Message> = content
            .extend([
                devices,
                controls::caption(i18n!(ui_workspace)).into(),
                navigation.into(),
            ])
            .into();
        let scrollbar_inset = theme::PANEL_RADIUS - theme::SCROLLBAR_WIDTH / 2.0;
        let scrollbar_space = theme::SCROLLBAR_WIDTH + 2.0 * scrollbar_inset;
        let settings = controls::button(
            row![
                navigation_icon(Page::Setting).color(theme::text()),
                text(i18n!(settings_title))
                    .size(14)
                    .font(FONT)
                    .line_height(Pixels(20.0)),
                controls::caption(concat!("v", env!("CARGO_PKG_VERSION")))
                    .color(theme::text_tertiary()),
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center),
            controls::ButtonTone::Text,
        )
        .width(Fill)
        .height(20)
        .padding(0)
        .on_press(on_message(Message::Navigate(Page::Setting)));
        let content = scrollable(
            container(column![navigation.map(on_message), profiles].spacing(24))
                .width(Fill)
                .padding(Padding {
                    top: 20.0 - scrollbar_inset,
                    right: scrollbar_space,
                    bottom: 20.0 - scrollbar_inset,
                    left: 20.0,
                }),
        )
        .style(controls::scrollable_style)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::default()
                .width(theme::SCROLLBAR_WIDTH)
                .scroller_width(theme::SCROLLBAR_WIDTH)
                .margin(scrollbar_inset),
        ))
        .width(Fill)
        .height(Fill);
        // 设置入口固定在底部，不随设备、导航和配置列表滚动。
        let footer = container(settings).padding(Padding {
            top: 0.0,
            right: 20.0,
            bottom: 20.0 - scrollbar_inset,
            left: 20.0,
        });
        controls::panel(column![content, footer], theme::panel())
            .padding(Padding::ZERO.top(scrollbar_inset).bottom(scrollbar_inset))
            .into()
    }

    fn device_card<'a>(&self, device: &'a DeviceStatus) -> Element<'a, Message> {
        let online = container(Space::new().width(5).height(5)).style(|_| container::Style {
            background: Some(theme::success_outline().into()),
            border: Border {
                radius: 2.5.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });
        let connection = match device.info.connection {
            Connection::Wired => i18n!(device_sdl_wired),
            Connection::Wireless => i18n!(device_sdl_wireless),
            Connection::Unknown => i18n!(device_sdl_connected),
        };
        let name = device
            .info
            .model
            .map_or(device.info.name.as_str(), |model| model.name);
        let enabled = matches!(device.phase, Phase::Active | Phase::Stopping)
            || (matches!(device.phase, Phase::Failed(_))
                && self.status.remembered_devices.contains_key(&device.info.id));
        let busy = matches!(device.phase, Phase::Starting | Phase::Stopping);
        let heading = row![
            text(name)
                .size(14)
                .line_height(Pixels(20.0))
                .font(Font {
                    weight: font::Weight::Medium,
                    ..FONT
                })
                .color(theme::text_bright())
                .width(Fill),
            controls::toggle(
                enabled,
                (!busy && (device.info.can_takeover || enabled))
                    .then(|| Message::SetEnabled(device.info.id.clone(), !enabled)),
            ),
        ]
        .align_y(alignment::Vertical::Center);
        let mut info = row![online, controls::caption(connection)]
            .spacing(5)
            .align_y(alignment::Vertical::Center);
        if let Some(metrics) = device.metrics {
            let mut spans = vec![
                span(metrics.frequency_hz.to_string()).color(theme::success_text()),
                span(" Hz"),
            ];
            if let Some(duration) = metrics.conversion_time {
                let color = if duration > Duration::from_micros(100) {
                    theme::warning()
                } else {
                    theme::success_text()
                };
                spans.extend([
                    span(format!(" {:.0}", duration.as_secs_f64() * 1_000_000.0)).color(color),
                    span(" µs"),
                ]);
            }
            info = info.push(Space::new().width(Fill)).push(
                rich_text::<(), _, _, _>(spans)
                    .font(FONT)
                    .size(theme::CAPTION_SIZE)
                    .line_height(Pixels(theme::CAPTION_LINE_HEIGHT))
                    .color(theme::text()),
            );
        }
        let mut content = column![heading, info].spacing(6);
        let detail = match &device.phase {
            Phase::Starting => Some(i18n!(device_starting)),
            Phase::Stopping => Some(i18n!(device_stopping)),
            Phase::Failed(error) => Some(error.as_str()),
            Phase::Released if !device.info.can_takeover => {
                Some(i18n!(device_takeover_unavailable))
            }
            Phase::Released | Phase::Active => None,
        };
        if let Some(detail) = detail {
            content = content.push(controls::caption(detail));
        }
        self.selectable_card(content.into(), Selection::Device(device.info.id.clone()))
    }

    fn preview_card(&self, model: &'static DeviceDefinition) -> Element<'_, Message> {
        self.selectable_card(
            column![
                text(model.name)
                    .size(14)
                    .line_height(Pixels(20.0))
                    .font(Font {
                        weight: font::Weight::Medium,
                        ..FONT
                    })
                    .color(theme::text_bright()),
                controls::caption(i18n!(device_debug_preview)),
            ]
            .spacing(6)
            .into(),
            Selection::Preview(model.id),
        )
    }

    fn selectable_card<'a>(
        &self,
        content: Element<'a, Message>,
        selection: Selection,
    ) -> Element<'a, Message> {
        let selected = self.selected.as_ref() == Some(&selection);
        mouse_area(
            container(content)
                .width(Fill)
                .padding(10)
                .style(move |_| container::Style {
                    background: Some(theme::background().into()),
                    border: Border {
                        color: if selected {
                            theme::blue()
                        } else {
                            theme::control_outline()
                        },
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..container::Style::default()
                }),
        )
        .on_press(Message::Select(selection))
        .into()
    }
}

fn gamepad(size: u32) -> controls::Graphic {
    controls::operation_icon(navigation::GAMEPAD, size, theme::curve())
}

fn navigation_icon(page: Page) -> controls::Graphic {
    static PLUGIN: OnceLock<svg::Handle> = OnceLock::new();
    static SETTING: OnceLock<svg::Handle> = OnceLock::new();
    let handle = match page {
        Page::Mapping => return gamepad(17),
        Page::Plugin => {
            PLUGIN.get_or_init(|| svg::Handle::from_memory(navigation::PLUGIN.as_bytes()))
        }
        Page::Setting => SETTING.get_or_init(|| svg::Handle::from_memory(navigation::SETTINGS)),
    };
    controls::Graphic::square(handle.clone(), 17)
}

#[cfg(test)]
#[path = "../../tests/src/ui/left_sidebar_test.rs"]
mod tests;
