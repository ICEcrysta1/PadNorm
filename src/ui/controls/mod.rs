//! UI 共用控件：调用方维护值和消息，控件只组合原生交互与设计样式。

mod anchored;
mod button;
mod curve_preview;
pub(in crate::ui) mod gamepad_art;
mod graphic;
mod input;
mod layout;
pub(in crate::ui) mod leader;
mod popup;
mod reorder;
mod segmented;
mod select;
mod slider;
pub(in crate::ui) mod svg_geometry;
mod toggle;

pub(in crate::ui) use button::{Tone as ButtonTone, mapping as mapping_button, view as button};
pub(in crate::ui) use curve_preview::{MarkerEdit, curve_preview};
pub(in crate::ui) use graphic::{Graphic, Icon, PngHandle, operation_icon};
pub(in crate::ui) use input::{input, style as input_style};
pub(in crate::ui) use layout::{
    PANEL_SCROLL_INSET, PROPERTY_PADDING, caption, divider, elapsed, field, label, list_panel,
    notice, panel, panel_scroll, property_panel, scrollable_style, selection_summary,
};
pub(in crate::ui) use popup::{CONTENT_PADDING as POPUP_PADDING, popup_panel};
pub(in crate::ui) use reorder::reorder_column;
pub(in crate::ui) use segmented::{Appearance as SegmentedAppearance, view as segmented};
pub(in crate::ui) use select::{select, settings_select, with_icon as icon_select};
pub(in crate::ui) use slider::{parallel_sliders, slider};
pub(in crate::ui) use toggle::toggle;
