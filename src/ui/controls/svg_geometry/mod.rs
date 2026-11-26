//! SVG几何与显示入口，光晕计算和GPU流光由内部模块负责。

mod flow;
mod glow;
mod svg;

pub(in crate::ui) use svg::{
    ControllerImage, DpadSector, HorizontalHalf, IMAGE_PADDING, SvgGeometry, SvgShape,
};
