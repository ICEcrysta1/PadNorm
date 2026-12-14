//! 插件清单、配置及宿主与 Lua 插件交换的输入输出数据。
//! 映射处理与会话调度由宿主负责，插件不读取设备报告或直接提交设备事件。

#![forbid(unsafe_code)]

/// 缺少当前语言译文且插件未指定默认语言时使用的语言代码。
pub const DEFAULT_LANGUAGE: &str = "en";

/// 警告保留插件运行，错误拒绝初始化或终止当前插件会话。
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticLevel {
    Warning,
    Error,
}

/// 插件内的稳定控件标识；名称和声明顺序不参与身份判断。
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlId {
    /// 所属插件的固定 GUID。
    pub plugin: String,
    pub id: String,
}

/// 与品牌无关的按键位置及功能；例如三角和 Y 都对应 `North`。
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    South,
    East,
    West,
    North,
    DpadUp,
    DpadRight,
    DpadDown,
    DpadLeft,
    LeftShoulder,
    RightShoulder,
    LeftStick,
    RightStick,
    Back,
    Start,
    Guide,
    Misc1,
    Misc2,
    Misc3,
    Misc4,
    Misc5,
    Misc6,
    Touchpad,
    LeftPaddle1,
    RightPaddle1,
    LeftPaddle2,
    RightPaddle2,
    TouchpadFirstWholeTouch,
    TouchpadFirstWholePress,
    TouchpadFirstLeftTouch,
    TouchpadFirstLeftPress,
    TouchpadFirstRightTouch,
    TouchpadFirstRightPress,
    TouchpadSecondWholeTouch,
    TouchpadSecondWholePress,
    TouchpadSecondLeftTouch,
    TouchpadSecondLeftPress,
    TouchpadSecondRightTouch,
    TouchpadSecondRightPress,
}

/// 轴值的类型，由控件身份决定。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AxisKind {
    Stick,
    Trigger,
}

macro_rules! physical_axes {
    ($($axis:ident => $kind:ident, $name:literal);+ $(;)?) => {
        /// 实体轴的稳定身份，宿主和插件共用。
        #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize)]
        pub enum Axis {
            $(#[serde(rename = $name)] $axis),+
        }

        impl Axis {
            pub const ALL: [Self; [$(stringify!($axis)),+].len()] = [$(Self::$axis),+];

            pub const fn name(self) -> &'static str {
                match self { $(Self::$axis => $name),+ }
            }

            pub const fn kind(self) -> AxisKind {
                match self { $(Self::$axis => AxisKind::$kind),+ }
            }

            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$axis),)+
                    _ => None,
                }
            }
        }
    };
}

physical_axes! {
    LeftStick => Stick, "left_stick";
    RightStick => Stick, "right_stick";
    LeftTrigger => Trigger, "left_trigger";
    RightTrigger => Trigger, "right_trigger";
}

/// 曲线处理前的轴状态。扳机同时提供模拟行程和独立按下位。
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AxisInput {
    Stick(StickInput),
    Trigger(ButtonState),
}

impl AxisInput {
    pub const fn kind(self) -> AxisKind {
        match self {
            Self::Stick(_) => AxisKind::Stick,
            Self::Trigger(_) => AxisKind::Trigger,
        }
    }

    pub fn stick(self) -> Option<StickInput> {
        match self {
            Self::Stick(input) => Some(input),
            Self::Trigger(_) => None,
        }
    }

    pub fn trigger(self) -> Option<ButtonState> {
        match self {
            Self::Trigger(input) => Some(input),
            Self::Stick(_) => None,
        }
    }
}

/// 配置表单可引用的实体控件，插件声明通过 ControlId 单独寻址。
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    Button(Button),
    Axis(Axis),
}

impl Control {
    /// 只有提供按下状态的输入可用于按钮配置。
    pub fn is_press_source(&self) -> bool {
        match self {
            Self::Button(_) => true,
            Self::Axis(axis) => axis.kind() == AxisKind::Trigger,
        }
    }
}

/// 展示文字统一使用以语言代码为键的映射，单语言也只填写对应语言键。
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct LocalizedText(pub std::collections::BTreeMap<String, String>);

impl LocalizedText {
    /// 读取指定语言的非空译文，校验必填语言时使用。
    pub fn translation(&self, language: &str) -> Option<&str> {
        Self::translation_in(&self.0, language)
    }

    /// 当前语言的译文缺失或空白时，直接回退到插件默认语言。
    pub fn get(&self, language: &str, default_language: &str) -> &str {
        Self::resolve(&self.0, language, default_language)
    }

