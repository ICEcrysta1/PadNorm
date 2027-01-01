//! 维护当前主题及其内容版本，将完整主题转换为 Iced 和 SVG 样式。

use std::hash::Hash;
use std::io;
use std::ops::Deref;
use std::sync::Arc;
use std::time::Duration;

use iced_controls::graphics::SvgStyle;
use iced_controls::layout::Padding;
use iced_controls::layout::Rectangle;
use iced_controls::layout::Size;
use iced_controls::runtime::Subscription;
use iced_controls::runtime::futures::stream;
use iced_controls::style::Color;
use iced_controls::style::Dimensions;
use iced_controls::style::Easing;
use iced_controls::style::Font;
use iced_controls::style::Style;
use iced_controls::style::Transition;
use iced_controls::style::font::Weight;
use iced_controls::style::system_font_families;
use padnorm_core::plugins::PluginItemRef;
use padnorm_core::plugins::ThemeSession;
use padnorm_core::settings::Language;
use padnorm_message::message;
use padnorm_plugin_api::ThemeAppearance;
use padnorm_theme::FontSizes;
use padnorm_theme::Theme;

pub(in crate::ui) const ICON_SIZE: u32 = 16;
pub(in crate::ui) const MAPPING_BUTTON_SIZE: f32 = 40.0;
pub(in crate::ui) const POPUP_PADDING: f32 = 8.0;
pub(in crate::ui) const PANEL_PADDING: f32 = 16.0;
pub(in crate::ui) const ITEM_SPACING: f32 = 4.0;
pub(in crate::ui) const SECTION_SPACING: f32 = 16.0;

pub(in crate::ui) fn installed_font_family(name: &str) -> Option<&'static str> {
    let families = system_font_families();
    let index = families
        .binary_search_by(|family| family.as_str().cmp(name))
        .ok()?;
    Some(families[index].as_str())
}

#[derive(Clone, Debug, Default)]
pub(in crate::ui) struct Loaded {
    pub(in crate::ui) theme: Theme<'static>,
    pub(in crate::ui) session: Option<Arc<ThemeSession>>,
}

struct ThemeUpdates(u64, Arc<ThemeSession>);

impl Hash for ThemeUpdates {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        // 重装同名主题也要订阅新进程，窗口扩散仍只看主题代次。
        self.0.hash(state);
        Arc::as_ptr(&self.1).hash(state);
    }
}

/// 主题切换才更换代次。同一代内的更新只替换内容，不重启窗口扩散。
#[derive(Clone, Default)]
pub(in crate::ui) struct Runtime {
    selection: Option<PluginItemRef>,
    pub(in crate::ui) session: Option<Arc<ThemeSession>>,
    generation: u64,
    palette: Palette,
    font: Option<&'static str>,
}

impl Runtime {
    pub(in crate::ui) fn selection(&self) -> Option<&PluginItemRef> {
        self.selection.as_ref()
    }

    pub(in crate::ui) fn generation(&self) -> u64 {
        self.generation
    }

    pub(in crate::ui) fn select(&mut self, selection: Option<&PluginItemRef>, loaded: Loaded) {
        if self.selection() != selection {
            self.selection = selection.cloned();
            self.generation += 1;
        }
        self.session = loaded.session;
        self.update(loaded.theme);
    }

    pub(in crate::ui) fn subscription(&self) -> Subscription<u64> {
        let Some(session) = &self.session else {
            return Subscription::none();
        };
        Subscription::run_with(ThemeUpdates(self.generation, session.clone()), |updates| {
            let generation = updates.0;
            stream::unfold(updates.1.updates(), move |mut receiver| async move {
                receiver.changed().await.ok()?;
                Some((generation, receiver))
            })
        })
    }

    pub(in crate::ui) fn update(&mut self, theme: Theme<'static>) {
        self.palette.apply(Palette::from_theme(theme));
    }

    pub(in crate::ui) fn set_font(&mut self, family: Option<&str>) {
        self.font = family.and_then(installed_font_family);
    }

    pub(in crate::ui) fn set_font_sizes(&mut self, sizes: FontSizes) {
        self.palette.font_sizes = sizes;
    }

