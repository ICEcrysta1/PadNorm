//! 左侧导航与设备接管入口；命令交给设备线程，界面不操作 HID 句柄。

use std::{
    hash::{Hash, Hasher},
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::Duration,
};

use iced::widget::{
    Space, column, container, mouse_area, responsive, row, scrollable, svg, text, tooltip,
};
use iced::{Border, Color, Element, Fill, Font, Padding, Pixels, Subscription, alignment, font};

use crate::devices::{
    Command, DeviceStatus, Phase, Status,
    gamepad::{DEVICES, DeviceDefinition, Transport},
};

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

    pub(super) fn update(&mut self, message: Message) {
        match message {
            Message::SetEnabled(id, enabled) => {
                let Some(device) = self
                    .status
                    .devices
                    .iter_mut()
                    .find(|device| device.id == id)
                else {
                    return;
                };
                if !device.model.passthrough_supported {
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
                if !matches!(
                    &self.selected,
                    Some(Selection::Device(id))
                        if self.status.devices.iter().any(|device| &device.id == id)
                ) {
                    let model = selected_model
                        .filter(|_| self.debug)
                        .or_else(|| self.status.devices.first().map(|device| device.model));
                    self.selected = model.map(|model| {
                        self.status
                            .devices
                            .iter()
                            .find(|device| device.model.id == model.id)
                            .map(|device| Selection::Device(device.id.clone()))
                            .unwrap_or(Selection::Preview(model.id))
                    });
                }
            }
            Message::Select(selection) => {
                let available = match &selection {
                    Selection::Device(id) => {
                        self.status.devices.iter().any(|device| &device.id == id)
                    }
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

    pub(super) fn selected_model(&self) -> Option<&'static DeviceDefinition> {
        match self.selected.as_ref()? {
            Selection::Device(id) => self
                .status
                .devices
                .iter()
                .find(|device| &device.id == id)
                .map(|device| device.model),
            Selection::Preview(id) => crate::devices::gamepad::find(id),
        }
    }

    fn previews(&self) -> impl Iterator<Item = &'static DeviceDefinition> + '_ {
        DEVICES.iter().copied().filter(|model| {
            self.debug
                && !self
                    .status
                    .devices
                    .iter()
                    .any(|device| device.model.id == model.id)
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
                (Page::Mapping, i18n!(nav_mapping)),
                (Page::Plugin, i18n!(nav_plugins)),
            ]
            .into_iter()
            .map(|(page, title)| {
                controls::button(
                    row![
                        navigation_icon(page).style(move |_, _| svg::Style {
                            color: Some(if active == page {
                                theme::curve()
                            } else {
                                theme::text()
                            }),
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
            controls::caption(i18n!(no_gamepad)).into()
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
                    controls::caption(i18n!(discover_failed, error = error))
                        .color(theme::warning())
                        .into()
                })
                .chain(self.status.mapping_errors.iter().map(|(device, error)| {
                    let name = device
                        .and_then(crate::devices::gamepad::find)
                        .map_or(i18n!(global_settings), |device| device.name);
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
                controls::caption(i18n!(workspace)).into(),
                navigation.into(),
            ])
            .into();
        let scrollbar_inset = theme::PANEL_RADIUS - theme::SCROLLBAR_WIDTH / 2.0;
        let scrollbar_space = theme::SCROLLBAR_WIDTH + 2.0 * scrollbar_inset;
        let settings = controls::button(
            row![
                navigation_icon(Page::Setting).style(|_, _| svg::Style {
                    color: Some(theme::text()),
                }),
                text(i18n!(settings))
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
        let enabled = matches!(device.phase, Phase::Active | Phase::Stopping)
            || (matches!(device.phase, Phase::Failed(_))
                && self.status.remembered_devices.contains_key(&device.id));
        let busy = matches!(device.phase, Phase::Starting | Phase::Stopping);
        let toggle = controls::toggle(
            enabled,
            (!busy && device.model.passthrough_supported)
                .then(|| Message::SetEnabled(device.id.clone(), !enabled)),
        );
        let heading = row![
            text(device.model.name)
                .size(14)
                .line_height(Pixels(20.0))
                .font(Font {
                    weight: font::Weight::Medium,
                    ..FONT
                })
                .color(theme::text_bright())
                .width(Fill),
            toggle,
        ]
        .align_y(alignment::Vertical::Center);
        let frequency = device
            .metrics
            .map(|metrics| match metrics.frequency_hz {
                hz if hz >= 1000 && hz % 1000 == 0 => format!("{} kHz", hz / 1000),
                hz => format!("{hz} Hz"),
            })
            .unwrap_or_else(|| "— Hz".into());
        let conversion_time = device
            .metrics
            .and_then(|metrics| metrics.conversion_time)
            .map(|elapsed| format!("{:.3} ms", elapsed.as_secs_f64() * 1000.0))
            .unwrap_or_else(|| "— ms".into());
        let info = responsive(move |size| {
            let online = container(Space::new().width(5).height(5)).style(|_| container::Style {
                background: Some(theme::success_outline().into()),
                border: Border {
                    radius: 2.5.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            });
            let connection = row![
                online,
                controls::caption(match device.transport {
                    Transport::Usb => i18n!(usb_connected),
                    Transport::Bluetooth => i18n!(bluetooth_connected),
                }),
            ]
            .spacing(5)
            .align_y(alignment::Vertical::Center);
            let metrics = row![
                metric(
                    if device.model.is_xbox() {
                        i18n!(update_frequency, frequency = frequency)
                    } else {
                        frequency.clone()
                    },
                    if device.model.is_xbox() {
                        i18n!(polling_frequency_hint)
                    } else {
                        i18n!(report_frequency_hint)
                    },
                    theme::text()
                ),
                metric(
                    conversion_time.clone(),
                    if device.model.is_xbox() {
                        i18n!(xbox_latency_hint)
                    } else {
                        i18n!(hid_latency_hint)
                    },
                    theme::success_text(),
                ),
            ]
            .spacing(5)
            .align_y(alignment::Vertical::Center);
            if size.width < 180.0 {
                column![connection, metrics].spacing(5).into()
            } else {
                row![connection, Space::new().width(Fill), metrics]
                    .align_y(alignment::Vertical::Center)
                    .into()
            }
        })
        .height(iced::Shrink);
        let mut content = column![heading, info].spacing(6);
        let detail = match &device.phase {
            Phase::Starting => Some(i18n!(starting_gamepad)),
            Phase::Stopping => Some(i18n!(stopping_gamepad)),
            Phase::Failed(error) => Some(error.as_str()),
            Phase::Released if !device.model.passthrough_supported => Some(i18n!(editing_only)),
            Phase::Released | Phase::Active => None,
        };
        if let Some(detail) = detail {
            content = content.push(text(detail).size(10).font(FONT).color(if busy {
                theme::text()
            } else {
                theme::warning()
            }));
        }

        self.selectable_card(content.into(), Selection::Device(device.id.clone()))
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
                controls::caption(i18n!(debug_preview)),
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

fn gamepad(size: u32) -> svg::Svg<'static> {
    static ICON: OnceLock<svg::Handle> = OnceLock::new();
    svg(ICON
        .get_or_init(|| svg::Handle::from_memory(include_bytes!("assets/gamepad.svg")))
        .clone())
    .width(size)
    .height(size)
    .style(|_, _| svg::Style {
        color: Some(theme::curve()),
    })
}

fn navigation_icon(page: Page) -> svg::Svg<'static> {
    static PLUGIN: OnceLock<svg::Handle> = OnceLock::new();
    static SETTING: OnceLock<svg::Handle> = OnceLock::new();
    let handle = match page {
        Page::Mapping => return gamepad(17),
        Page::Plugin => PLUGIN.get_or_init(|| {
            svg::Handle::from_memory(include_bytes!("assets/plugin.svg"))
        }),
        Page::Setting => SETTING.get_or_init(|| {
            svg::Handle::from_memory(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" shape-rendering="geometricPrecision"><path d="m9.5 3-.8 2.1-2 .9-2.2-.3-2.5 4.3 1.4 1.7v2.3L2 15.7 4.5 20l2.2-.3 2 .9.8 2.1h5l.8-2.1 2-.9 2.2.3 2.5-4.3-1.4-1.7v-2.3l1.4-1.7-2.5-4.3-2.2.3-2-.9-.8-2.1Z" transform="translate(0 -1)"/><circle cx="12" cy="12" r="3"/></svg>"##)
        }),
    };
    svg(handle.clone()).width(17).height(17)
}

fn metric(value: String, description: &'static str, color: Color) -> Element<'static, Message> {
    tooltip(
        controls::caption(value).color(color),
        container(
            text(description)
                .size(11)
                .font(FONT)
                .color(theme::text_primary()),
        )
        .max_width(280)
        .padding(8)
        .style(|_| container::Style {
            background: Some(theme::control().into()),
            border: Border {
                color: theme::control_outline(),
                width: 1.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        }),
        tooltip::Position::Bottom,
    )
    .gap(6)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_selection_follows_inventory_and_commands_keep_the_instance() {
        let (commands, received) = mpsc::channel();
        let (_, events) = mpsc::channel();
        let mut sidebar = Sidebar::new(
            commands,
            events,
            false,
            crate::plugins::runtime::Wake::new().unwrap(),
        );
        assert!(sidebar.selected_model().is_none());
        assert_eq!(sidebar.previews().count(), 0);
        let edge = crate::devices::gamepad::find("dualsense_edge").unwrap();
        let ds5 = crate::devices::gamepad::find("dualsense_5").unwrap();
        let device = |id: &str, model| DeviceStatus {
            id: id.into(),
            arrival: 0,
            model,
            transport: Transport::Usb,
            phase: Phase::Released,
            metrics: None,
        };
        sidebar.update(Message::Status(Status {
            devices: vec![
                device("edge-one", edge),
                device("edge-two", edge),
                device("ds5", ds5),
            ],
            ..Status::default()
        }));
        sidebar.update(Message::Select(Selection::Device("ds5".into())));
        assert_eq!(sidebar.selected_model().unwrap().id, ds5.id);
        sidebar.update(Message::SetEnabled("ds5".into(), true));
        assert!(
            matches!(received.try_recv().unwrap(), Command::SetEnabled { id, enabled: true } if id == "ds5")
        );
        sidebar.wake.clear();
        sidebar.update(Message::SetEnabled("ds5".into(), false));
        assert!(matches!(
            received.try_recv().unwrap(),
            Command::SetEnabled { enabled: false, .. }
        ));
        assert_eq!(
            unsafe {
                windows_sys::Win32::System::Threading::WaitForSingleObject(sidebar.wake.handle(), 0)
            },
            windows_sys::Win32::Foundation::WAIT_OBJECT_0
        );
        sidebar.update(Message::SetEnabled("edge-two".into(), true));
        assert!(
            matches!(received.try_recv().unwrap(), Command::SetEnabled { id, enabled: true } if id == "edge-two")
        );
        assert_eq!(sidebar.selected, Some(Selection::Device("edge-two".into())));
        sidebar.update(Message::Status(Status {
            devices: vec![device("ds5", ds5)],
            ..Status::default()
        }));
        assert_eq!(sidebar.selected_model().unwrap().id, ds5.id);
        sidebar.update(Message::Status(Status::default()));
        assert!(sidebar.selected_model().is_none());
    }

    #[test]
    fn debug_previews_follow_connections_without_sending_device_commands() {
        let (commands, received) = mpsc::channel();
        let (_, events) = mpsc::channel();
        let mut sidebar = Sidebar::new(
            commands,
            events,
            true,
            crate::plugins::runtime::Wake::new().unwrap(),
        );
        assert_eq!(sidebar.selected_model().unwrap().id, DEVICES[0].id);
        assert_eq!(sidebar.previews().count(), DEVICES.len());

        let ds5 = crate::devices::gamepad::find("dualsense_5").unwrap();
        sidebar.update(Message::Select(Selection::Preview(ds5.id)));
        sidebar.update(Message::SetEnabled(ds5.id.into(), true));
        assert!(received.try_recv().is_err());
        assert_eq!(sidebar.selected_model().unwrap().id, ds5.id);

        sidebar.update(Message::Status(Status {
            devices: vec![DeviceStatus {
                id: "ds5-instance".into(),
                arrival: 0,
                model: ds5,
                transport: Transport::Bluetooth,
                phase: Phase::Released,
                metrics: None,
            }],
            ..Status::default()
        }));
        assert_eq!(
            sidebar.selected,
            Some(Selection::Device("ds5-instance".into()))
        );
        assert!(!sidebar.previews().any(|model| model.id == ds5.id));
        assert!(received.try_recv().is_err());

        sidebar.update(Message::SetEnabled("ds5-instance".into(), true));
        assert!(matches!(
            received.try_recv().unwrap(),
            Command::SetEnabled { id, enabled: true } if id == "ds5-instance"
        ));
        sidebar.update(Message::Status(Status::default()));
        assert_eq!(sidebar.selected, Some(Selection::Preview(ds5.id)));
        assert_eq!(sidebar.previews().count(), DEVICES.len());
        assert!(received.try_recv().is_err());
    }
}
