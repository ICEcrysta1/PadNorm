//! SVG 相关图形、栅格化及几何渲染。

pub(in crate::ui) mod svg_geometry;

pub(in crate::ui) use svg_geometry::graphic::Graphic;
pub(in crate::ui) use svg_geometry::graphic::Icon;
pub(in crate::ui) use svg_geometry::graphic::PngHandle;
pub(in crate::ui) use svg_geometry::graphic::dropdown_arrow;
pub(in crate::ui) use svg_geometry::graphic::embedded_svg;
pub(in crate::ui) use svg_geometry::graphic::mapping_svg;
pub(in crate::ui) use svg_geometry::graphic::operation_icon;