    pub(in crate::ui) fn palette(&self) -> Palette {
        let mut palette = self.palette;
        if let Some(font) = self.font {
            palette.theme.font_family = font;
        }
        palette
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui) struct Palette {
    revision: u64,
    theme: Theme<'static, Color>,
    pub(in crate::ui) font_sizes: FontSizes,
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

#[expect(clippy::disallowed_methods, reason = "将 RGB 转换为 Iced 颜色")]
pub(in crate::ui) fn color([r, g, b]: [u8; 3]) -> Color {
    Color::from_rgb8(r, g, b)
}

#[expect(clippy::disallowed_methods, reason = "将字体族转换为 Iced 字体")]
pub(in crate::ui) fn font(family: &'static str) -> Font {
    Font::with_name(family)
}

impl Palette {
    fn from_theme(theme: Theme<'static>) -> Self {
        Self {
            revision: 0,
            theme: theme.map_colors(color),
            font_sizes: FontSizes::default(),
            select_menu_bounds: None,
        }
    }

    pub(in crate::ui) fn revision(self) -> u64 {
        self.revision
    }

    pub(in crate::ui) fn theme_transition(self) -> Transition {
        transition(self.motion.theme_duration_ms, self.motion.theme_easing)
    }

    pub(in crate::ui) fn scale_alpha(self, opacity: f32) -> Self {
        Self {
            theme: self.theme.map_colors(|color| color.scale_alpha(opacity)),
            ..self
        }
    }

    pub(in crate::ui) fn font(&self) -> Font {
        font(self.theme.font_family)
    }

    fn apply(&mut self, palette: Self) {
        if self.theme != palette.theme {
            self.revision += 1;
            self.theme = palette.theme;
        }
    }
}

pub(in crate::ui) fn controller_style(palette: Palette) -> SvgStyle {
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
        selection_outline: palette.accent,
    }
}

fn from_plugin(appearance: ThemeAppearance) -> io::Result<Theme<'static>> {
    Theme::from_appearance(appearance, installed_font_family)
        .map_err(|field| io::Error::other(message::err_theme_color(&field)))
}

pub(in crate::ui) fn load(
    selection: Option<&PluginItemRef>,
    language: Language,
    current: Option<&Arc<ThemeSession>>,
) -> io::Result<Loaded> {
    let Some(selection) = selection else {
        return Ok(Loaded::default());
    };
    let (session, appearance) = padnorm_core::plugins::load_theme(selection, language, current)?;
    Ok(Loaded {
        theme: from_plugin(appearance)?,
        session: Some(session),
    })
}

pub(in crate::ui) fn refresh(
    session: Option<Arc<ThemeSession>>,
    language: Language,
) -> io::Result<Theme<'static>> {
    match session {
        Some(session) => from_plugin(session.refresh(language)?),
        None => Ok(Theme::default()),
    }
}

#[cfg(test)]
#[path = "../../../tests/src/ui/app/theme_test.rs"]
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
        let radii = palette.radii;
        let motion = palette.motion;
        let number_input_padding = Padding::new(8.0);
        let text_size = f32::from(palette.font_sizes.text);
        let caption_size = f32::from(palette.font_sizes.caption);
        Self {
            dimensions: Dimensions {
                button_padding: 8.into(),
                icon_size: ICON_SIZE,
                content_spacing: 8.0,
                compact_spacing: ITEM_SPACING,
                input_padding: [9, 8].into(),
                toggle_track_size: Size::new(40.0, 22.0),
                toggle_thumb_size: Size::new(14.0, 14.0),
                toggle_padding: ITEM_SPACING.into(),
                segmented_spacing: 12.0,
                select_spacing: 8.0,
                select_option_spacing: ITEM_SPACING,
                select_padding: 8.into(),
                select_scrollbar_spacing: 4.0,
                select_menu_bounds: palette.select_menu_bounds,
                slider_value_spacing: SECTION_SPACING,
                // 标题与数值同一行高，轨道命中区占用数值框上下内距扣除间距后的高度。
                slider_height: number_input_padding.y() - ITEM_SPACING,
                slider_spacing: ITEM_SPACING,
                number_input_padding,
                number_input_min_width: 44.0,
                indicator_inset: 3.0,
                popup_padding: POPUP_PADDING,
                popup_gap: 6.0,
                section_padding: 8.into(),
                section_arrow_size: 5,
                section_spacing: ITEM_SPACING,
                list_padding: PANEL_PADDING,
                list_spacing: 12.0,
                property_padding: PANEL_PADDING,
                property_spacing: SECTION_SPACING,
                field_spacing: SECTION_SPACING,
                curve_padding: 8.into(),
                mapping_button_size: MAPPING_BUTTON_SIZE,
                ..Dimensions::default()
            },
            collapse_transition: transition(motion.collapse_duration_ms, motion.collapse_easing),
            toggle_transition: transition(motion.toggle_duration_ms, motion.toggle_easing),
            popup_transition: transition(motion.popup_duration_ms, motion.popup_easing),
            reorder_transition: transition(motion.reorder_duration_ms, motion.reorder_easing),
            background: palette.background,
            panel: palette.panel,
            outline: palette.outline,
            outline_secondary: palette.outline_secondary,
            foreground: palette.foreground,
            foreground_secondary: palette.foreground_secondary,
            control: palette.control,
            control_hover: palette.control_hover,
            accent: palette.accent,
            active_thumb: palette.active_thumb,
            success: palette.success,
            success_inactive: palette.success_inactive,
            danger: palette.danger,
            danger_inactive: palette.danger_inactive,
            danger_text: palette.danger_text,
            warning: palette.warning,
            font: Font {
                weight: Weight::Medium,
                ..palette.font()
            },
            text_size,
            text_line_height: text_size,
            caption_size,
            caption_line_height: caption_size,
            section_arrow: Some(crate::assets::navigation::TRIANGLE_DOWN),
            dropdown_arrow: Some(crate::assets::navigation::CHEVRON_DOWN),
            radius: radii.control.into(),
            segment_radius: radii.segment.into(),
        }
    }
}
