//! 控件默认外观与实例覆盖使用同一份配置。

pub use iced::Border;
pub use iced::Color;
use iced::Element;
pub use iced::Font;
pub use iced::Theme;
pub use iced::border::Radius;
pub use iced::color;
pub use iced::font;
pub use iced::theme;

/// 图标由调用方提供，渲染成控件要求的尺寸和不透明度。
pub trait Icon {
    fn view<'a, Message: 'a>(self, size: u32, opacity: f32) -> Element<'a, Message>;
}

/// 单个实例可以使用结构体更新语法覆盖颜色、尺寸或任一部件的圆角。
#[derive(Clone, Copy)]
pub struct Style {
    pub accent_background: Color,
    pub accent_emphasis: Color,
    pub axis: Color,
    pub background: Color,
    pub blue: Color,
    pub blue_text: Color,
    pub control: Color,
    pub control_hover: Color,
    pub control_outline: Color,
    pub curve: Color,
    pub danger: Color,
    pub drag_handle: Color,
    pub navigation_background: Color,
    pub outline: Color,
    pub panel: Color,
    pub success: Color,
    pub success_foreground: Color,
    pub success_outline: Color,
    pub success_text: Color,
    pub text: Color,
    pub text_bright: Color,
    pub text_primary: Color,
    pub warning: Color,
    pub warning_text: Color,
    pub font: Font,
    pub text_size: f32,
    pub text_line_height: f32,
    pub caption_size: f32,
    pub caption_line_height: f32,
    pub control_height: f32,
    pub scrollbar_width: f32,
    pub panel_scroll_inset: f32,
    pub active_thumb: Color,
    pub dropdown_arrow: Option<fn(f32, Color) -> Element<'static, ()>>,
    pub button_radius: Radius,
    pub indicator_radius: Radius,
    pub input_radius: Radius,
    pub number_radius: Radius,
    pub panel_radius: Radius,
    pub popup_radius: Radius,
    pub summary_radius: Radius,
    pub notice_radius: Radius,
    pub segment_group_radius: Radius,
    pub segment_radius: Radius,
    pub select_trigger_radius: Radius,
    pub select_panel_radius: Radius,
    pub select_option_radius: Radius,
    pub toggle_track_radius: Radius,
    pub toggle_thumb_radius: Radius,
    pub slider_radius: Radius,
    pub read_only_slider_radius: Radius,
    pub curve_radius: Radius,
    pub curve_marker_radius: Radius,
}

impl Default for Style {
    fn default() -> Self {
        let palette = Theme::Dark.extended_palette();
        Self {
            accent_background: palette.primary.weak.color,
            accent_emphasis: palette.primary.base.color,
            axis: palette.background.base.text,
            background: palette.background.base.color,
            blue: palette.primary.base.color,
            blue_text: palette.primary.weak.text,
            control: palette.background.weak.color,
            control_hover: palette.background.strong.color,
            control_outline: palette.background.strong.color,
            curve: palette.primary.base.color,
            danger: palette.danger.base.color,
            drag_handle: palette.background.strong.color,
            navigation_background: palette.primary.weak.color,
            outline: palette.background.strong.text,
            panel: palette.background.weak.color,
            success: palette.success.base.color,
            success_foreground: palette.success.base.text,
            success_outline: palette.success.strong.color,
            success_text: palette.success.weak.text,
            text: palette.background.weak.text,
            text_bright: palette.background.strong.text,
            text_primary: palette.background.base.text,
            warning: palette.warning.base.color,
            warning_text: palette.warning.weak.text,
            font: Font::DEFAULT,
            text_size: 14.0,
            text_line_height: 20.0,
            caption_size: 12.0,
            caption_line_height: 17.0,
            control_height: 40.0,
            scrollbar_width: 4.0,
            panel_scroll_inset: 8.0,
            active_thumb: Color::WHITE,
            dropdown_arrow: None,
            button_radius: 6.0.into(),
            indicator_radius: 3.0.into(),
            input_radius: 6.0.into(),
            number_radius: 6.0.into(),
            panel_radius: 10.0.into(),
            popup_radius: 10.0.into(),
            summary_radius: 6.0.into(),
            notice_radius: 2.5.into(),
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
