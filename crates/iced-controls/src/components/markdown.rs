//! 复用 Iced 的 Markdown 解析和块布局，文档内所有控件共用调用方的配色。

use iced::Border;
use iced::Color;
use iced::Font;
use iced::Padding;
use iced::Pixels;
use iced::font::Weight;
use iced::theme;
use iced::widget::checkbox;
use iced::widget::container;
use iced::widget::markdown;
use iced::widget::markdown::HeadingLevel;
pub use iced::widget::markdown::Item;
use iced::widget::markdown::Settings;
use iced::widget::markdown::Text;
use iced::widget::rich_text;
use iced::widget::rule;
use iced::widget::scrollable;
use iced::widget::table;
use iced::widget::text;
use iced::widget::text::Wrapping;
use iced::widget::themer;

use crate::Element;
use crate::layout;
use crate::render::Renderer;
use crate::style::Style;

pub fn parse(source: &str) -> Vec<Item> {
    markdown::parse(source).collect()
}

/// 链接只产生消息，由调用方决定如何打开。
pub fn view(palette: impl Into<Style>, items: &[Item]) -> Element<'_, String> {
    let palette = palette.into();
    let style = markdown::Style {
        font: palette.font,
        link_color: palette.accent,
        inline_code_color: palette.foreground,
        inline_code_highlight: markdown::Highlight {
            background: palette.control.into(),
            border: Border::default().rounded(palette.radius),
        },
        inline_code_padding: Padding::from([0, 1]),
        inline_code_font: Font::MONOSPACE,
        code_block_font: Font::MONOSPACE,
    };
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
    themer(
        Some(Document(palette)),
        markdown::view_with(items, settings, &viewer),
    )
    .text_color(|theme| theme.0.foreground_secondary)
    .into()
}

type Block<'a> = iced::Element<'a, String, Document, Renderer>;

struct Viewer {
    foreground: Color,
    line_height: f32,
}

impl<'a> markdown::Viewer<'a, String, Document, Renderer> for Viewer {
    fn on_link_click(url: String) -> String {
        url
    }

    fn heading(
        &self,
        mut settings: Settings,
        level: &'a HeadingLevel,
        text: &'a Text,
        _index: usize,
    ) -> Block<'a> {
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
            .class(self.foreground)
            .on_link_click(Self::on_link_click)
            .into()
    }

    fn paragraph(&self, settings: Settings, text: &Text) -> Block<'a> {
        rich_text(text.spans(settings.style))
            .size(settings.text_size)
            .line_height(Pixels(self.line_height))
            .wrapping(Wrapping::WordOrGlyph)
            .class(self.foreground)
            .on_link_click(Self::on_link_click)
            .into()
    }

    fn unordered_list(&self, mut settings: Settings, bullets: &'a [markdown::Bullet]) -> Block<'a> {
        settings.spacing = Pixels(8.0);
        let list = Self {
            line_height: 20.0,
            ..*self
        };
        markdown::unordered_list(&list, settings, bullets)
    }
}

// 表格、代码块等由 Iced 在内部创建控件。用局部主题覆盖它们的默认样式，
// 保留原生的列对齐、滚动、列表嵌套和链接处理。
struct Document(Style);

impl theme::Base for Document {
    fn default(_: theme::Mode) -> Self {
        Self(Style::default())
    }

    fn mode(&self) -> theme::Mode {
        if theme::palette::is_dark(self.0.panel) {
            theme::Mode::Dark
        } else {
            theme::Mode::Light
        }
    }

    fn base(&self) -> theme::Style {
        theme::Style {
            background_color: self.0.panel,
            text_color: self.0.foreground,
        }
    }

    fn palette(&self) -> Option<theme::Palette> {
        None
    }

    fn name(&self) -> &str {
        "Markdown"
    }
}

impl text::Catalog for Document {
    type Class<'a> = Option<Color>;

    fn default<'a>() -> Self::Class<'a> {
        None
    }

    fn style(&self, color: &Self::Class<'_>) -> text::Style {
        text::Style { color: *color }
    }
}

impl container::Catalog for Document {
    type Class<'a> = fn(&Style) -> container::Style;

    fn default<'a>() -> Self::Class<'a> {
        |_| container::Style::default()
    }

    fn style(&self, class: &Self::Class<'_>) -> container::Style {
        class(&self.0)
    }
}

impl markdown::Catalog for Document {
    // Iced 也用此样式展示图片替代文字。
    fn code_block<'a>() -> <Self as container::Catalog>::Class<'a> {
        |palette| container::Style {
            background: Some(palette.control.into()),
            text_color: Some(palette.foreground),
            border: Border::default().rounded(palette.radius),
            ..container::Style::default()
        }
    }
}

impl scrollable::Catalog for Document {
    type Class<'a> = ();

    fn default<'a>() -> Self::Class<'a> {}

    fn style(&self, _: &(), _: scrollable::Status) -> scrollable::Style {
        layout::scroll_style(&self.0, self.0.outline)
    }
}

impl rule::Catalog for Document {
    type Class<'a> = ();

    fn default<'a>() -> Self::Class<'a> {}

    fn style(&self, _: &()) -> rule::Style {
        layout::divider_style(self.0.outline_secondary)
    }
}

impl table::Catalog for Document {
    type Class<'a> = ();

    fn default<'a>() -> Self::Class<'a> {}

    fn style(&self, _: &()) -> table::Style {
        let separator = self.0.outline_secondary.into();
        table::Style {
            separator_x: separator,
            separator_y: separator,
        }
    }
}

impl checkbox::Catalog for Document {
    type Class<'a> = ();

    fn default<'a>() -> Self::Class<'a> {}

    fn style(&self, _: &(), status: checkbox::Status) -> checkbox::Style {
        // 任务列表只读，勾选状态仍需清晰可辨。
        let checked = match status {
            checkbox::Status::Active { is_checked }
            | checkbox::Status::Hovered { is_checked }
            | checkbox::Status::Disabled { is_checked } => is_checked,
        };
        let palette = &self.0;
        let (background, border) = if checked {
            (palette.accent, palette.accent)
        } else {
            (palette.control, palette.outline_secondary)
        };
        checkbox::Style {
            background: background.into(),
            border: Border::default()
                .color(border)
                .width(palette.dimensions.outline_width)
                .rounded(palette.radius),
            icon_color: palette.active_thumb,
            text_color: Some(palette.foreground),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/src/components/markdown_test.rs"]
mod tests;
