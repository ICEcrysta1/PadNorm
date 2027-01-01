//! PadNorm 各前端共用的主题默认值和覆盖规则。

#![forbid(unsafe_code)]

use std::ops::RangeInclusive;

pub use padnorm_plugin_api::Easing;
use padnorm_plugin_api::ThemeAppearance;
use padnorm_plugin_api::ThemeMotion;
use padnorm_plugin_api::ThemeRadii;

// 字体、字号与行高，尺寸单位为界面逻辑像素。
pub const FONT_FAMILY: &str = "Noto Sans SC";
pub const CAPTION_SIZE: f32 = FontSizes::DEFAULT.caption as f32;
pub const TEXT_SIZE: f32 = FontSizes::DEFAULT.text as f32;
pub const APP_TITLE_SIZE: f32 = 19.0;
pub const PLUGIN_TITLE_SIZE: f32 = 24.0;
pub const FONT_SIZE_RANGE: RangeInclusive<u8> = 10..=20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontSizes {
    pub text: u8,
    pub caption: u8,
}

impl Default for FontSizes {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl FontSizes {
    const DEFAULT: Self = Self {
        text: 14,
        caption: 12,
    };
}

macro_rules! motion {
    ($($(#[$doc:meta])* $name:ident: $ty:ty = $value:expr;)*) => {
        /// 主题动效，时长与周期均以毫秒计。
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct Motion {
            $($(#[$doc])* pub $name: $ty,)*
        }

        impl Default for Motion {
            fn default() -> Self {
                Self::from_overrides(ThemeMotion::default())
            }
        }

        impl Motion {
            fn from_overrides(motion: ThemeMotion) -> Self {
                let ThemeMotion { $($name,)* } = motion;
                Self { $($name: $name.unwrap_or($value),)* }
            }
        }
    };
}

macro_rules! radii {
    ($($(#[$doc:meta])* $name:ident = $value:literal;)*) => {
        /// 按用途分组的圆角，单位为逻辑像素。
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Radii {
            $($(#[$doc])* pub $name: f32,)*
        }

        impl Default for Radii {
            fn default() -> Self {
                Self { $($name: $value,)* }
            }
        }

        impl Radii {
            fn from_overrides(radii: ThemeRadii) -> Self {
                let ThemeRadii { $($name,)* } = radii;
                let defaults = Self::default();
                Self {
                    $($name: $name.unwrap_or(defaults.$name),)*
                }
            }
        }
    };
}

// 从同一份字段表生成默认值、覆盖规则和颜色转换。
macro_rules! palette {
    ($($(#[$doc:meta])* $name:ident = $value:literal;)*) => {
        /// 完整主题，默认颜色类型为 RGB 三通道，字体使用字体族名。
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Theme<'font, C = [u8; 3]> {
            pub radii: Radii,
            pub motion: Motion,
            pub font_family: &'font str,
            $($(#[$doc])* pub $name: C,)*
        }

        impl Default for Theme<'_> {
            fn default() -> Self {
                Self {
                    radii: Radii::default(),
                    motion: Motion::default(),
                    font_family: FONT_FAMILY,
                    $($name: rgb($value),)*
                }
            }
        }

        impl<'font, C> Theme<'font, C> {
            /// 将主题颜色转换为前端使用的颜色类型，保留字体族、圆角和动效。
            ///
            /// ```
            /// use padnorm_theme::Theme;
            ///
            /// let family = String::from("Segoe UI");
            /// let theme = Theme { font_family: &family, ..Theme::default() };
            /// let mapped = theme.map_colors(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));
            /// assert_eq!(mapped.font_family, family);
            /// ```
            pub fn map_colors<T>(self, mut convert: impl FnMut(C) -> T) -> Theme<'font, T> {
                Theme {
                    radii: self.radii,
                    motion: self.motion,
                    font_family: self.font_family,
                    $($name: convert(self.$name),)*
                }
            }
        }

        impl<'font> Theme<'font> {
            /// 每次从默认值合并完整外观。前端解析可用字体，颜色越界时返回字段名。
            pub fn from_appearance(
                appearance: ThemeAppearance,
                resolve_font: impl FnOnce(&str) -> Option<&'font str>,
            ) -> Result<Self, &'static str> {
                let ThemeAppearance { font_family, radii, motion, $($name,)* } = appearance;
                let mut theme = Self {
                    radii: Radii::from_overrides(radii),
                    motion: Motion::from_overrides(motion),
                    font_family: font_family.as_deref().and_then(resolve_font).unwrap_or(FONT_FAMILY),
                    ..Self::default()
                };
                $(if let Some(value) = $name {
                    if value > 0xffffff {
                        return Err(stringify!($name));
                    }
                    theme.$name = rgb(value);
                })*
                Ok(theme)
            }
        }
    };
}

radii! {
    /// 控件、面板和菜单外框，实际圆角受部件短边限制。
    control = 12.0;
    /// 分段控件内的选项。
    segment = 12.0;
}

motion! {
    /// 新配色从鼠标位置扩散到窗口最远角的时长。
    theme_duration_ms: u32 = 460;
    theme_easing: Easing = Easing::EaseInOut;
    /// 分组箭头旋转与内容展开、收起共用同一进度，时长为 0 时立即切换。
    collapse_duration_ms: u32 = 180;
    collapse_easing: Easing = Easing::EaseInOut;
    /// 开关滑块移动与轨道、滑块变色的时长。
    toggle_duration_ms: u32 = 150;
    toggle_easing: Easing = Easing::EaseOutCubic;
    /// 操作菜单与下拉列表沿展开方向淡入、淡出的时长。
    popup_duration_ms: u32 = 150;
    popup_easing: Easing = Easing::EaseOutCubic;
    /// 配置列表和曲线控制点换位时长。
    reorder_duration_ms: u32 = 160;
    reorder_easing: Easing = Easing::Linear;
    /// 手柄流光沿闭合轮廓移动一整圈的周期。
    controller_flow_period_ms: u32 = 15_000;
    /// 手柄亮度完成一次呼吸的周期。
    controller_breath_period_ms: u32 = 4_000;
}

palette! {
    // 窗口与描边。
    /// 窗口、工作区、输入框和菜单背景。
    background = 0x14151b;
    /// 侧栏和内容面板背景。
    panel = 0x1a1b23;
    /// 面板外框、聚焦描边、分栏拖动线和滚动条滑块。
    outline = 0x4b4f63;
    /// 控件默认描边、分隔线和滑条未填充部分。
    outline_secondary = 0x373b4c;

    // 文字、图标与控件。
    /// 主要文字和高亮图标。
    foreground = 0xeeeef5;
    /// 辅助文字、占位提示、未选中项的文字和图标。
    foreground_secondary = 0xa7aaba;
    /// 选中项背景，以及图标按钮和下拉框的悬浮背景。
    control = 0x232530;
    /// 导航、折叠分组、列表项和可选择按钮的悬浮背景。
    control_hover = 0x1f202a;
    /// 开启时的开关轨道、滑条填充、响应曲线和选中的映射连接线。
    accent = 0x737fc7;
    /// 开关打开且可操作时的滑块颜色。
    active_thumb = 0xeeeef5;
    /// 手柄图中不可用的轴图标。
    axis_inactive = 0x777d95;

    // 操作与状态提示。
    /// 可用的成功色按钮背景和高电量填充。
    success = 0x287f53;
    /// 成功色按钮的未激活背景。
    success_inactive = 0x214d3a;
    /// 成功状态图标的描边。
    success_icon = 0x4bb77d;
    /// 成功状态文字、电量与性能读数。
    success_text = 0x9adeb8;
    /// 危险操作按钮高亮描边、低电量填充和待删除曲线点。
    danger = 0xb8424a;
    /// 危险操作按钮的默认描边。
    danger_inactive = 0x5c343d;
    /// 错误状态图标的描边。
    danger_icon = 0xe4777f;
    /// 错误提示文字和危险菜单项文字。
    danger_text = 0xf2a4aa;
    /// 警告文字与图标、未保存标记和曲线死区提示。
    warning = 0xe0b365;

    // 映射与手柄。
    /// 未选中的映射连接线。
    mapping_line = 0x373b4c;
    /// 手柄图中映射图标的中性前景，下拉列表中的中性前景跟随文字。
    mapping_icon_foreground = 0xffffff;
    /// 主手柄 SVG 底图的轮廓、填充与符号。
    controller_foreground = 0xffffff;
    /// 主手柄基础外发光。
    controller_glow = 0x626eab;
    /// 主手柄内发光。
    controller_inner_glow = 0x626eab;
    /// 手柄选区静态填充，透明度由绘制层控制。
    controller_fill = 0x626eab;
    /// 主手柄动态流光。
    controller_flow = 0xb8a6f0;
}

fn rgb(value: u32) -> [u8; 3] {
    let [_, r, g, b] = value.to_be_bytes();
    [r, g, b]
}