    /// 从借用的语言映射中选择译文，使用与插件声明相同的回退规则。
    pub fn resolve<'a>(
        entries: &'a std::collections::BTreeMap<String, String>,
        language: &str,
        default_language: &str,
    ) -> &'a str {
        Self::translation_in(entries, language)
            .or_else(|| Self::translation_in(entries, default_language))
            .unwrap_or_default()
    }

    fn translation_in<'a>(
        entries: &'a std::collections::BTreeMap<String, String>,
        language: &str,
    ) -> Option<&'a str> {
        entries
            .get(language)
            .map(String::as_str)
            .filter(|text| !Self::is_blank(text))
    }

    pub fn is_empty(&self) -> bool {
        self.0.values().all(|text| Self::is_blank(text))
    }

    fn is_blank(text: &str) -> bool {
        text.trim().is_empty()
    }
}

/// 声明表中的一个注册项，计算行为由外置 Lua 入口提供。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlDeclaration {
    pub id: String,
    pub name: LocalizedText,
    /// 相对插件目录的 PNG 图标路径。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// 插件注册的主题名称与稳定标识，外观由 Lua 的 theme 回调提供。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeDeclaration {
    pub id: String,
    pub name: LocalizedText,
}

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
    pub radii: ThemeRadii,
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

/// 一个插件可以按声明顺序注册多个摇杆、按钮、扳机和主题。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    /// 插件作者声明的固定 GUID，用于插件去重及与在线仓库对应。
    pub guid: String,
    pub name: LocalizedText,
    /// 多语言展示文字的默认语言；省略时使用英语。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_language: Option<String>,
    /// 仅供列表展示，不参与兼容性判断。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    /// 插件作者声明的许可证名称或表达式，供宿主展示。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license: String,
    #[serde(default, skip_serializing_if = "LocalizedText::is_empty")]
    pub description: LocalizedText,
    /// 本地及在线安装需要的相对文件路径，以 manifest.yaml 所在目录为根，不包含服务器信息。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// 插件列表中使用的 PNG logo，路径相对插件目录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    /// 插件自行指定的声明式配置文件，路径相对 manifest.yaml 所在目录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<String>,
    #[serde(default)]
    pub sticks: Vec<ControlDeclaration>,
    #[serde(default)]
    pub buttons: Vec<ControlDeclaration>,
    #[serde(default)]
    pub triggers: Vec<ControlDeclaration>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub themes: Vec<ThemeDeclaration>,
}

/// 插件随附配置声明和默认值，宿主保存用户覆盖值。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub fields: Vec<ConfigField>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ConfigField {
    pub id: String,
    pub name: LocalizedText,
    #[serde(default, skip_serializing_if = "LocalizedText::is_empty")]
    pub description: LocalizedText,
    #[serde(default)]
    pub scope: ConfigScope,
    #[serde(flatten)]
    pub control: ConfigControl,
}

/// 全局字段由插件管理页编辑，绑定字段由映射右栏编辑。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigScope {
    #[default]
    Global,
    Binding,
}

/// 按钮选择保存统一输入身份；不接收键鼠、系统按键或插件注册控件。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ConfigControl {
    Toggle {
        value: bool,
    },
    Slider {
        min: f32,
        max: f32,
        step: f32,
        value: f32,
        #[serde(default)]
        unit: String,
        /// 与同一作用域的下一项普通滑块并排显示。
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pair_with_next: bool,
    },
    Button {
        value: Option<Control>,
    },
}

impl ConfigControl {
    /// 应用符合控件类型、滑块范围和实体控件限制的配置值。
    /// 值不符合约束时返回 false，并保留当前值。
    pub fn apply_value(&mut self, value: &ConfigValue) -> bool {
        match (self, value) {
            (Self::Toggle { value: current }, ConfigValue::Toggle(value)) => *current = *value,
            (
                Self::Slider {
                    min,
                    max,
                    value: current,
                    ..
                },
                ConfigValue::Slider(value),
            ) if (*min..=*max).contains(value) => *current = *value,
            (Self::Button { value: current }, ConfigValue::Button(value))
                if value.as_ref().is_none_or(Control::is_press_source) =>
            {
                current.clone_from(value);
            }
            _ => return false,
        }
        true
    }
}

/// 用户值保持与字段声明独立，Lua 收到布尔值、数字或实体控件表。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum ConfigValue {
    Toggle(bool),
    Slider(f32),
    Button(Option<Control>),
}

