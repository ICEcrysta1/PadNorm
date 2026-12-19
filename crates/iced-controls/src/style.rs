//! 控件默认外观与实例覆盖使用同一份配置。

use std::collections::BTreeSet;
use std::sync::OnceLock;
use std::sync::PoisonError;
use std::time::Duration;

pub use iced::Animation;
pub use iced::Border;
pub use iced::Color;
pub use iced::Font;
use iced::Padding;
use iced::Rectangle;
use iced::Size;
pub use iced::Theme;
use iced::advanced::graphics::text::cosmic_text::fontdb::Source;
use iced::advanced::graphics::text::font_system;
pub use iced::animation::Easing;
pub use iced::border::Radius;
pub use iced::font;
pub use iced::theme;

/// 返回渲染器可用的系统字体族。保留字体库中的名称，供 Iced 查询。
pub fn system_font_families() -> &'static [String] {
    static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let mut renderer_fonts = font_system()
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let families = renderer_fonts
            .raw()
            .db()
            .faces()
            .filter(|face| !matches!(&face.source, Source::Binary(_)))
            .filter_map(|face| face.families.first().map(|(name, _)| name))
            .filter(|name| !name.trim().is_empty())
            .collect::<BTreeSet<_>>();
        families.into_iter().cloned().collect()
    })
}

/// 控件的固有尺寸可逐项覆盖。内边距和间距默认均为零，由调用方按布局指定。
#[derive(Clone, Copy)]
pub struct Dimensions {
    // 共用描边与按钮。
    pub outline_width: f32,
    pub control_height: f32,
    pub button_padding: Padding,
    pub text_button_padding: Padding,
    pub mapping_button_size: f32,
    pub mapping_icon_size: u32,
    pub indicator_size: f32,
    pub indicator_inset: f32,
    pub input_padding: Padding,

    // 开关、分段按钮和下拉选择。
    pub toggle_track_size: Size,
    pub toggle_thumb_size: Size,
    pub toggle_padding: Padding,
    pub segmented_padding: f32,
    pub tab_padding: Padding,
    pub segmented_spacing: f32,
    pub select_spacing: f32,
    pub select_option_spacing: f32,
    pub select_arrow_size: f32,
    pub select_icon_size: u32,
    pub select_padding: Padding,
    pub select_panel_padding: Padding,
    /// 下拉菜单可展开的面板区域，使用横向滚动前的窗口逻辑坐标。未指定时使用整个窗口。
    pub select_menu_bounds: Option<Rectangle>,
    /// 滑块与选项边缘、右侧描边内缘和上下滚动端的最小间距。
    pub select_scrollbar_spacing: f32,

    // 滑块与数值输入。
    pub slider_height: f32,
    pub slider_rail_thickness: f32,
    pub slider_value_spacing: f32,
    pub slider_spacing: f32,
    pub number_input_padding: Padding,
    pub number_input_min_chars: usize,
    /// 字符宽度相对于正文字号的估算比例。
    pub number_input_glyph_width_ratio: f32,

    // 面板、字段与图表。
    pub popup_padding: f32,
    pub popup_gap: f32,
    pub scrollbar_width: f32,
    pub panel_scroll_inset: f32,
    pub panel_scroll_fade: f32,
    pub section_padding: Padding,
    pub section_arrow_size: u32,
    pub section_arrow_spacing: f32,
    pub section_spacing: f32,
    pub entry_marker_width: f32,
    pub entry_padding: Padding,
    pub list_padding: f32,
    pub list_spacing: f32,
    pub property_padding: f32,
    pub property_spacing: f32,
    pub field_spacing: f32,
    pub summary_text_spacing: f32,
    pub summary_spacing: f32,
    pub summary_padding: Padding,
    pub divider_thickness: f32,
    pub notice_dot_size: f32,
    pub notice_title_spacing: f32,
    pub notice_detail_spacing: f32,
    pub curve_padding: Padding,
    pub curve_spacing: f32,
    pub curve_line_width: f32,
    pub curve_marker_size: f32,
}

