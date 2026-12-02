//! PadNorm 控件尺寸、排版和配色；统一维护插件颜色覆盖与缓存版本。

use std::io;

use iced_controls::Element;
use iced_controls::graphics::Graphic;
use iced_controls::graphics::SvgStyle;
use iced_controls::graphics::embedded_svg;
use iced_controls::layout::Padding;
use iced_controls::layout::Size;
use iced_controls::style::Color;
use iced_controls::style::Dimensions;
use iced_controls::style::Font;
use iced_controls::style::Style;
use padnorm_plugin_api::ControlId;
use padnorm_plugin_api::ThemeColors;

use crate::i18n::message;

// 字体、字号与行高，尺寸单位为界面逻辑像素。
#[expect(clippy::disallowed_methods, reason = "界面字体的唯一默认字体定义")]
pub(super) const FONT: Font = Font::with_name("Noto Sans SC");
pub(super) const TEXT_SIZE: f32 = 14.0;
pub(super) const TEXT_LINE_HEIGHT: f32 = 20.0;
pub(super) const CAPTION_SIZE: f32 = 12.0;
pub(super) const CAPTION_LINE_HEIGHT: f32 = 17.0;

// PadNorm 控件和页面共用的尺寸，长度单位为逻辑像素。
pub(super) const DIMENSIONS: Dimensions = Dimensions {
    outline_width: 1.0,
    control_height: 40.0,
    button_padding: Padding {
        top: 9.0,
        bottom: 9.0,
        ..Padding::new(13.0)
    },
    text_button_padding: Padding::ZERO,
    mapping_button_size: 40.0,
    mapping_icon_size: 32,
    indicator_size: 6.0,
    indicator_inset: 3.0,
    input_padding: Padding {
        top: 9.0,
        bottom: 9.0,
        ..Padding::new(10.0)
    },
    toggle_track_size: Size::new(30.0, 18.0),
    toggle_thumb_size: Size::new(12.0, 12.0),
    toggle_padding: Padding::new(3.0),
    segmented_padding: 3.0,
    segmented_spacing: 3.0,
    segmented_tab_height: 30.0,
    select_spacing: 8.0,
    select_arrow_max_size: 8.0,
    select_icon_size: 32,
    icon_select_arrow_size: 12.0,
    icon_select_padding: Padding {
        top: 4.0,
        bottom: 4.0,
        ..Padding::new(12.0)
    },
    select_panel_padding: Padding::new(1.0),
    select_scrollbar_spacing: 4.0,
    slider_height: 14.0,
    slider_rail_thickness: 4.0,
    slider_header_spacing: 8.0,
    slider_spacing: 5.0,
    number_input_padding: Padding {
        top: 0.0,
        bottom: 0.0,
        ..Padding::new(4.0)
    },
    number_input_min_chars: 5,
    number_input_glyph_width_ratio: 0.65,
    popup_padding: 10.0,
    popup_gap: 6.0,
    scrollbar_width: 4.0,
    panel_scroll_inset: 8.0,
    list_padding: 20.0,
    list_spacing: 16.0,
    property_padding: 20.0,
    property_spacing: 14.0,
    field_spacing: 10.0,
    summary_text_spacing: 4.0,
    summary_spacing: 8.0,
    summary_padding: Padding::new(8.0),
    divider_thickness: 1.0,
    notice_dot_size: 5.0,
    notice_title_spacing: 6.0,
    notice_detail_spacing: 5.0,
    curve_padding: Padding::new(12.0),
    curve_spacing: 8.0,
    curve_marker_size: 5.0,
};

