//! 左侧导航、SDL 设备状态与选择。

use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::sync::mpsc;
use std::time::Duration;

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics;
use iced_controls::interaction::mouse_area;
use iced_controls::interaction::tooltip;
use iced_controls::layout as control_layout;
use iced_controls::layout::Expansion;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::Pixels;
use iced_controls::layout::alignment;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::render::svg_renderer as svg;
use iced_controls::segmented;
use iced_controls::style::Color;
use iced_controls::style::Font;
use iced_controls::style::font;
use iced_controls::text as control_text;
use iced_controls::text::rich_text;
use iced_controls::text::span;
use iced_controls::text::text;
use iced_controls::toggle;
use padnorm_core::integrations::output::Connection;
use padnorm_core::mapping::gamepad::Battery;
use padnorm_core::mapping::gamepad::Command;
use padnorm_core::mapping::gamepad::DeviceStatus;
use padnorm_core::mapping::gamepad::DeviceUpdate;
use padnorm_core::mapping::gamepad::Phase;
use padnorm_core::mapping::gamepad::models::DEVICES;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_i18n::message;
use padnorm_platform::discovery::same_path;
use padnorm_platform::gamepad::find_by_path;

use crate::assets::logo;
use crate::assets::navigation;
use crate::assets::status;
use crate::ui::app::theme;
use crate::ui::app::theme::Palette;
use crate::ui::app::theme::SIDEBAR_NAV_PADDING;
use crate::ui::pages::Page;

const BATTERY_ICON_SIZE: u32 = 17;
static APP_VERSION: LazyLock<String> =
    LazyLock::new(|| padnorm_i18n::display::version(env!("CARGO_PKG_VERSION")));