impl Default for Dimensions {
    fn default() -> Self {
        Self {
            outline_width: 1.0,
            control_height: 32.0,
            button_padding: Padding::ZERO,
            text_button_padding: Padding::ZERO,
            mapping_button_size: 40.0,
            mapping_icon_size: 32,
            indicator_size: 6.0,
            indicator_inset: 0.0,
            input_padding: Padding::ZERO,
            toggle_track_size: Size::new(34.0, 18.0),
            toggle_thumb_size: Size::new(12.0, 12.0),
            toggle_padding: Padding::ZERO,
            segmented_padding: 0.0,
            tab_padding: Padding::ZERO,
            segmented_spacing: 0.0,
            select_spacing: 0.0,
            select_option_spacing: 0.0,
            select_arrow_size: 16.0,
            select_icon_size: 16,
            select_padding: Padding::ZERO,
            select_panel_padding: Padding::ZERO,
            select_menu_bounds: None,
            select_scrollbar_spacing: 0.0,
            slider_height: 14.0,
            slider_rail_thickness: 4.0,
            slider_value_spacing: 0.0,
            slider_spacing: 0.0,
            number_input_padding: Padding::ZERO,
            number_input_min_chars: 4,
            number_input_glyph_width_ratio: 0.65,
            popup_padding: 0.0,
            popup_gap: 0.0,
            scrollbar_width: 4.0,
            panel_scroll_inset: 0.0,
            panel_scroll_fade: 20.0,
            section_padding: Padding::ZERO,
            section_arrow_size: 0,
            section_arrow_spacing: 0.0,
            section_spacing: 0.0,
            entry_marker_width: 0.0,
            entry_padding: Padding::ZERO,
            list_padding: 0.0,
            list_spacing: 0.0,
            property_padding: 0.0,
            property_spacing: 0.0,
            field_spacing: 0.0,
            summary_text_spacing: 0.0,
            summary_spacing: 0.0,
            summary_padding: Padding::ZERO,
            divider_thickness: 1.0,
            notice_dot_size: 5.0,
            notice_title_spacing: 0.0,
            notice_detail_spacing: 0.0,
            curve_padding: Padding::ZERO,
            curve_spacing: 0.0,
            curve_line_width: 1.5,
            curve_marker_size: 5.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub duration: Duration,
    pub easing: Easing,
}

/// 所有圆角默认均为零。调用方可按实例覆盖颜色、尺寸、动效及各部件圆角。
#[derive(Clone, Copy)]
pub struct Style {
    pub dimensions: Dimensions,
    pub selection_transition: Transition,
    pub toggle_transition: Transition,
    pub popup_transition: Transition,
    pub reorder_transition: Transition,
    pub accent_background: Color,
    pub accent_emphasis: Color,
    pub background: Color,
    pub blue: Color,
    pub blue_text: Color,
    pub control: Color,
    pub control_hover: Color,
    pub control_outline: Color,
    pub curve: Color,
    pub danger: Color,
    pub drag_handle: Color,
    pub outline: Color,
    pub panel: Color,
    pub success: Color,
    pub success_foreground: Color,
    pub success_outline: Color,
    pub success_text: Color,
    pub text: Color,
    pub text_bright: Color,
    pub text_primary: Color,
    pub text_tertiary: Color,
    pub warning: Color,
    pub warning_text: Color,
    pub font: Font,
    pub text_size: f32,
    pub text_line_height: f32,
    pub caption_size: f32,
    pub caption_line_height: f32,
    pub active_thumb: Color,
    pub section_arrow: Option<&'static [u8]>,
    pub dropdown_arrow: Option<&'static [u8]>,
    pub radius: Radius,
    pub segment_radius: Radius,
}

impl Default for Style {
    fn default() -> Self {
        let palette = Theme::Dark.extended_palette();
        Self {
            dimensions: Dimensions::default(),
            selection_transition: Transition {
                duration: Duration::from_millis(180),
                easing: Easing::EaseOutCubic,
            },
            toggle_transition: Transition {
                duration: Duration::from_millis(150),
                easing: Easing::EaseOutCubic,
            },
            popup_transition: Transition {
                duration: Duration::from_millis(150),
                easing: Easing::EaseOutCubic,
            },
            reorder_transition: Transition {
                duration: Duration::from_millis(160),
                easing: Easing::Linear,
            },
            accent_background: palette.primary.weak.color,
            accent_emphasis: palette.primary.base.color,
            background: palette.background.base.color,
            blue: palette.primary.base.color,
            blue_text: palette.primary.weak.text,
            control: palette.background.weak.color,
            control_hover: palette.background.strong.color,
            control_outline: palette.background.strong.color,
            curve: palette.primary.base.color,
            danger: palette.danger.base.color,
            drag_handle: palette.background.strong.color,
            outline: palette.background.strong.text,
            panel: palette.background.weak.color,
            success: palette.success.base.color,
            success_foreground: palette.success.base.text,
            success_outline: palette.success.strong.color,
            success_text: palette.success.weak.text,
            text: palette.background.weak.text,
            text_bright: palette.background.strong.text,
            text_primary: palette.background.base.text,
            text_tertiary: palette.background.weak.text,
            warning: palette.warning.base.color,
            warning_text: palette.warning.weak.text,
            font: Font::DEFAULT,
            text_size: 14.0,
            text_line_height: 14.0,
            caption_size: 12.0,
            caption_line_height: 12.0,
            active_thumb: Color::WHITE,
            section_arrow: None,
            dropdown_arrow: None,
            radius: Radius::default(),
            segment_radius: Radius::default(),
        }
    }
}
