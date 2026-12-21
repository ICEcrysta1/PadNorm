//! 复用 Iced 的 Markdown 解析和块布局，正文、标题与列表跟随控件主题。

use iced::Color;
use iced::Font;
use iced::Pixels;
use iced::Theme;
use iced::font::Weight;
use iced::widget::container;
use iced::widget::markdown;
use iced::widget::markdown::HeadingLevel;
pub use iced::widget::markdown::Item;
use iced::widget::markdown::Settings;
use iced::widget::markdown::Text;
use iced::widget::rich_text;
use iced::widget::text::Wrapping;

use crate::Element;
use crate::render::Renderer;
use crate::style::Style;

pub fn parse(source: &str) -> Vec<Item> {
    markdown::parse(source).collect()
}

/// 链接只产生消息，由调用方决定如何打开。
pub fn view(palette: impl Into<Style>, items: &[Item]) -> Element<'_, String> {
    let palette = palette.into();
    let mut style = markdown::Style::from(Theme::Dark);
    style.font = palette.font;
    style.link_color = palette.accent;
    style.inline_code_color = palette.foreground;
    style.inline_code_highlight.background = palette.control.into();
    let settings = Settings {
        h1_size: Pixels(20.0),
        h2_size: Pixels(18.0),
        h3_size: Pixels(16.0),
        h4_size: Pixels(palette.text_size),
        code_size: Pixels(palette.text_size),
        spacing: Pixels(12.0),
        ..Settings::with_text_size(palette.text_size, style)
    };
    let viewer = Viewer {
        foreground: palette.foreground,
        line_height: palette.text_size * 1.65,
    };
    let secondary = palette.foreground_secondary;
    container(markdown::view_with(items, settings, &viewer))
        .style(move |_| container::Style {
            text_color: Some(secondary),
            ..container::Style::default()
        })
        .into()
}

struct Viewer {
    foreground: Color,
    line_height: f32,
}

impl<'a> markdown::Viewer<'a, String, Theme, Renderer> for Viewer {
    fn on_link_click(url: String) -> String {
        url
    }

    fn heading(
        &self,
        mut settings: Settings,
        level: &'a HeadingLevel,
        text: &'a Text,
        _index: usize,
    ) -> Element<'a, String> {
        let size = match level {
            HeadingLevel::H1 => settings.h1_size,
            HeadingLevel::H2 => settings.h2_size,
            HeadingLevel::H3 => settings.h3_size,
            HeadingLevel::H4 => settings.h4_size,
            HeadingLevel::H5 => settings.h5_size,
            HeadingLevel::H6 => settings.h6_size,
        };
        settings.style.font = Font {
            weight: Weight::Semibold,
            ..settings.style.font
        };
        rich_text(text.spans(settings.style))
            .size(size)
            .line_height(size * 1.4)
            .wrapping(Wrapping::WordOrGlyph)
            .color(self.foreground)
            .on_link_click(Self::on_link_click)
            .into()
    }

    fn paragraph(&self, settings: Settings, text: &Text) -> Element<'a, String> {
        rich_text(text.spans(settings.style))
            .size(settings.text_size)
            .line_height(Pixels(self.line_height))
            .wrapping(Wrapping::WordOrGlyph)
            .color(self.foreground)
            .on_link_click(Self::on_link_click)
            .into()
    }

    fn unordered_list(
        &self,
        mut settings: Settings,
        bullets: &'a [markdown::Bullet],
    ) -> Element<'a, String> {
        settings.spacing = Pixels(8.0);
        let list = Self {
            line_height: 20.0,
            ..*self
        };
        markdown::unordered_list(&list, settings, bullets)
    }
}