#[derive(Clone)]
pub(super) struct Sidebar {
    commands: mpsc::Sender<Command>,
    wake: padnorm_platform::wait::Wake,
    devices: Vec<DeviceStatus>,
    remembered_devices: BTreeMap<String, String>,
    selected: Option<Selection>,
    debug: bool,
    device_section: Expansion,
    workspace_section: Expansion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Selection {
    Device(String),
    Preview(&'static str),
}

impl Selection {
    fn device(device: &DeviceStatus) -> Self {
        Self::Device(device.info.id.clone())
    }
}

#[derive(Debug, Clone)]
pub(super) enum Message {
    SetEnabled(String, bool),
    Select(Selection),
    ToggleDevices,
    ToggleWorkspace,
}

impl Sidebar {
    pub(super) fn new(
        commands: mpsc::Sender<Command>,
        debug: bool,
        wake: padnorm_platform::wait::Wake,
    ) -> Self {
        Self {
            commands,
            wake,
            devices: Vec::new(),
            remembered_devices: BTreeMap::new(),
            selected: DEVICES
                .first()
                .filter(|_| debug)
                .map(|model| Selection::Preview(model.id)),
            debug,
            device_section: Expansion::default(),
            workspace_section: Expansion::default(),
        }
    }

    /// 关闭调试预览时回退到首个已连接设备，返回选区是否发生变化。
    pub(super) fn set_debug(&mut self, debug: bool) -> bool {
        self.debug = debug;
        if !debug && matches!(self.selected, Some(Selection::Preview(_))) {
            self.selected = self.devices.first().map(Selection::device);
            return true;
        }
        false
    }

    fn device_index(&self, id: &str) -> Option<usize> {
        self.devices
            .iter()
            .position(|device| same_path(&device.info.id, id))
    }

    /// 只有选中的设备或预览发生变化时，才需要同步工作区。
    pub(super) fn update(&mut self, message: Message) -> bool {
        let selection = match message {
            Message::SetEnabled(id, enabled) => {
                let Some(index) = self.device_index(&id) else {
                    return false;
                };
                let device = &mut self.devices[index];
                if enabled && !device.info.can_takeover {
                    return false;
                }
                device.metrics = None;
                let id = device.info.id.clone();
                device.phase = match self.commands.send(Command::SetEnabled { id, enabled }) {
                    Ok(()) if enabled => Phase::Starting,
                    Ok(()) => Phase::Stopping,
                    Err(_) => Phase::Failed(padnorm_message::message::device_thread_stopped()),
                };
                self.wake.signal();
                Selection::device(device)
            }
            Message::Select(Selection::Device(id)) => {
                let Some(index) = self.device_index(&id) else {
                    return false;
                };
                Selection::device(&self.devices[index])
            }
            Message::Select(Selection::Preview(id)) => {
                if !self.previews().any(|model| model.id == id) {
                    return false;
                }
                Selection::Preview(id)
            }
            Message::ToggleDevices => {
                self.device_section.toggle();
                return false;
            }
            Message::ToggleWorkspace => {
                self.workspace_section.toggle();
                return false;
            }
        };
        if self.selected.as_ref() == Some(&selection) {
            return false;
        }
        self.selected = Some(selection);
        true
    }

    pub(super) fn update_devices(&mut self, updates: impl Iterator<Item = DeviceUpdate>) -> bool {
        let mut preview = None;
        let mut inventory_changed = false;
        for update in updates {
            match update {
                DeviceUpdate::Inventory(devices) => {
                    if !inventory_changed && self.debug {
                        preview = self.selected_model();
                    }
                    self.devices = devices;
                    inventory_changed = true;
                }
                DeviceUpdate::Session { id, phase, metrics } => {
                    if let Some(index) = self.device_index(&id) {
                        let device = &mut self.devices[index];
                        device.phase = phase;
                        device.metrics = metrics;
                    }
                }
                DeviceUpdate::Battery { id, battery } => {
                    if let Some(index) = self.device_index(&id) {
                        self.devices[index].battery = battery;
                    }
                }
            }
        }
        if !inventory_changed {
            return false;
        }
        // 先排列卡片，选区失效时才能回退到实际显示的第一台设备。
        self.devices.sort_by_cached_key(|device| {
            (
                DEVICES.iter().position(|&model| model == device.info.model),
                connected_device_name(&device.info.name).to_lowercase(),
            )
        });
        // 重枚举后保留同一实体，选区和卡片都使用最新清单的路径拼写。
        self.selected = self
            .selected_device()
            .or_else(|| {
                let model = preview?;
                self.devices
                    .iter()
                    .find(|device| device.info.model == model)
            })
            .map(Selection::device)
            .or_else(|| preview.map(|model| Selection::Preview(model.id)))
            .or_else(|| self.devices.first().map(Selection::device));
        true
    }

    pub(super) fn set_remembered_devices(&mut self, devices: BTreeMap<String, String>) {
        self.remembered_devices = devices;
    }

    pub(super) fn remembered_devices(&self) -> &BTreeMap<String, String> {
        &self.remembered_devices
    }

    fn selected_device(&self) -> Option<&DeviceStatus> {
        let Some(Selection::Device(id)) = self.selected.as_ref() else {
            return None;
        };
        Some(&self.devices[self.device_index(id)?])
    }

    pub(super) fn selected_model(&self) -> Option<&'static DeviceDefinition> {
        match self.selected.as_ref() {
            Some(Selection::Preview(id)) => padnorm_core::mapping::gamepad::models::find(id),
            _ => self.selected_device().map(|device| device.info.model),
        }
    }

    /// 实体设备以本次枚举的能力为准，调试预览使用型号的默认能力。
    pub(super) fn selected_input(&self) -> Option<(&'static DeviceDefinition, InputCapabilities)> {
        if let Some(device) = self.selected_device() {
            return Some((device.info.model, device.info.capabilities));
        }
        self.selected_model()
            .map(|model| (model, model.input_capabilities()))
    }

    pub(super) fn selected_name(&self) -> Option<&str> {
        self.selected_device()
            .map(|device| connected_device_name(&device.info.name))
            .or_else(|| self.selected_model().map(input_name))
    }

    fn previews(&self) -> impl Iterator<Item = &'static DeviceDefinition> {
        DEVICES.iter().copied().filter(|model| {
            self.debug
                && !self
                    .devices
                    .iter()
                    .any(|device| device.info.model == *model)
        })
    }

    pub(super) fn view<'a, M: Clone + 'a>(
        &'a self,
        palette: Palette,
        active: Page,
        profiles: Element<'a, M>,
        on_message: impl Fn(Message) -> M + 'a,
        navigate: impl Fn(Page) -> M,
        open_repository: M,
    ) -> Element<'a, M> {
        let navigation = || {
            segmented::navigation(
                palette,
                [
                    (Page::Mapping, message::mapping_title()),
                    (Page::Plugin, message::plugin_title()),
                    (Page::OtherConfig, message::other_configuration_title()),
                ]
                .map(|(page, title)| {
                    let selected = active == page;
                    (
                        selected,
                        row![
                            navigation_icon(page),
                            text(title)
                                .size(theme::TEXT_SIZE)
                                .font(palette.font())
                                .line_height(Pixels(theme::TEXT_LINE_HEIGHT)),
                        ]
                        .spacing(8)
                        .align_y(alignment::Vertical::Center)
                        .into(),
                        navigate(page),
                    )
                }),
                SIDEBAR_NAV_PADDING,
                theme::ITEM_SPACING,
            )
        };

