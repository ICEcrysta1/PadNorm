//! 左侧导航、SDL 设备状态与选择。

use std::collections::BTreeMap;
use std::hash::Hash;
use std::hash::Hasher;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::Duration;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics;
use iced_controls::interaction::mouse_area;
use iced_controls::layout as control_layout;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Pixels;
use iced_controls::layout::alignment;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::render::svg_renderer as svg;
use iced_controls::runtime::Subscription;
use iced_controls::style::Border;
use iced_controls::style::Color;
use iced_controls::style::DEFAULT_PANEL_SCROLL_INSET;
use iced_controls::style::Font;
use iced_controls::style::font;
use iced_controls::text as control_text;
use iced_controls::text::rich_text;
use iced_controls::text::span;
use iced_controls::text::text;
use iced_controls::toggle;
use padnorm_i18n::message;
use tokio::sync::mpsc::UnboundedReceiver;

use super::main::Page;
use crate::assets::navigation;
use crate::assets::status;
use crate::mapping::gamepad::Battery;
use crate::mapping::gamepad::Command;
use crate::mapping::gamepad::DeviceStatus;
use crate::mapping::gamepad::DeviceUpdate;
use crate::mapping::gamepad::Phase;
use crate::mapping::gamepad::StatusUpdate;
use crate::mapping::gamepad::device::models::DEVICES;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::gamepad::discovery::Connection;
use crate::ui::theme;
use crate::ui::theme::FONT;
use crate::ui::theme::Palette;

const SIDEBAR_ICON_SIZE: u32 = 17;
static APP_VERSION: LazyLock<String> =
    LazyLock::new(|| padnorm_i18n::display::version(env!("CARGO_PKG_VERSION")));

