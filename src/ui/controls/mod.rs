//! UI 共用控件：调用方维护值和消息，控件只组合原生交互与设计样式。

mod button;
mod curve_preview;
mod input;
mod layout;
pub(in crate::ui) mod leader;
mod popup;
mod segmented;
mod select;
mod slider;
pub(in crate::ui) mod svg_geometry;
mod toggle;

pub(in crate::ui) use button::{
    Icon, Tone as ButtonTone, mapping as mapping_button, operation_icon, view as button,
};
pub(in crate::ui) use curve_preview::curve_preview;
pub(in crate::ui) use input::{color_input, input, style as input_style};
pub(in crate::ui) use layout::{
    caption, divider, field, label, labeled_row, notice, panel, property_panel, scrollable_style,
    selection_summary,
};
pub(in crate::ui) use popup::{CONTENT_PADDING as POPUP_PADDING, popup_panel};
pub(in crate::ui) use segmented::{Appearance as SegmentedAppearance, view as segmented};
pub(in crate::ui) use select::{select, settings_select, with_icon as icon_select};
pub(in crate::ui) use slider::slider;
pub(in crate::ui) use toggle::toggle;

/// 内部按钮的消息只改变展开状态，保留其重绘、布局和事件处理结果。
fn forward_requests<A, B>(
    source: &iced::advanced::Shell<'_, A>,
    target: &mut iced::advanced::Shell<'_, B>,
) {
    if source.is_event_captured() {
        target.capture_event();
    }
    target.request_redraw_at(source.redraw_request());
    if source.is_layout_invalid() {
        target.invalidate_layout();
    }
    if source.are_widgets_invalid() {
        target.invalidate_widgets();
    }
}