// 默认值、Lua 字段和运行时读取使用同一份字段表，避免新增配色时漏接调用入口。
macro_rules! palette {
    ($($(#[$doc:meta])* $name:ident = $value:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub(in crate::ui) struct Palette {
            revision: u64,
            $($(#[$doc])* pub(in crate::ui) $name: Color,)*
        }

        #[expect(clippy::disallowed_macros, clippy::disallowed_methods, reason = "由主题字段表生成默认调色板，Iced 颜色宏展开为 RGBA 构造")]
        const DEFAULT: Palette = Palette {
            revision: 0,
            $($name: iced_controls::style::color!($value),)*
        };

        impl Default for Palette {
            fn default() -> Self { DEFAULT }
        }

        impl Palette {
            #[expect(clippy::disallowed_methods, reason = "将插件校验后的 RGB 转为主题色")]
            fn from_plugin(colors: ThemeColors) -> io::Result<Self> {
                let mut palette = DEFAULT;
                $(if let Some(rgb) = colors.$name {
                    if rgb > 0xffffff {
                        return Err(io::Error::other(message::err_theme_color(&(stringify!($name)))));
                    }
                    palette.$name = Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
                })*
                Ok(palette)
            }
        }
    };
}

palette! {
    // 窗口、面板与分区。
    /// 窗口、工作区、输入框及下拉菜单的基础背景。
    background = 0x14151b;
    /// 侧栏面板、标签栏及部分按钮的背景。
    panel = 0x1a1b23;
    /// 面板外框及控件悬停时的描边。
    outline = 0x4b4f63;
    /// 分区拖拽线与滚动条滑块共用的颜色，可独立于面板描边调整。
    drag_handle = 0x4b4f63;

    // 文字与辅助说明。
    /// 常规说明文字、次要标签与普通图标。
    text = 0xa7aaba;
    /// 弱化的辅助文字、占位提示与补充信息。
    text_tertiary = 0x85899c;
    /// 正文、输入内容与普通按钮文字。
    text_primary = 0xd4d6e1;
    /// 标题与重点文字。
    text_bright = 0xeeeef5;

    // 公共控件。
    /// 普通按钮、映射目标卡片及配置控件的背景。
    control = 0x232530;
    /// 普通按钮、选项及开关等控件悬停时的背景。
    control_hover = 0x2d303e;
    /// 控件默认描边及滑条未填充部分。
    control_outline = 0x373b4c;

    // 映射图、手柄与光晕。
    /// 未选中的映射连接线；默认与控件描边同色，主题可独立覆盖。
    mapping_line = 0x373b4c;
    /// 手柄、键盘、鼠标及系统按钮提示 SVG 的白色与近白色部分，保留彩色部分。
    mapping_icon_foreground = 0xffffff;
    /// 主手柄 SVG 底图的轮廓、填充与符号，独立于标题文字。
    controller_foreground = 0xffffff;
    /// 主手柄基础外发光，独立于动态流光、开关和选中高亮。
    controller_glow = 0x626eab;
    /// 主手柄内发光，独立于基础外发光。
    controller_inner_glow = 0x626eab;
    /// 主手柄动态流光，独立于基础外发光。
    controller_flow = 0xb8a6f0;

    // 强调、选中状态与曲线。
    /// 强调按钮、选中项摘要及输入框文字选择区域的背景。
    accent_background = 0x292e48;
    /// 开关启用状态的背景。
    accent_emphasis = 0x626eab;
    /// 当前导航项及插件列表选中项的背景。
    navigation_background = 0x252a3e;
    /// 通用强调色，用于选中高亮、焦点描边、选中的映射连接线及滑条已填充部分。
    blue = 0x919bcc;
    /// 强调按钮、选中项及参数数值的文字。
    blue_text = 0xb4bde5;
    /// 响应曲线、活动状态提示及部分功能图标。
    curve = 0xa5abdb;
    /// 未激活的轴与曲线图标。
    axis = 0x777d95;

    // 操作结果与状态提示。
    /// 确认、保存等成功色按钮的背景。
    success = 0x287f53;
    /// 成功状态图标与描边，以及成功色按钮悬停时的背景。
    success_outline = 0x4bb77d;
    /// 安装、确认与保存等实心按钮的文字和图标。
    success_foreground = 0xffffff;
    /// 保存完成等成功提示文字与确认图标。
    success_text = 0x9adeb8;
    /// 警告图标与描边、未保存标记及曲线死区提示。
    warning = 0xe0ac4f;
    /// 警告提示文字。
    warning_text = 0xf2cf8a;
    /// 危险提示图标、描边与状态标记。
    danger = 0xe4777f;
    /// 错误提示与危险操作的文字。
    danger_text = 0xf2a4aa;
}

impl Palette {
    pub(in crate::ui) fn revision(self) -> u64 {
        self.revision
    }

    pub(in crate::ui) fn apply(&mut self, mut palette: Self) {
        palette.revision = self.revision;
        if *self != palette {
            palette.revision += 1;
            *self = palette;
        }
    }
}

pub(super) fn controller_style(palette: Palette) -> SvgStyle {
    SvgStyle {
        background: palette.background,
        foreground: palette.controller_foreground,
        outer_glow: palette.controller_glow,
        flow: palette.controller_flow,
        inner_glow: Color::TRANSPARENT,
        selection_glow: palette.controller_inner_glow,
        selection_outline: palette.blue,
    }
}

fn dropdown_arrow(width: f32, color: Color) -> Element<'static, ()> {
    let handle = embedded_svg(crate::assets::navigation::TRIANGLE_DOWN);
    Graphic::new(handle, Size::new(width, width / 2.0))
        .color(color)
        .into()
}

pub(in crate::ui) fn available(selection: Option<&ControlId>) -> bool {
    selection.is_none_or(|selection| {
        crate::plugins::registry_snapshot()
            .is_some_and(|registry| registry.theme_plugin(selection).is_some())
    })
}

pub(in crate::ui) fn load(
    selection: Option<&ControlId>,
    language: crate::settings::Language,
) -> io::Result<Palette> {
    match selection {
        None => Ok(DEFAULT),
        Some(selection) => Palette::from_plugin(crate::plugins::runtime::load_theme(
            crate::plugins::registry()?.as_ref(),
            selection,
            language,
        )?),
    }
}

#[cfg(test)]
#[path = "../../tests/src/ui/theme_test.rs"]
mod tests;

impl From<Palette> for Style {
    fn from(palette: Palette) -> Self {
        Self {
            dimensions: DIMENSIONS,
            accent_background: palette.accent_background,
            accent_emphasis: palette.accent_emphasis,
            axis: palette.axis,
            background: palette.background,
            blue: palette.blue,
            blue_text: palette.blue_text,
            control: palette.control,
            control_hover: palette.control_hover,
            control_outline: palette.control_outline,
            curve: palette.curve,
            danger: palette.danger,
            drag_handle: palette.drag_handle,
            navigation_background: palette.navigation_background,
            outline: palette.outline,
            panel: palette.panel,
            success: palette.success,
            success_foreground: palette.success_foreground,
            success_outline: palette.success_outline,
            success_text: palette.success_text,
            text: palette.text,
            text_bright: palette.text_bright,
            text_primary: palette.text_primary,
            warning: palette.warning,
            warning_text: palette.warning_text,
            font: FONT,
            text_size: TEXT_SIZE,
            text_line_height: TEXT_LINE_HEIGHT,
            caption_size: CAPTION_SIZE,
            caption_line_height: CAPTION_LINE_HEIGHT,
            active_thumb: Color::WHITE,
            dropdown_arrow: Some(dropdown_arrow),
            button_radius: 6.0.into(),
            indicator_radius: 3.0.into(),
            input_radius: 6.0.into(),
            number_radius: 6.0.into(),
            panel_radius: 10.0.into(),
            popup_radius: 10.0.into(),
            summary_radius: 6.0.into(),
            notice_radius: 2.5.into(),
            divider_radius: 0.0.into(),
            segment_group_radius: 6.0.into(),
            segment_radius: 4.0.into(),
            select_trigger_radius: 6.0.into(),
            select_panel_radius: 6.0.into(),
            select_option_radius: 0.0.into(),
            toggle_track_radius: 9.0.into(),
            toggle_thumb_radius: 6.0.into(),
            slider_radius: 2.0.into(),
            read_only_slider_radius: 2.0.into(),
            curve_radius: 6.0.into(),
            curve_marker_radius: 2.5.into(),
        }
    }
}
