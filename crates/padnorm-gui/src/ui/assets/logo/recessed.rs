//! 按映射工作区背景色生成 PadNorm 凹印标志。

use std::sync::LazyLock;

use iced_controls::graphics::recolored_svg;
use iced_controls::render::svg_renderer as svg;
use iced_controls::style::Color;

use super::PADNORM_SVG;

pub(crate) fn handle(background: Color) -> svg::Handle {
    static SOURCE: LazyLock<String> = LazyLock::new(|| {
        // 内阴影向右下投射，细边高光柔化后仍裁在轮廓外。
        const RECESSED: &str = r##"</title>
  <defs>
    <filter id="recessed" filterUnits="userSpaceOnUse" x="0" y="0" width="128" height="128"
            color-interpolation-filters="sRGB">
      <feGaussianBlur in="SourceAlpha" stdDeviation="1.35" result="soft-outline"/>
      <feOffset in="soft-outline" dx="2.3" dy="2.3" result="shadow-offset"/>
      <feComposite in="SourceAlpha" in2="shadow-offset" operator="out" result="shadow-mask"/>
      <feColorMatrix in="SourceGraphic" result="surface" values="1 0 0 0 -.018
                                                               0 1 0 0 -.018
                                                               0 0 1 0 -.018
                                                               0 0 0 1 0"/>
      <feColorMatrix in="surface" result="shade" values="1 0 0 0 -.074
                                                        0 1 0 0 -.074
                                                        0 0 1 0 -.074
                                                        0 0 0 1 0"/>
      <feComposite in="shade" in2="shadow-mask" operator="in" result="shadow"/>
      <feComposite in="shadow" in2="surface" operator="atop" result="recess"/>
      <feOffset in="SourceAlpha" dx=".75" dy=".75" result="edge-offset"/>
      <feComposite in="edge-offset" in2="SourceAlpha" operator="out" result="edge-mask"/>
      <feGaussianBlur in="edge-mask" stdDeviation=".42" result="soft-edge"/>
      <feComposite in="soft-edge" in2="SourceAlpha" operator="out" result="outer-edge"/>
      <feFlood flood-color="#FFFFFF" result="edge-background"/>
      <feColorMatrix in="edge-background" result="edge-color" values="1 0 0 0 .055
                                                                     0 1 0 0 .055
                                                                     0 0 1 0 .055
                                                                     0 0 0 1 0"/>
      <feComposite in="edge-color" in2="outer-edge" operator="in" result="edge"/>
      <feComposite in="recess" in2="edge" operator="over"/>
    </filter>
  </defs>
  <g filter="url(#recessed)">"##;
        PADNORM_SVG
            .replacen("</title>", RECESSED, 1)
            .replacen("</svg>", "</g></svg>", 1)
    });
    recolored_svg(&SOURCE, &["#FFFFFF"], background)
}
