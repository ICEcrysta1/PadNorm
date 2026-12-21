//! Lua 主题回调返回的完整外观覆盖。

/// 主题只覆盖提供的外观字段，省略项继承宿主默认值。RGB 使用 0xRRGGBB 整数。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeAppearance {
    /// 窗口、工作区、输入框和菜单背景。
    pub background: Option<u32>,
    /// 侧栏和内容面板背景。
    pub panel: Option<u32>,
    /// 面板外框、聚焦描边、分栏拖动线和滚动条滑块。
    pub outline: Option<u32>,
    /// 控件默认描边、分隔线和滑条未填充部分。
    pub outline_secondary: Option<u32>,
    /// 主要文字和高亮图标。
    pub foreground: Option<u32>,
    /// 辅助文字、占位提示、未选中项的文字和图标。
    pub foreground_secondary: Option<u32>,
    /// 选中项背景，以及图标按钮和下拉框的悬浮背景。
    pub control: Option<u32>,
    /// 导航、折叠分组、列表项和可选择按钮的悬浮背景。
    pub control_hover: Option<u32>,
    /// 开启时的开关轨道、滑条填充、响应曲线和选中的映射连接线。
    pub accent: Option<u32>,
    /// 开关打开且可操作时的滑块颜色。
    pub active_thumb: Option<u32>,
    /// 手柄图中不可用的轴图标。
    pub axis_inactive: Option<u32>,
    /// 可用的成功色按钮背景和高电量填充。
    pub success: Option<u32>,
    /// 成功色按钮的未激活背景。
    pub success_inactive: Option<u32>,
    /// 成功状态图标的描边。
    pub success_icon: Option<u32>,
    /// 成功状态文字、电量与性能读数。
    pub success_text: Option<u32>,
    /// 危险操作按钮高亮描边、低电量填充和待删除曲线点。
    pub danger: Option<u32>,
    /// 危险操作按钮的默认描边。
    pub danger_inactive: Option<u32>,
    /// 错误状态图标的描边。
    pub danger_icon: Option<u32>,
    /// 错误提示文字和危险菜单项文字。
    pub danger_text: Option<u32>,
    /// 警告文字与图标、未保存标记和曲线死区提示。
    pub warning: Option<u32>,
    /// 未选中的映射连接线。
    pub mapping_line: Option<u32>,
    /// 手柄图中映射图标的中性前景，下拉列表中的中性前景跟随文字。
    pub mapping_icon_foreground: Option<u32>,
    /// 主手柄 SVG 底图的轮廓、填充与符号。
    pub controller_foreground: Option<u32>,
    /// 主手柄基础外发光。
    pub controller_glow: Option<u32>,
    /// 主手柄内发光。
    pub controller_inner_glow: Option<u32>,
    /// 手柄选区静态填充，透明度由绘制层控制。
    pub controller_fill: Option<u32>,
    /// 主手柄动态流光。
    pub controller_flow: Option<u32>,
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
    /// 分组箭头旋转与内容展开、收起共用同一进度，时长为 0 时立即切换。
    pub collapse_duration_ms: Option<u32>,
    pub collapse_easing: Option<Easing>,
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
    /// 控件和面板外框。
    #[serde(deserialize_with = "deserialize_theme_radius")]
    pub control: Option<f32>,
    /// 分段控件内的选项。
    #[serde(deserialize_with = "deserialize_theme_radius")]
    pub segment: Option<f32>,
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
