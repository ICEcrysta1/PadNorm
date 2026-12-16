//! PadNorm 各前端共用的主题默认值和覆盖规则。

#![forbid(unsafe_code)]

pub use padnorm_plugin_api::Easing;
use padnorm_plugin_api::ThemeAppearance;
use padnorm_plugin_api::ThemeMotion;
use padnorm_plugin_api::ThemeRadii;

// 字体、字号与行高，尺寸单位为界面逻辑像素。
pub const FONT_FAMILY: &str = "Noto Sans SC";
pub const CAPTION_SIZE: f32 = 13.0;
pub const CAPTION_LINE_HEIGHT: f32 = 17.0;
pub const TEXT_SIZE: f32 = 14.0;
pub const TEXT_LINE_HEIGHT: f32 = 20.0;
pub const TITLE_SIZE: f32 = 24.0;
pub const TITLE_LINE_HEIGHT: f32 = 35.0;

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
            /// 应用前端选定的字体族。未指定时使用默认字体族。
            ///
            /// ```
            /// use padnorm_theme::Theme;
            ///
            /// let family = String::from("Segoe UI");
            /// let mut theme = Theme::default();
            /// theme.set_font_family(Some(&family));
            /// let mapped = theme.map_colors(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));
            /// assert_eq!(mapped.font_family, family);
            /// ```
            pub fn set_font_family(&mut self, family: Option<&'font str>) {
                self.font_family = family.unwrap_or(FONT_FAMILY);
            }

            /// 将主题颜色转换为前端使用的颜色类型。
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
    // 圆角以界面逻辑像素计，0 表示直角。字段与插件返回的 radii 表一一对应。
    /// 按钮、输入框、下拉触发器、分段控件和曲线预览外框。
    control = 6.0;
    /// 设备卡片、选中项摘要、搜索栏和工具栏底板。
    card = 6.0;
    /// 左右侧栏、主工作区、配置菜单和插件排序菜单的外框。
    panel = 10.0;
    /// 分段控件内单个选项的圆角。
    segment_option = 4.0;
    /// 下拉菜单内单条选项的圆角。菜单外框跟随触发器。
    select_option = 4.0;
    /// 开关轨道，滑块圆角扣除轨道内边距后最小为 0。
    toggle = 9.0;
    /// 参数滑条、只读进度条和滚动条滑块。
    track = 2.0;
}

motion! {
    /// 新配色从鼠标位置扩散到窗口最远角的时长。
    theme_duration_ms: u32 = 460;
    theme_easing: Easing = Easing::EaseInOut;
    /// 分段按钮和纵向导航的选中底色滑动时长。
    selection_duration_ms: u32 = 180;
    selection_easing: Easing = Easing::EaseOutCubic;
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
    // 窗口、面板与分区。
    /// 窗口、工作区、输入框及下拉菜单的基础背景。
    background = 0x14151b;
    /// 侧栏面板、标签栏及部分按钮的背景。
    panel = 0x1a1b23;
    /// 面板外框及控件悬停时的描边。
    outline = 0x4b4f63;
    /// 分区拖拽线与滚动条滑块共用的颜色，可独立于面板描边调整。
    drag_handle = 0x4b4f63;

    // 文字与辅助说明。
    /// 常规说明文字、次要标签与普通图标。
    text = 0xa7aaba;
    /// 弱化的辅助文字、占位提示与补充信息。
    text_tertiary = 0x85899c;
    /// 正文、输入内容与普通按钮文字。
    text_primary = 0xd4d6e1;
    /// 标题与重点文字。
    text_bright = 0xeeeef5;

    // 公共控件。
    /// 普通按钮、映射目标卡片及配置控件的背景。
    control = 0x232530;
    /// 普通按钮、选项及开关等控件悬停时的背景。
    control_hover = 0x2d303e;
    /// 控件默认描边及滑条未填充部分。
    control_outline = 0x373b4c;

    // 映射图、手柄与光晕。
    /// 未选中的映射连接线；默认与控件描边同色，主题可独立覆盖。
    mapping_line = 0x373b4c;
    /// 手柄、键盘、鼠标及系统按钮提示 SVG 的白色与近白色部分，保留彩色部分。
    mapping_icon_foreground = 0xffffff;
    /// 主手柄 SVG 底图的轮廓、填充与符号，独立于标题文字。
    controller_foreground = 0xffffff;
    /// 主手柄基础外发光，独立于动态流光、开关和选中高亮。
    controller_glow = 0x626eab;
    /// 主手柄内发光，独立于基础外发光。
    controller_inner_glow = 0x626eab;
    /// 选区静态填充色，透明度由绘制层控制。
    controller_fill = 0x626eab;
    /// 主手柄动态流光，独立于基础外发光。
    controller_flow = 0xb8a6f0;

    // 强调、选中状态与曲线。
    /// 强调按钮、选中项摘要及输入框文字选择区域的背景。
    accent_background = 0x292e48;
    /// 开关启用状态的背景。
    accent_emphasis = 0x626eab;
    /// 开关打开且可操作时的滑块颜色。
    active_thumb = 0xffffff;
    /// 当前导航项及插件列表选中项的背景。
    navigation_background = 0x252a3e;
    /// 通用强调色，用于选中高亮、焦点描边、选中的映射连接线及滑条已填充部分。
    blue = 0x919bcc;
    /// 强调按钮、选中项及参数数值的文字。
    blue_text = 0xb4bde5;
    /// 响应曲线、活动状态提示及部分功能图标。
    curve = 0xa5abdb;
    /// 未激活的轴与曲线图标。
    axis = 0x777d95;

    // 操作结果与状态提示。
    /// 确认、保存等成功色按钮的背景。
    success = 0x287f53;
    /// 成功状态图标与描边，以及成功色按钮悬停时的背景。
    success_outline = 0x4bb77d;
    /// 安装、确认与保存等实心按钮的文字和图标。
    success_foreground = 0xffffff;
    /// 保存完成等成功提示文字与确认图标。
    success_text = 0x9adeb8;
    /// 警告图标与描边、未保存标记及曲线死区提示。
    warning = 0xe0ac4f;
    /// 警告提示文字。
    warning_text = 0xf2cf8a;
    /// 危险提示图标、描边与状态标记。
    danger = 0xe4777f;
    /// 错误提示与危险操作的文字。
    danger_text = 0xf2a4aa;
}

fn rgb(value: u32) -> [u8; 3] {
    let [_, r, g, b] = value.to_be_bytes();
    [r, g, b]
}
