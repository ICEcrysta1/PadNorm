//! 滑块中的数值输入，数值草稿和提交沿用原生输入框交互。

use std::ops::RangeInclusive;

use iced::Color;
use iced::Element;
use iced::Event;
use iced::Length;
use iced::Rectangle;
use iced::Renderer;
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
use iced::widget::TextInput;
use iced::widget::text_input;

use super::input;
use crate::interaction::forward_requests;
use crate::style::Style;

pub(super) fn number_input<'a, Message: 'a>(
    palette: Style,
    value: f32,
    display: String,
    range: RangeInclusive<f32>,
    on_change: impl Fn(f32) -> Message + 'a,
) -> Element<'a, Message> {
    let dimensions = palette.dimensions;
    let padding = dimensions.number_input_padding;
    let characters = display
        .chars()
        .count()
        .max(dimensions.number_input_min_chars);
    let width = (characters as f32 * palette.text_size * dimensions.number_input_glyph_width_ratio
        + (padding.left + padding.right))
        .ceil();
    Element::new(NumberInput {
        palette,
        child: number_editor(palette, &display, width),
        value,
        display,
        width,
        range,
        on_change: Box::new(on_change),
    })
}

#[derive(Clone)]
enum NumberEdit {
    Input(String),
    Submit,
}

fn number_editor(palette: Style, value: &str, width: f32) -> TextInput<'static, NumberEdit> {
    input::view(palette, "", value)
        .width(width)
        .padding(palette.dimensions.number_input_padding)
        .align_x(iced::alignment::Horizontal::Right)
        .on_input(NumberEdit::Input)
        .on_submit(NumberEdit::Submit)
        .style(move |theme, status| {
            let mut style = input::style(palette, theme, status);
            style.border.radius = palette.number_radius;
            if !matches!(status, text_input::Status::Focused { .. }) {
                style.background = Color::TRANSPARENT.into();
                style.value = palette.blue_text;
                if status != text_input::Status::Hovered {
                    style.border.width = 0.0;
                }
            }
            style
        })
}

struct NumberInput<'a, Message> {
    palette: Style,
    child: TextInput<'static, NumberEdit>,
    value: f32,
    display: String,
    width: f32,
    range: RangeInclusive<f32>,
    on_change: Box<dyn Fn(f32) -> Message + 'a>,
}

// 草稿跟随控件树，允许输入空串、小数点等中间状态并保留原生光标行为。
#[derive(Default)]
struct NumberDraft(Option<String>);

type NativeInputState = text_input::State<<Renderer as iced::advanced::text::Renderer>::Paragraph>;

impl<Message> Widget<Message, Theme, Renderer> for NumberInput<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<NumberDraft>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(NumberDraft::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(
            &self.child as &dyn Widget<NumberEdit, Theme, Renderer>,
        )]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.child as &dyn Widget<NumberEdit, Theme, Renderer>]);
    }

    fn size(&self) -> Size<Length> {
        Widget::size(&self.child)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let child = &mut tree.children[0];
        let draft = tree.state.downcast_mut::<NumberDraft>();
        if !child.state.downcast_ref::<NativeInputState>().is_focused() {
            draft.0 = None;
        }
        self.child = number_editor(
            self.palette,
            draft.0.as_deref().unwrap_or(&self.display),
            self.width,
        );
        self.child.layout(child, renderer, limits, None)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.child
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
        let child = &mut tree.children[0];
        let was_focused = child.state.downcast_ref::<NativeInputState>().is_focused();
        let mut edits = Vec::new();
        let mut local = Shell::new(&mut edits);
        self.child.update(
            child, event, layout, cursor, renderer, clipboard, &mut local, viewport,
        );
        forward_requests(&local, shell);
        let draft = tree.state.downcast_mut::<NumberDraft>();
        let state = child.state.downcast_mut::<NativeInputState>();
        let focused = state.is_focused();
        if focused && !was_focused {
            draft.0 = Some(self.value.to_string());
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
                    draft.0 = Some(text);
                    shell.request_redraw();
                }
                NumberEdit::Submit => submit = true,
            }
        }
        if submit || was_focused && (cancel || !focused) {
            if submit && let Some(value) = draft.0.as_deref().and_then(parse_finite_number) {
                let value = value.clamp(*self.range.start(), *self.range.end());
                if value != self.value {
                    shell.publish((self.on_change)(value));
                }
            }
            state.unfocus();
            draft.0 = None;
            shell.invalidate_layout();
            shell.request_redraw();
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.child.draw(
            &tree.children[0],
            renderer,
            theme,
            layout,
            cursor,
            None,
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
        self.child
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