        let devices: Element<'_, Message> = control_layout::collapsible(
            palette,
            message::message_device(),
            &self.device_section,
            Message::ToggleDevices,
            None,
            || {
                if self.devices.is_empty() && !self.debug {
                    self.device_card(
                        palette,
                        message::device_gamepad(),
                        Some(control_text::caption(palette, message::device_disconnected()).into()),
                        None,
                        None,
                    )
                } else {
                    column(
                        self.devices
                            .iter()
                            .map(|device| self.connected_device_card(palette, device))
                            .chain(
                                self.previews()
                                    .map(|model| self.preview_card(palette, model)),
                            ),
                    )
                    .spacing(theme::ITEM_SPACING)
                    .into()
                }
            },
        )
        .into();
        let workspace = control_layout::collapsible(
            palette,
            message::ui_workspace(),
            &self.workspace_section,
            on_message(Message::ToggleWorkspace),
            None,
            navigation,
        );
        let dimensions = iced_controls::style::Style::from(palette).dimensions;
        let groups = column![devices.map(on_message), workspace].spacing(dimensions.list_spacing);

        let brand_color = palette.text_bright;
        let source = tooltip(
            button::view(
                palette,
                graphics::operation_icon(navigation::GITHUB, 20, brand_color),
                button::Tone::Text,
            )
            .padding(0)
            .on_press(open_repository),
            control_text::caption(palette, message::ui_github_source()),
            tooltip::Position::Bottom,
        )
        .padding(8)
        .gap(6)
        .style(move |_| container::Style {
            background: Some(palette.control.into()),
            border: iced_controls::style::Border::default().rounded(palette.radii.control),
            ..Default::default()
        });
        let brand = row![
            graphics::operation_icon(logo::PADNORM, 20, brand_color),
            text(padnorm_i18n::display::APP_NAME)
                .size(19)
                .font(Font {
                    weight: font::Weight::Semibold,
                    ..palette.font()
                })
                .color(brand_color)
                .width(Fill),
            source,
        ]
        .height(48)
        .padding([8.0, dimensions.list_padding + SIDEBAR_NAV_PADDING])
        .spacing(12)
        .align_y(alignment::Vertical::Center);
        let settings = button::view(
            palette,
            row![
                navigation_icon(Page::Setting),
                text(message::settings_title())
                    .size(theme::TEXT_SIZE)
                    .font(palette.font())
                    .line_height(Pixels(theme::TEXT_LINE_HEIGHT)),
                control_text::caption(palette, APP_VERSION.as_str()),
            ]
            .spacing(8)
            .align_y(alignment::Vertical::Center),
            button::Tone::Text,
        )
        .width(Fill)
        .height(dimensions.control_height)
        .padding(SIDEBAR_NAV_PADDING)
        .on_press(navigate(Page::Setting));
        let content = control_layout::panel_scroll(
            palette,
            column![groups, profiles].spacing(dimensions.list_spacing),
            Padding::ZERO
                .horizontal(dimensions.list_padding)
                .bottom(dimensions.list_spacing),
            palette.background,
        );
        let footer = container(settings).padding(Padding::new(dimensions.list_padding).bottom(8));
        column![brand, content, footer]
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn connected_device_card<'a>(
        &self,
        palette: Palette,
        device: &'a DeviceStatus,
    ) -> Element<'a, Message> {
        let connection = match device.info.connection {
            Connection::Wired => Some(message::device_sdl_wired()),
            Connection::Wireless => Some(message::device_sdl_wireless()),
            Connection::Unknown => None,
        };
        let name = connected_device_name(&device.info.name);
        let enabled = matches!(device.phase, Phase::Active | Phase::Stopping)
            || (matches!(device.phase, Phase::Failed(_))
                && find_by_path(&self.remembered_devices, &device.info.id).is_some());
        let busy = matches!(device.phase, Phase::Starting | Phase::Stopping);
        let switch = toggle::view(
            palette,
            enabled,
            (!busy && (device.info.can_takeover || enabled))
                .then(|| Message::SetEnabled(device.info.id.clone(), !enabled)),
        );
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
            battery_indicator(palette, device.battery),
        ]
        .height(BATTERY_ICON_SIZE as f32)
        .spacing(6)
        .align_y(alignment::Vertical::Center);
        let metrics = device
            .metrics
            .filter(|metrics| metrics.frequency_hz.is_some() || metrics.mapping_time.is_some());
        if let Some(detail) = detail {
            info = info.push(
                container(control_text::caption(palette, detail).wrapping(text::Wrapping::None))
                    .align_right(Fill)
                    .center_y(Fill)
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
                    .font(palette.font())
                    .size(theme::CAPTION_SIZE)
                    .line_height(Pixels(theme::CAPTION_LINE_HEIGHT))
                    .color(palette.secondary),
            );
        }
        self.device_card(
            palette,
            name,
            Some(info.into()),
            Some(switch),
            Some(Selection::device(device)),
        )
    }

    fn preview_card(
        &self,
        palette: Palette,
        model: &'static DeviceDefinition,
    ) -> Element<'_, Message> {
        self.device_card(
            palette,
            input_name(model),
            Some(control_text::caption(palette, message::device_debug_preview()).into()),
            None,
            Some(Selection::Preview(model.id)),
        )
    }

    fn device_card<'a>(
        &self,
        palette: Palette,
        name: &'a str,
        info: Option<Element<'a, Message>>,
        switch: Option<Element<'a, Message>>,
        selection: Option<Selection>,
    ) -> Element<'a, Message> {
        let highlighted = selection
            .as_ref()
            .is_none_or(|selection| self.selected.as_ref() == Some(selection));
        let heading = row![
            container(
                text(name)
                    .size(theme::TEXT_SIZE)
                    .line_height(Pixels(theme::TEXT_LINE_HEIGHT))
                    .font(Font {
                        weight: font::Weight::Medium,
                        ..palette.font()
                    })
                    .color(palette.text_bright)
                    .wrapping(text::Wrapping::None)
                    .width(Fill),
            )
            .width(Fill)
            .center_y(Fill)
            .clip(true),
            switch,
        ]
        .align_y(alignment::Vertical::Center);
        let card = control_layout::list_entry(
            palette,
            highlighted,
            column![heading.height(20), info].spacing(8),
        );
        if let Some(selection) = selection {
            mouse_area(card).on_press(Message::Select(selection)).into()
        } else {
            card
        }
    }
}

