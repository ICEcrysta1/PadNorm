//! 滑块中的数值输入，数值草稿和提交沿用原生输入框交互。

use std::ops::RangeInclusive;

use iced::Event;
use iced::Length;
use iced::Rectangle;
use iced::Size;
use iced::Theme;
use iced::advanced::Clipboard;
use iced::advanced::Layout;
use iced::advanced::Shell;
use iced::advanced::Widget;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::advanced::widget::Tree;
use iced::advanced::widget::tree;
use iced::keyboard;
use iced::mouse;
use iced::widget::container;
use iced::widget::text;
use iced::widget::text_input;

use super::input;
use super::slider::Display;
use crate::Element;
use crate::interaction::forward_requests;
use crate::render::Renderer;
use crate::style::Style;
use crate::text::label;

pub(super) fn number_input<'a, Message: 'a>(
    palette: Style,
    value: f32,
    display: Display,
    range: RangeInclusive<f32>,
    on_change: Option<impl Fn(f32) -> Message + 'a>,
) -> Element<'a, Message> {
    let child = if on_change.is_some() {
        number_editor(palette, &display.text)
    } else {
        container(label(palette, display.text.clone()).color(palette.secondary))
            .padding(palette.dimensions.number_input_padding)
            .center_x(Length::Fill)
            .into()
    };
    Element::new(NumberInput {
        palette,
        child,
        value,
        display,
        range,
        on_change,
    })
}

#[derive(Clone)]
enum NumberEdit {
    Input(String),
    Submit,
}

fn number_editor(palette: Style, value: &str) -> Element<'static, NumberEdit> {
    input::view(palette, "", value, |input| {
        input
            .padding(palette.dimensions.number_input_padding)
            .align_x(iced::alignment::Horizontal::Center)
            .on_input(NumberEdit::Input)
            .on_submit(NumberEdit::Submit)
            .style(move |theme, status| {
                let mut style = input::style(palette, theme, status);
                if !matches!(status, text_input::Status::Focused { .. }) {
                    style.value = palette.secondary;
                }
                style
            })
    })
}

struct NumberInput<F> {
    palette: Style,
    child: Element<'static, NumberEdit>,
    value: f32,
    display: Display,
    range: RangeInclusive<f32>,
    on_change: Option<F>,
}

// 草稿跟随控件树，允许输入空串、小数点等中间状态并保留原生光标行为。
#[derive(Default)]
struct NumberDraft {
    value: Option<String>,
    sample: text::State<<Renderer as iced::advanced::text::Renderer>::Paragraph>,
}

type NativeInputState = text_input::State<<Renderer as iced::advanced::text::Renderer>::Paragraph>;

impl<Message, F: Fn(f32) -> Message> Widget<Message, Theme, Renderer> for NumberInput<F> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<NumberDraft>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(NumberDraft::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.child)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.child));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let child = &mut tree.children[0];
        let draft = tree.state.downcast_mut::<NumberDraft>();
        if self.on_change.is_some() {
            if !child.state.downcast_ref::<NativeInputState>().is_focused() {
                draft.value = None;
            }
            self.child = number_editor(
                self.palette,
                draft.value.as_deref().unwrap_or(&self.display.text),
            );
        }
        // 用同一字体排版字段的宽度样本，拖动和输入草稿都不参与轨道宽度计算。
        let dimensions = self.palette.dimensions;
        let sample = text::layout(
            &mut draft.sample,
            renderer,
            &limits.loose(),
            &self.display.width_sample,
            text::Format {
                font: Some(self.palette.font),
                size: Some(self.palette.text_size.into()),
                shaping: text::Shaping::Advanced,
                wrapping: text::Wrapping::None,
                ..text::Format::default()
            },
        );
        let width = sample
            .size()
            .expand(dimensions.number_input_padding)
            .width
            .ceil();
        let limits = limits.width(width.max(dimensions.number_input_min_width));
        self.child.as_widget_mut().layout(child, renderer, &limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.child
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Some(change) = &self.on_change else {
            return;
        };
        let child = &mut tree.children[0];
        let was_focused = child.state.downcast_ref::<NativeInputState>().is_focused();
        let mut edits = Vec::new();
        let mut local = Shell::new(&mut edits);
        self.child.as_widget_mut().update(
            child, event, layout, cursor, renderer, clipboard, &mut local, viewport,
        );
        forward_requests(&local, shell);
        let draft = tree.state.downcast_mut::<NumberDraft>();
        let state = child.state.downcast_mut::<NativeInputState>();
        let focused = state.is_focused();
        if focused && !was_focused {
            draft.value = Some(self.value.to_string());
            state.select_all();
            shell.invalidate_layout();
            shell.request_redraw();
        }
        let cancel = matches!(
            event,
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            })
        );
        let mut submit = false;
        for edit in edits {
            match edit {
                NumberEdit::Input(text) => {
                    draft.value = Some(text);
                    shell.request_redraw();
                }
                NumberEdit::Submit => submit = true,
            }
        }
        if submit || was_focused && (cancel || !focused) {
            if submit && let Some(value) = draft.value.as_deref().and_then(parse_finite_number) {
                let value = value.clamp(*self.range.start(), *self.range.end());
                if value != self.value {
                    shell.publish(change(value));
                }
            }
            state.unfocus();
            draft.value = None;
            shell.invalidate_layout();
            shell.request_redraw();
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.child.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.child.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
}

fn parse_finite_number(value: &str) -> Option<f32> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
}

#[cfg(test)]
#[path = "../../tests/src/fields/number_input_test.rs"]
mod tests;
