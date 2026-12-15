//! 将共享主题转换为 Iced 样式，加载插件覆盖并维护缓存版本。

use std::io;
use std::ops::Deref;
use std::time::Duration;

use iced_controls::graphics::SvgStyle;
use iced_controls::layout::Rectangle;
use iced_controls::style::Color;
use iced_controls::style::Easing;
use iced_controls::style::Font;
use iced_controls::style::Style;
use iced_controls::style::Transition;
use iced_controls::style::system_font_families;
use padnorm_core::plugins::PluginItemRef;
use padnorm_message::message;
use padnorm_plugin_api::ThemeAppearance;
use padnorm_theme::Theme;

pub(in crate::ui) use padnorm_theme::CAPTION_LINE_HEIGHT;
pub(in crate::ui) use padnorm_theme::CAPTION_SIZE;
pub(in crate::ui) use padnorm_theme::TEXT_LINE_HEIGHT;
pub(in crate::ui) use padnorm_theme::TEXT_SIZE;
pub(in crate::ui) use padnorm_theme::TITLE_LINE_HEIGHT;
pub(in crate::ui) use padnorm_theme::TITLE_SIZE;

pub(in crate::ui) fn installed_font_family(name: &str) -> Option<&'static str> {
    let families = system_font_families();
    let index = families.binary_search_by(|family| family.as_str().cmp(name)).ok()?;
    Some(families[index].as_str())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui) struct Palette {
    revision: u64,
    theme: Theme<'static, Color>,
    pub(in crate::ui) select_menu_bounds: Option<Rectangle>,
}

impl Default for Palette {
    fn default() -> Self {
        Self::from_theme(Theme::default())
    }
}

impl Deref for Palette {
    type Target = Theme<'static, Color>;

    fn deref(&self) -> &Self::Target {
        &self.theme
    }
}

impl Palette {
    #[expect(clippy::disallowed_methods, reason = "将共享主题的 RGB 转换为 Iced 颜色")]
    fn from_theme(theme: Theme<'static>) -> Self {
        Self {
            revision: 0,
            theme: theme.map_colors(|[r, g, b]| Color::from_rgb8(r, g, b)),
            select_menu_bounds: None,
        }
    }

    fn from_plugin(appearance: ThemeAppearance) -> io::Result<Self> {
        Theme::try_from(appearance)
            .map(Self::from_theme)
            .map_err(|field| io::Error::other(message::err_theme_color(&field)))
    }

    pub(in crate::ui) fn revision(self) -> u64 {
        self.revision
    }

    pub(super) fn theme_transition(self) -> Transition {
        transition(self.motion.theme_duration_ms, self.motion.theme_easing)
    }

    pub(in crate::ui) fn scale_alpha(self, opacity: f32) -> Self {
        Self {
            theme: self.theme.map_colors(|color| color.scale_alpha(opacity)),
            ..self
        }
    }

    #[expect(clippy::disallowed_methods, reason = "将共享主题的字体族转换为 Iced 字体")]
    pub(in crate::ui) fn font(&self) -> Font {
        Font::with_name(self.theme.font_family)
    }

    pub(in crate::ui) fn set_font(&mut self, family: Option<&str>) {
        self.theme.set_font_family(family.and_then(installed_font_family));
    }

    pub(in crate::ui) fn apply(&mut self, mut palette: Self) {
        palette.theme.font_family = self.theme.font_family;
        if self.theme != palette.theme {
            self.revision += 1;
            self.theme = palette.theme;
        }
    }
}

pub(super) fn controller_style(palette: Palette) -> SvgStyle {
    SvgStyle {
        background: palette.background,
        foreground: palette.controller_foreground,
        outer_glow: palette.controller_glow,
        flow: palette.controller_flow,
        flow_period: Duration::from_millis(palette.motion.controller_flow_period_ms.into()),
        breath_period: Duration::from_millis(palette.motion.controller_breath_period_ms.into()),
        inner_glow: Color::TRANSPARENT,
        selection_fill: palette.controller_fill.scale_alpha(0.075),
        selection_glow: palette.controller_inner_glow,
        selection_outline: palette.blue,
    }
}

pub(in crate::ui) fn load(
    selection: Option<&PluginItemRef>,
    language: padnorm_core::settings::Language,
) -> io::Result<Palette> {
    match selection {
        None => Ok(Palette::default()),
        Some(selection) => Palette::from_plugin(padnorm_core::plugins::load_theme(
            padnorm_core::plugins::registry()?.as_ref(),
            selection,
            language,
        )?),
    }
}

#[cfg(test)]
#[path = "../../tests/src/ui/theme_test.rs"]
mod tests;

fn transition(duration_ms: u32, easing: padnorm_theme::Easing) -> Transition {
    Transition {
        duration: Duration::from_millis(duration_ms.into()),
        easing: match easing {
            padnorm_theme::Easing::Linear => Easing::Linear,
            padnorm_theme::Easing::EaseInOut => Easing::EaseInOut,
            padnorm_theme::Easing::EaseOutCubic => Easing::EaseOutCubic,
        },
    }
}

impl From<Palette> for Style {
    fn from(palette: Palette) -> Self {
        let mut defaults = Self::default();
        defaults.dimensions.select_menu_bounds = palette.select_menu_bounds;
        let radii = palette.radii;
        let motion = palette.motion;
        Self {
            selection_transition: transition(motion.selection_duration_ms, motion.selection_easing),
            toggle_transition: transition(motion.toggle_duration_ms, motion.toggle_easing),
            popup_transition: transition(motion.popup_duration_ms, motion.popup_easing),
            reorder_transition: transition(motion.reorder_duration_ms, motion.reorder_easing),
            accent_background: palette.accent_background,
            accent_emphasis: palette.accent_emphasis,
            active_thumb: palette.active_thumb,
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
            text_tertiary: palette.text_tertiary,
            warning: palette.warning,
            warning_text: palette.warning_text,
            font: palette.font(),
            text_size: TEXT_SIZE,
            text_line_height: TEXT_LINE_HEIGHT,
            caption_size: CAPTION_SIZE,
            caption_line_height: CAPTION_LINE_HEIGHT,
            dropdown_arrow: Some(crate::assets::navigation::TRIANGLE_DOWN),
            button_radius: radii.control.into(),
            input_radius: radii.control.into(),
            number_radius: radii.control.into(),
            segment_group_radius: radii.control.into(),
            select_trigger_radius: radii.control.into(),
            summary_radius: radii.card.into(),
            curve_radius: radii.control.into(),
            panel_radius: radii.panel.into(),
            segment_radius: radii.segment_option.into(),
            select_option_radius: radii.select_option.into(),
            toggle_track_radius: radii.toggle.into(),
            toggle_thumb_radius: (radii.toggle - defaults.dimensions.toggle_padding.top)
                .max(0.0)
                .into(),
            slider_radius: radii.track.into(),
            read_only_slider_radius: radii.track.into(),
            scrollbar_radius: radii.track.into(),
            ..defaults
        }
    }
}
