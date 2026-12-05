//! 按映射工作区背景色生成 PadNorm 凹印标志。

use std::sync::LazyLock;

use iced_controls::graphics::recolored_svg;
use iced_controls::render::svg_renderer as svg;
use iced_controls::style::Color;

use super::PADNORM_SVG;

pub(crate) fn handle(background: Color) -> svg::Handle {
    static SOURCE: LazyLock<String> = LazyLock::new(|| {
        // 内阴影向右下投射，细边高光柔化后仍裁在轮廓外。
        // 先在不透明的主题背景上配色和合成，再交给纹理采样。
        const RECESSED: &str = r##"</title>
  <defs>
    <filter id="recessed" filterUnits="userSpaceOnUse" x="0" y="0" width="128" height="128"
            color-interpolation-filters="sRGB">
      <feGaussianBlur in="SourceAlpha" stdDeviation="1.35" result="soft-outline"/>
      <feOffset in="soft-outline" dx="2.3" dy="2.3" result="shadow-offset"/>
      <feComposite in="SourceAlpha" in2="shadow-offset" operator="out" result="shadow-mask"/>
      <feFlood flood-color="#FFFFFF" result="background"/>
      <feColorMatrix in="background" result="surface-color" values=".91 0 0 0 -.011
                                                                  0 .91 0 0 -.011
                                                                  0 0 .91 0 -.011
                                                                  0 0 0 1 0"/>
      <feComposite in="surface-color" in2="SourceAlpha" operator="in" result="surface"/>
      <feColorMatrix in="surface-color" result="shade" values=".92 0 0 0 -.054
                                                              0 .92 0 0 -.054
                                                              0 0 .92 0 -.054
                                                              0 0 0 1 0"/>
      <feComposite in="shade" in2="shadow-mask" operator="in" result="shadow"/>
      <feComposite in="shadow" in2="surface" operator="atop" result="recess"/>
      <feOffset in="SourceAlpha" dx=".75" dy=".75" result="edge-offset"/>
      <feComposite in="edge-offset" in2="SourceAlpha" operator="out" result="edge-mask"/>
      <feGaussianBlur in="edge-mask" stdDeviation=".42" result="soft-edge"/>
      <feComposite in="soft-edge" in2="SourceAlpha" operator="out" result="outer-edge"/>
      <feColorMatrix in="background" result="edge-color" values="1 0 0 0 .055
                                                               0 1 0 0 .055
                                                               0 0 1 0 .055
                                                               0 0 0 1 0"/>
      <feComposite in="edge-color" in2="outer-edge" operator="in" result="edge"/>
      <feComposite in="recess" in2="edge" operator="over" result="logo"/>
      <feComposite in="logo" in2="background" operator="over"/>
    </filter>
  </defs>
  <g filter="url(#recessed)">"##;
        PADNORM_SVG
            .replacen("</title>", RECESSED, 1)
            .replacen("</svg>", "</g></svg>", 1)
    });
    recolored_svg(&SOURCE, &["#FFFFFF"], background)
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/assets/logo/recessed_test.rs"]
mod tests;
