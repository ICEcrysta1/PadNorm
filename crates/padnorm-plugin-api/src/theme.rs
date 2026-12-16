//! Lua 主题回调返回的完整外观覆盖。

/// 主题只覆盖提供的外观字段，省略项继承宿主默认值。RGB 使用 0xRRGGBB 整数。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeAppearance {
    pub background: Option<u32>,
    pub panel: Option<u32>,
    pub outline: Option<u32>,
    pub drag_handle: Option<u32>,
    pub text: Option<u32>,
    pub text_tertiary: Option<u32>,
    pub control: Option<u32>,
    pub control_hover: Option<u32>,
    pub control_outline: Option<u32>,
    pub text_primary: Option<u32>,
    pub text_bright: Option<u32>,
    /// 未选中的映射连接线颜色，独立于控件描边；选中连接线使用 blue。
    pub mapping_line: Option<u32>,
    /// 手柄、键盘、鼠标及系统按钮提示 SVG 的中性前景色，保留彩色部分。
    pub mapping_icon_foreground: Option<u32>,
    /// 主手柄 SVG 底图的轮廓、填充与符号颜色。
    pub controller_foreground: Option<u32>,
    /// 主手柄基础外发光颜色。
    pub controller_glow: Option<u32>,
    /// 主手柄内发光颜色，独立于基础外发光。
    pub controller_inner_glow: Option<u32>,
    /// 选区静态填充色，透明度由绘制层控制。
    pub controller_fill: Option<u32>,
    /// 主手柄动态流光颜色，独立于基础外发光。
    pub controller_flow: Option<u32>,
    pub accent_background: Option<u32>,
    pub accent_emphasis: Option<u32>,
    /// 开关打开且可操作时的滑块颜色。
    pub active_thumb: Option<u32>,
    pub navigation_background: Option<u32>,
    pub blue: Option<u32>,
    pub blue_text: Option<u32>,
    pub curve: Option<u32>,
    pub axis: Option<u32>,
    pub success: Option<u32>,
    pub success_outline: Option<u32>,
    /// 安装、确认与保存等实心按钮的文字和图标颜色。
    pub success_foreground: Option<u32>,
    pub success_text: Option<u32>,
    pub warning: Option<u32>,
    /// 警告提示文字。
    pub warning_text: Option<u32>,
    pub danger: Option<u32>,
    /// 错误提示与危险操作的文字。
    pub danger_text: Option<u32>,
    pub font_family: Option<String>,
    pub radii: ThemeRadii,
    pub motion: ThemeMotion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    Linear,
    EaseInOut,
    EaseOutCubic,
}

/// 时长和周期均为毫秒。省略项沿用宿主默认值。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeMotion {
    pub theme_duration_ms: Option<u32>,
    pub theme_easing: Option<Easing>,
    pub selection_duration_ms: Option<u32>,
    pub selection_easing: Option<Easing>,
    pub toggle_duration_ms: Option<u32>,
    pub toggle_easing: Option<Easing>,
    pub popup_duration_ms: Option<u32>,
    pub popup_easing: Option<Easing>,
    pub reorder_duration_ms: Option<u32>,
    pub reorder_easing: Option<Easing>,
    pub controller_flow_period_ms: Option<u32>,
    pub controller_breath_period_ms: Option<u32>,
}

/// 控件圆角以逻辑像素为单位。各项可省略，值必须为有限非负数。
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeRadii {
    #[serde(deserialize_with = "deserialize_theme_radius")]
    pub control: Option<f32>,
    #[serde(deserialize_with = "deserialize_theme_radius")]
    pub card: Option<f32>,
    #[serde(deserialize_with = "deserialize_theme_radius")]
    pub panel: Option<f32>,
    /// 分段按钮组内的选项。
    #[serde(deserialize_with = "deserialize_theme_radius")]
    pub segment_option: Option<f32>,
    /// 下拉列表中的选项。
    #[serde(deserialize_with = "deserialize_theme_radius")]
    pub select_option: Option<f32>,
    #[serde(deserialize_with = "deserialize_theme_radius")]
    pub toggle: Option<f32>,
    #[serde(deserialize_with = "deserialize_theme_radius")]
    pub track: Option<f32>,
}

fn deserialize_theme_radius<'de, D>(deserializer: D) -> Result<Option<f32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let radius: Option<f64> = serde::Deserialize::deserialize(deserializer)?;
    radius
        .map(|radius| {
            let pixels = radius as f32;
            if radius >= 0.0 && pixels.is_finite() {
                Ok(pixels)
            } else {
                Err(serde::de::Error::invalid_value(
                    serde::de::Unexpected::Float(radius),
                    &"a finite non-negative radius representable as f32",
                ))
            }
        })
        .transpose()
}