impl From<&ConfigControl> for ConfigValue {
    fn from(control: &ConfigControl) -> Self {
        match control {
            ConfigControl::Toggle { value } => Self::Toggle(*value),
            ConfigControl::Slider { value, .. } => Self::Slider(*value),
            ConfigControl::Button { value } => Self::Button(value.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BindingConfig {
    /// 当前采用的映射源，在同一配置与活动层中稳定。
    pub source: String,
    pub values: std::collections::BTreeMap<String, ConfigValue>,
}

/// 单次原始输入的抽象快照，不携带设备型号、协议报告或输出句柄。
///
/// 不支持的控件不出现在表中，不能用“未按下”代替“不支持”。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InputState {
    pub buttons: std::collections::BTreeMap<Button, ButtonState>,
    pub axes: std::collections::BTreeMap<Axis, AxisInput>,
    pub touchpads: [Option<TouchpadState>; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gyro: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accel: Option<[f32; 3]>,
}

/// 按本插件声明 ID 分组的逻辑控件数据。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ControlState<S, T> {
    pub buttons: std::collections::BTreeMap<String, ButtonState>,
    pub sticks: std::collections::BTreeMap<String, S>,
    pub triggers: std::collections::BTreeMap<String, T>,
}

/// 当前映射层送给插件的逻辑状态。
pub type Controls = ControlState<StickInput, ButtonState>;

/// 触摸板当前触点在整板上的归一化坐标，原点在左上角。
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TouchpadContact {
    /// 一次接触期间保持不变，换指时可据此重建运动基线。
    pub id: u32,
    pub x: f32,
    pub y: f32,
    /// 后端原样上报的压力，部分设备仅有接触时的固定值。
    pub pressure: f32,
}

/// 支持但未接触的板仍存在。槽位不随其他手指抬起而重排。
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TouchpadState {
    pub fingers: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pressed: Option<bool>,
    pub contacts: [Option<TouchpadContact>; 2],
}

/// 插件输入的共同结构，宿主可共享原始输入和已解析的绑定数据。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(bound(deserialize = "R: serde::Deserialize<'de>, C: serde::Deserialize<'de>"))]
pub struct InputFrameData<R, C> {
    pub raw: R,
    pub controls: Controls,
    /// 管道携带选中绑定；Lua 将其挂到对应控件的 `config` 与 `binding_source`。
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub binding_config: std::collections::BTreeMap<String, C>,
}

impl<R: Default, C> Default for InputFrameData<R, C> {
    fn default() -> Self {
        Self {
            raw: R::default(),
            controls: Controls::default(),
            binding_config: std::collections::BTreeMap::new(),
        }
    }
}

/// 一次调用提供实体输入及映射层送给本插件的逻辑输入。
pub type InputFrame = InputFrameData<InputState, BindingConfig>;

/// 会话基线重建与普通输入边沿分开传递；两者都会取消旧异步任务。
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetReason {
    Session,
    InputChanged,
}

/// 摇杆贡献可叠加到实体坐标或替换坐标，宿主对合成位置应用轴设置。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StickMix {
    #[default]
    Add,
    Replace,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StickContribution {
    pub position: [f64; 2],
    pub mix: StickMix,
}

/// 完整贡献帧；按钮为 OR，扳机绝对值取最大值后再加增量。
pub type OutputFrame = ControlState<StickContribution, TriggerContribution>;

/// 绝对行程使用 0..=255，增量采用同一单位；合成行程进入宿主扳机处理。
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TriggerContribution {
    pub pressed: bool,
    pub value: u8,
    pub delta: f64,
}

/// 按钮的期望按下状态与独立模拟行程。
///
/// `pressed` 与 `value` 相互独立：例如扳机尚未达到按下阈值时，仍可具有非零行程。
/// 普通数字按钮通常使用行程 0 或 255；扳机使用完整的 0..=255 行程。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ButtonState {
    /// 是否按下，不从模拟行程隐式推导。
    pub pressed: bool,
    /// 模拟行程，0 表示无行程，255 表示满行程。
    pub value: u8,
}

/// 核心解码后的摇杆坐标，不包含设备报告或协议位宽。
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StickInput {
    /// X、Y 坐标，分别位于 -1..=1，0 表示中立。
    ///
    /// X 正向为右，Y 正向为上；宿主在协议边界统一方向。
    /// 方形摇杆角落的径向距离可以超过 1，不能按单位圆提前裁剪。
    pub position: [f64; 2],
}

/// 摇杆输出在协议量化后仍须遵守的边界。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StickBoundary {
    /// 每个分量分别位于 -1..=1，保留方形角落。
    Square,
    /// 两个分量的径向距离不超过 1。
    Circle,
}

/// 归一化坐标编码为协议整数时的量化方式。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Quantization {
    /// 舍入到最近整数，保留通常的坐标精度。
    Nearest,
    /// 向中立位置截断，避免边界坐标因舍入而越界。
    TowardCenter,
}

/// 经宿主处理的轴状态，按同一个轴身份交给输出协议。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AxisOutput {
    Stick(StickOutput),
    Trigger(ButtonState),
}

/// 映射后的摇杆输出，由虚拟设备按目标协议精度编码。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickOutput {
    /// 有限的归一化 X、Y 坐标；X 正向为右，Y 正向为上。
    pub position: [f64; 2],
    /// 输出坐标及协议量化结果必须满足的边界。
    pub boundary: StickBoundary,
    /// 协议编码使用的量化方式，量化结果仍需满足 `boundary`。
    pub quantization: Quantization,
}