#[derive(Clone)]
pub(in crate::ui) struct Sidebar {
    commands: mpsc::Sender<Command>,
    wake: padnorm_platform::wait::Wake,
    events: Events,
    devices: Vec<DeviceStatus>,
    remembered_devices: BTreeMap<String, String>,
    selected: Option<Selection>,
    debug: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ui) enum Selection {
    Device(String),
    Preview(&'static str),
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    SetEnabled(String, bool),
    Select(Selection),
    Status(Vec<StatusUpdate>),
    Navigate(Page),
}

// 订阅只在收到状态变更时发消息，空闲时不触发界面重绘。
#[derive(Clone)]
struct Events(Arc<Mutex<UnboundedReceiver<StatusUpdate>>>);

impl Hash for Events {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

impl Sidebar {
    pub(in crate::ui) fn new(
        commands: mpsc::Sender<Command>,
        events: UnboundedReceiver<StatusUpdate>,
        debug: bool,
        wake: padnorm_platform::wait::Wake,
    ) -> Self {
        Self {
            commands,
            wake,
            events: Events(Arc::new(Mutex::new(events))),
            devices: Vec::new(),
            remembered_devices: BTreeMap::new(),
            selected: DEVICES
                .first()
                .filter(|_| debug)
                .map(|model| Selection::Preview(model.id)),
            debug,
        }
    }

    /// 热加载全局 debug：同步预览开关；关闭时清除已失效的预览选区，回退首个已连接设备。
    pub(in crate::ui) fn set_debug(&mut self, debug: bool) {
        self.debug = debug;
        if !debug && matches!(self.selected, Some(Selection::Preview(_))) {
            self.selected = self
                .devices
                .first()
                .map(|device| Selection::Device(device.info.id.clone()));
        }
    }

    pub(in crate::ui) fn update(&mut self, message: Message) {
        match message {
            Message::SetEnabled(id, enabled) => {
                let Some(device) = self.devices.iter_mut().find(|device| device.info.id == id)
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
                    Err(_) => Phase::Failed(padnorm_message::message::device_thread_stopped()),
                };
                self.wake.signal();
            }
            Message::Status(_) => {}
            Message::Select(selection) => {
                let available = match &selection {
                    Selection::Device(id) => {
                        self.devices.iter().any(|device| &device.info.id == id)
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

    pub(in crate::ui) fn update_devices(
        &mut self,
        updates: impl Iterator<Item = DeviceUpdate>,
    ) -> bool {
        let selected_model = self.selected_model();
        let mut inventory_changed = false;
        for update in updates {
            match update {
                DeviceUpdate::Inventory(devices) => {
                    self.devices = devices;
                    inventory_changed = true;
                }
                DeviceUpdate::Session { id, phase, metrics } => {
                    if let Some(device) =
                        self.devices.iter_mut().find(|device| device.info.id == id)
                    {
                        device.phase = phase;
                        device.metrics = metrics;
                    }
                }
                DeviceUpdate::Battery { id, battery } => {
                    if let Some(device) =
                        self.devices.iter_mut().find(|device| device.info.id == id)
                    {
                        device.battery = battery;
                    }
                }
            }
        }
        if inventory_changed && self.selected_device().is_none() {
            let preview = selected_model.filter(|_| self.debug);
            self.selected = preview
                .and_then(|model| {
                    self.devices
                        .iter()
                        .find(|device| device.info.model == Some(model))
                })
                .map(|device| Selection::Device(device.info.id.clone()))
                .or_else(|| preview.map(|model| Selection::Preview(model.id)))
                .or_else(|| {
                    self.devices
                        .first()
                        .map(|device| Selection::Device(device.info.id.clone()))
                });
        }
        inventory_changed
    }

    pub(in crate::ui) fn set_remembered_devices(&mut self, devices: BTreeMap<String, String>) {
        self.remembered_devices = devices;
    }

    pub(in crate::ui) fn remembered_devices(&self) -> &BTreeMap<String, String> {
        &self.remembered_devices
    }

    pub(in crate::ui) fn selected_device(&self) -> Option<&DeviceStatus> {
        let Some(Selection::Device(id)) = self.selected.as_ref() else {
            return None;
        };
        self.devices.iter().find(|device| &device.info.id == id)
    }

    pub(in crate::ui) fn selected_model(&self) -> Option<&'static DeviceDefinition> {
        match self.selected.as_ref() {
            Some(Selection::Preview(id)) => crate::mapping::gamepad::device::models::find(id),
            _ => self.selected_device().and_then(|device| device.info.model),
        }
    }

    fn previews(&self) -> impl Iterator<Item = &'static DeviceDefinition> + '_ {
        DEVICES.iter().copied().filter(|model| {
            self.debug
                && !self
                    .devices
                    .iter()
                    .any(|device| device.info.model == Some(*model))
        })
    }

    pub(in crate::ui) fn subscription(&self) -> Subscription<Message> {
        iced_controls::runtime::time::every(Duration::from_millis(100))
            .with(self.events.clone())
            .filter_map(|(events, _)| {
                #[expect(
                    clippy::expect_used,
                    reason = "状态接收器发生的 panic 无法作为正常断开处理"
                )]
                let mut receiver = events.0.lock().expect("设备状态接收器未发生异常");
                let updates: Vec<_> = std::iter::from_fn(|| receiver.try_recv().ok()).collect();
                (!updates.is_empty()).then_some(Message::Status(updates))
            })
    }

    pub(in crate::ui) fn view<'a, M: Clone + 'a>(
        &'a self,
        palette: Palette,
        active: Page,
        profiles: Element<'a, M>,
        on_message: impl Fn(Message) -> M + 'a,
    ) -> Element<'a, M> {
        let brand = row![
            gamepad(palette, 25),
            text(padnorm_i18n::display::APP_BRAND)
                .size(15)
                .font(Font {
                    weight: font::Weight::Bold,
                    ..FONT
                })
                .line_height(Pixels(22.0))
                .color(palette.text_bright),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center);

        let navigation = column(
            [
                (Page::Mapping, message::mapping_title()),
                (Page::OtherConfig, message::other_configuration_title()),
                (Page::Plugin, message::plugin_title()),
            ]
            .into_iter()
            .map(|(page, title)| {
                button::view(
                    palette,
                    row![
                        navigation_icon(palette, page).color(if active == page {
                            palette.curve
                        } else {
                            palette.text
                        }),
                        text(title).size(14).font(FONT).line_height(Pixels(20.0)),
                    ]
                    .spacing(10)
                    .align_y(alignment::Vertical::Center),
                    if active == page {
                        button::Tone::Navigation
                    } else {
                        button::Tone::Text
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

        let devices: Element<'_, Message> = if self.devices.is_empty() && !self.debug {
            control_text::caption(palette, message::device_not_found()).into()
        } else {
            column(
                self.devices
                    .iter()
                    .map(|device| self.device_card(palette, device))
                    .chain(
                        self.previews()
                            .map(|model| self.preview_card(palette, model)),
                    ),
            )
            .spacing(8)
            .into()
        };
        // 发现/映射/插件错误均经 messages 原生弹窗投递，侧栏不再内联错误块。
        let content = column![brand].spacing(24);
        let navigation: Element<'_, Message> = content
            .extend([
                devices,
                control_text::caption(palette, message::ui_workspace()).into(),
                navigation.into(),
            ])
            .into();
        let scrollbar_inset = DEFAULT_PANEL_SCROLL_INSET;
        let settings = button::view(
            palette,
            row![
                navigation_icon(palette, Page::Setting).color(palette.text),
                text(message::settings_title())
                    .size(14)
                    .font(FONT)
                    .line_height(Pixels(20.0)),
                control_text::caption(palette, APP_VERSION.as_str()).color(palette.text_tertiary),
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center),
            button::Tone::Text,
        )
        .width(Fill)
        .height(20)
        .padding(0)
        .on_press(on_message(Message::Navigate(Page::Setting)));
        let content = control_layout::panel_scroll(
            palette,
            column![navigation.map(on_message), profiles].spacing(24),
            Padding::ZERO
                .top(20.0 - scrollbar_inset)
                .bottom(20.0 - scrollbar_inset)
                .left(20.0),
        )
        .width(Fill);
        // 设置入口固定在底部，不随设备、导航和配置列表滚动。
        let footer = container(settings).padding(Padding {
            top: 0.0,
            right: 20.0,
            bottom: 20.0 - scrollbar_inset,
            left: 20.0,
        });
        control_layout::panel(palette, column![content, footer], palette.panel)
            .padding(Padding::ZERO.top(scrollbar_inset).bottom(scrollbar_inset))
            .into()
    }

    fn device_card<'a>(&self, palette: Palette, device: &'a DeviceStatus) -> Element<'a, Message> {
        let connection = match device.info.connection {
            Connection::Wired => Some(message::device_sdl_wired()),
            Connection::Wireless => Some(message::device_sdl_wireless()),
            Connection::Unknown => None,
        };
        let name = device.info.model.map_or_else(
            || {
                if device.info.name.is_empty() {
                    message::device_sdl_unknown_model()
                } else {
                    device.info.name.as_str()
                }
            },
            |model| model.name,
        );
        let enabled = matches!(device.phase, Phase::Active | Phase::Stopping)
            || (matches!(device.phase, Phase::Failed(_))
                && self.remembered_devices.contains_key(&device.info.id));
        let busy = matches!(device.phase, Phase::Starting | Phase::Stopping);
        let heading = row![
            text(name)
                .size(14)
                .line_height(Pixels(20.0))
                .font(Font {
                    weight: font::Weight::Medium,
                    ..FONT
                })
                .color(palette.text_bright)
                .width(Fill),
            toggle::view(
                palette,
                enabled,
                (!busy && (device.info.can_takeover || enabled))
                    .then(|| Message::SetEnabled(device.info.id.clone(), !enabled)),
            ),
        ]
        .align_y(alignment::Vertical::Center);
        let detail = match &device.phase {
            Phase::Starting => Some(message::device_starting()),
            Phase::Stopping => Some(message::device_stopping()),
            // 失败仅显示状态；OS 错误详情经 messages 原生弹窗投递。
            Phase::Failed(_) => Some(message::device_failed()),
            Phase::Released if !device.info.can_takeover => {
                Some(message::device_takeover_unavailable())
            }
            Phase::Released | Phase::Active => None,
        };
        let mut info = row![
            connection.map(|label| control_text::caption(palette, label)),
            device
                .battery
                .map(|battery| battery_indicator(palette, battery)),
        ]
        .spacing(6)
        .align_y(alignment::Vertical::Center);
        let metrics = device
            .metrics
            .filter(|metrics| metrics.frequency_hz.is_some() || metrics.mapping_time.is_some());
        if let Some(detail) = detail {
            info = info.push(
                container(control_text::caption(palette, detail).wrapping(text::Wrapping::None))
                    .align_right(Fill)
                    .clip(true),
            );
        } else if let Some(metrics) = metrics {
            let mut spans = Vec::new();
            if let Some(frequency_hz) = metrics.frequency_hz {
                spans.extend([
                    span(frequency_hz.to_string()).color(palette.success_text),
                    span(padnorm_i18n::display::HERTZ),
                ]);
            }
            if let Some(duration) = metrics.mapping_time {
                let color = if duration > Duration::from_micros(100) {
                    palette.warning_text
                } else {
                    palette.success_text
                };
                spans.extend([
                    span(padnorm_i18n::display::mapping_time(duration)).color(color),
                    span(padnorm_i18n::display::MICROSECONDS),
                ]);
            }
            info = info.push(space().width(Fill)).push(
                rich_text::<(), _, _, _>(spans)
                    .font(FONT)
                    .size(theme::CAPTION_SIZE)
                    .line_height(Pixels(theme::CAPTION_LINE_HEIGHT))
                    .color(palette.text),
            );
        }
        let mut content = column![heading].spacing(6);
        if connection.is_some() || device.battery.is_some() || detail.is_some() || metrics.is_some()
        {
            content = content.push(info);
        }
        self.selectable_card(
            palette,
            content.into(),
            Selection::Device(device.info.id.clone()),
        )
    }

    fn preview_card(
        &self,
        palette: Palette,
        model: &'static DeviceDefinition,
    ) -> Element<'_, Message> {
        self.selectable_card(
            palette,
            column![
                text(model.name)
                    .size(14)
                    .line_height(Pixels(20.0))
                    .font(Font {
                        weight: font::Weight::Medium,
                        ..FONT
                    })
                    .color(palette.text_bright),
                control_text::caption(palette, message::device_debug_preview()),
            ]
            .spacing(6)
            .into(),
            Selection::Preview(model.id),
        )
    }

    fn selectable_card<'a>(
        &self,
        palette: Palette,
        content: Element<'a, Message>,
        selection: Selection,
    ) -> Element<'a, Message> {
        let selected = self.selected.as_ref() == Some(&selection);
        mouse_area(
            container(content)
                .width(Fill)
                .padding(10)
                .style(move |_| container::Style {
                    background: Some(palette.background.into()),
                    border: Border {
                        color: if selected {
                            palette.blue
                        } else {
                            palette.control_outline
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

fn battery_indicator(palette: Palette, battery: Battery) -> Element<'static, Message> {
    let (level, label) = match battery {
        Battery::Percent(percent) => (percent, Some(percent)),
        Battery::Estimated(level) => (level, None),
        Battery::UnknownLevel => (0, None),
    };
    let fill = battery_color(level, [palette.danger, palette.warning, palette.success]);
    row![
        battery_icon(palette, level, fill),
        label.map(|percent| {
            let text_color = battery_color(
                percent,
                [
                    palette.danger_text,
                    palette.warning_text,
                    palette.success_text,
                ],
            );
            rich_text::<(), _, _, _>([
                span(percent.to_string()).color(text_color),
                span(padnorm_i18n::display::PERCENT_SIGN),
            ])
            .font(FONT)
            .size(theme::CAPTION_SIZE)
            .line_height(Pixels(theme::CAPTION_LINE_HEIGHT))
            .color(palette.text)
        }),
    ]
    .spacing(4)
    .align_y(alignment::Vertical::Center)
    .into()
}

fn battery_color(percent: u8, [low, middle, high]: [Color; 3]) -> Color {
    let (start, end, amount) = match percent {
        0 => return low,
        50 => return middle,
        100 => return high,
        1..=49 => (low, middle, f32::from(percent) / 50.0),
        _ => (middle, high, f32::from(percent - 50) / 50.0),
    };
    let hsv = |color: Color| {
        let value = color.r.max(color.g).max(color.b);
        let chroma = value - color.r.min(color.g).min(color.b);
        if chroma == 0.0 {
            return (0.0, 0.0, value);
        }
        let hue = if value == color.r {
            (color.g - color.b) / chroma
        } else if value == color.g {
            (color.b - color.r) / chroma + 2.0
        } else {
            (color.r - color.g) / chroma + 4.0
        };
        (hue, chroma / value, value)
    };
    let (mut start_hue, start_saturation, start_value) = hsv(start);
    let (mut end_hue, end_saturation, end_value) = hsv(end);
    if start_saturation == 0.0 {
        start_hue = end_hue;
    }
    if end_saturation == 0.0 {
        end_hue = start_hue;
    }
    // 色相按六个区间表示，沿圆周最短路径插值，避免 RGB 直混时颜色发灰。
    let hue_offset = (end_hue - start_hue + 3.0).rem_euclid(6.0) - 3.0;
    let hue = (start_hue + hue_offset * amount).rem_euclid(6.0);
    let mix = |start, end| start + (end - start) * amount;
    let value = mix(start_value, end_value);
    let chroma = value * mix(start_saturation, end_saturation);
    let secondary = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
    let (red, green, blue) = match hue as u8 {
        0 => (chroma, secondary, 0.0),
        1 => (secondary, chroma, 0.0),
        2 => (0.0, chroma, secondary),
        3 => (0.0, secondary, chroma),
        4 => (secondary, 0.0, chroma),
        _ => (chroma, 0.0, secondary),
    };
    let offset = value - chroma;
    Color {
        r: red + offset,
        g: green + offset,
        b: blue + offset,
        a: mix(start.a, end.a),
    }
}

#[expect(clippy::disallowed_methods, reason = "电量与主题色共同决定动态 SVG")]
fn battery_icon(palette: Palette, percent: u8, color: Color) -> graphics::Graphic {
    if percent == 0 {
        return graphics::operation_icon(
            status::BATTERY.as_bytes(),
            SIDEBAR_ICON_SIZE,
            palette.text,
        );
    }
    let source = charged_battery_svg(palette, percent, color);
    graphics::Graphic::square(
        svg::Handle::from_memory(source.into_bytes()),
        SIDEBAR_ICON_SIZE,
    )
}

fn charged_battery_svg(palette: Palette, percent: u8, color: Color) -> String {
    let [red, green, blue, _] = color.into_rgba8();
    let color = format!("#{red:02x}{green:02x}{blue:02x}");
    let [red, green, blue, _] = palette.text.into_rgba8();
    let edge = if percent == 100 {
        1.0
    } else {
        // 电池主体宽 17，左右各有半个描边在主体内。
        (1.0 + 15.0 * (f32::from(percent) / 100.0)) / 17.0
    };
    // 两个同位色标截断填充。颜色与描边共用同一个圆角矩形。
    let fill = format!(
        r#"<defs><linearGradient id="charge">
        <stop offset="{edge}" stop-color="{color}"/>
        <stop offset="{edge}" stop-color="{color}" stop-opacity="0"/>
        </linearGradient></defs><rect fill="url(#charge)" "#
    );
    status::BATTERY
        .replace(
            "stroke=\"#fff\"",
            &format!("stroke=\"#{red:02x}{green:02x}{blue:02x}\""),
        )
        .replacen("<rect ", &fill, 1)
}

fn gamepad(palette: Palette, size: u32) -> graphics::Graphic {
    graphics::operation_icon(navigation::GAMEPAD, size, palette.curve)
}

fn navigation_icon(palette: Palette, page: Page) -> graphics::Graphic {
    let data = match page {
        Page::Mapping => return gamepad(palette, SIDEBAR_ICON_SIZE),
        Page::OtherConfig => navigation::SLIDERS_HORIZONTAL,
        Page::Plugin => navigation::PLUGIN.as_bytes(),
        Page::Setting => navigation::SETTINGS,
    };
    graphics::Graphic::square(graphics::embedded_svg(data), SIDEBAR_ICON_SIZE)
}

#[cfg(test)]
#[path = "../../../tests/src/ui/pages/left_test.rs"]
mod tests;
