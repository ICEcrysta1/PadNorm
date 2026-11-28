//! SVG几何与显示入口，光晕计算和GPU流光由内部模块负责。

mod flow;
mod glow;
mod svg;

pub(in crate::ui) use svg::ControllerImage;
pub(in crate::ui) use svg::DpadSector;
pub(in crate::ui) use svg::HorizontalHalf;
#[cfg(test)]
pub(in crate::ui) use svg::IMAGE_PADDING;
pub(in crate::ui) use svg::SvgGeometry;
pub(in crate::ui) use svg::SvgShape;