fn input_name(model: &DeviceDefinition) -> &'static str {
    if model.id == padnorm_core::mapping::gamepad::models::STANDARD_GAMEPAD.id {
        message::device_standard_gamepad()
    } else {
        model.name
    }
}

fn connected_device_name(name: &str) -> &str {
    let name = name.trim();
    [
        " Controller for Windows",
        " Wireless Controller",
        " Wired Controller",
        " Controller",
        " Control",
    ]
    .into_iter()
    .find_map(|suffix| {
        let (product, ending) = name.split_at_checked(name.len().checked_sub(suffix.len())?)?;
        ending
            .eq_ignore_ascii_case(suffix)
            .then_some(product.trim_end())
    })
    .filter(|name| !matches!(*name, "" | "Wireless" | "Wired"))
    .unwrap_or(name)
}

fn battery_indicator(palette: Palette, battery: Battery) -> Element<'static, Message> {
    let percent = match battery {
        Battery::NoBattery | Battery::Unknown | Battery::UnknownLevel => {
            return graphics::operation_icon(
                status::BATTERY_UNKNOWN,
                BATTERY_ICON_SIZE,
                palette.secondary,
            )
            .into();
        }
        Battery::Percent(percent) | Battery::Estimated(percent) => percent,
    };
    let fill = battery_color(percent, [palette.danger, palette.warning, palette.success]);
    if matches!(battery, Battery::Estimated(_)) {
        return battery_icon(palette, percent, fill).into();
    }
    let text_color = battery_color(
        percent,
        [
            palette.danger_text,
            palette.warning_text,
            palette.success_text,
        ],
    );
    let label = rich_text::<(), _, _, _>([
        span(percent.to_string()).color(text_color),
        span(padnorm_i18n::display::PERCENT_SIGN),
    ])
    .font(palette.font())
    .size(theme::CAPTION_SIZE)
    .line_height(Pixels(theme::CAPTION_LINE_HEIGHT))
    .color(palette.secondary);
    row![battery_icon(palette, percent, fill), label]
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
            BATTERY_ICON_SIZE,
            palette.secondary,
        );
    }
    let source = charged_battery_svg(palette, percent, color);
    graphics::Graphic::square(
        svg::Handle::from_memory(source.into_bytes()),
        BATTERY_ICON_SIZE,
    )
}

fn charged_battery_svg(palette: Palette, percent: u8, color: Color) -> String {
    let [red, green, blue, _] = color.into_rgba8();
    let color = format!("#{red:02x}{green:02x}{blue:02x}");
    let [red, green, blue, _] = palette.secondary.into_rgba8();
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

fn navigation_icon(page: Page) -> graphics::Graphic {
    let data = match page {
        Page::Mapping => navigation::GAMEPAD.as_bytes(),
        Page::OtherConfig => navigation::SLIDERS_HORIZONTAL,
        Page::Plugin => navigation::PLUGIN.as_bytes(),
        Page::Setting => navigation::SETTINGS,
    };
    graphics::operation_icon(data, theme::ICON_SIZE, None)
}

#[cfg(test)]
#[path = "../../../tests/src/ui/window/sidebar_test.rs"]
mod tests;
