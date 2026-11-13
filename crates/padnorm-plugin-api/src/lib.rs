//! 插件与内置处理器共用的输入、输出及生命周期契约。
//!
//! Lua 插件使用本包定义的数据帧，不读取设备报告或直接提交设备事件。
//! 内置单信号处理器使用 Processor；插件会话由宿主负责调度、输出合并与协议编码。

#![forbid(unsafe_code)]

use std::time::Duration;

/// 警告保留插件运行，错误拒绝初始化或终止当前插件会话。
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticLevel {
    Warning,
    Error,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Diagnostic {
    /// 已知时记录插件 GUID，供宿主将运行诊断归入对应条目。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    pub level: DiagnosticLevel,
    pub message: String,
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
    Select,
    Start,
    Home,
    Microphone,
    TouchpadClick,
    LeftFunction,
    RightFunction,
    LeftPaddle,
    RightPaddle,
    Plugin(ControlId),
}

/// 实体左右摇杆与插件声明的逻辑摇杆共用身份类型。
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stick {
    Left,
    Right,
    Plugin(ControlId),
}

/// 实体左右扳机与插件声明的逻辑扳机共用身份类型。
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Left,
    Right,
    Plugin(ControlId),
}

/// 宿主枚举的统一输入项；插件项不会成为物理报告中的新字段。
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    Button(Button),
    Stick(Stick),
    Trigger(Trigger),
}

/// 展示文字可使用普通字符串，或以语言代码为键的映射。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum LocalizedText {
    Plain(String),
    Languages(std::collections::BTreeMap<String, String>),
}

impl LocalizedText {
    /// 缺失或空白的译文依次回退到英语、插件默认语言。
    pub fn get(&self, language: &str, default_language: &str) -> &str {
        match self {
            Self::Plain(text) => text,
            Self::Languages(texts) => [language, "en", default_language]
                .into_iter()
                .filter_map(|language| texts.get(language))
                .find(|text| !text.trim().is_empty())
                .map_or("", String::as_str),
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::Plain(text) => text.is_empty(),
            Self::Languages(texts) => texts.values().all(String::is_empty),
        }
    }
}

impl Default for LocalizedText {
    fn default() -> Self {
        Self::Plain(String::new())
    }
}

impl From<String> for LocalizedText {
    fn from(text: String) -> Self {
        Self::Plain(text)
    }
}

impl From<&str> for LocalizedText {
    fn from(text: &str) -> Self {
        Self::Plain(text.to_owned())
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

/// 一个插件可以按声明顺序注册多个摇杆、按钮和扳机。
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
}

/// 配置声明与当前值由插件随附，宿主只编辑已声明的字段。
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
    #[serde(flatten)]
    pub control: ConfigControl,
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
    },
    Button {
        value: Option<Control>,
    },
}

/// 单次原始输入的抽象快照，不携带设备型号、协议报告或输出句柄。
///
/// 不支持的控件不出现在表中，不能用“未按下”代替“不支持”。
/// 插件注册项在产生实际状态之前也不出现在快照中。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InputState {
    pub buttons: std::collections::BTreeMap<Button, ButtonState>,
    pub sticks: std::collections::BTreeMap<Stick, StickInput>,
    pub triggers: std::collections::BTreeMap<Trigger, ButtonState>,
}

/// 本插件声明 ID 对应的逻辑状态；不携带品牌和注册序号。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Controls {
    pub buttons: std::collections::BTreeMap<String, ButtonState>,
    pub sticks: std::collections::BTreeMap<String, StickInput>,
    pub triggers: std::collections::BTreeMap<String, ButtonState>,
}

/// 一次调用同时提供实体输入和当前映射层送给本插件的逻辑输入。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InputFrame {
    pub raw: InputState,
    pub controls: Controls,
}

/// 会话基线重建与普通输入边沿分开传递；两者都会取消旧异步任务。
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetReason {
    Session,
    InputChanged,
}

/// 摇杆贡献可叠加到当前输入，也可直接替换为插件计算的位置。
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
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OutputFrame {
    pub buttons: std::collections::BTreeMap<String, ButtonState>,
    pub sticks: std::collections::BTreeMap<String, StickContribution>,
    pub triggers: std::collections::BTreeMap<String, TriggerContribution>,
}

/// 绝对行程使用 0..=255，增量采用同一单位；宿主在编码处限制边界。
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

/// 处理器产生的摇杆期望输出，由核心按目标协议精度编码。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickOutput {
    /// 有限的归一化 X、Y 坐标；X 正向为右，Y 正向为上。
    pub position: [f64; 2],
    /// 输出坐标及协议量化结果必须满足的边界。
    pub boundary: StickBoundary,
    /// 首次协议编码使用的量化方式；核心仍须保证编码结果满足 `boundary`。
    pub quantization: Quantization,
}

mod sealed {
    pub trait Input {}
    pub trait Output {}

    impl Input for super::ButtonState {}
    impl Input for super::StickInput {}
    impl Output for super::ButtonState {}
    impl Output for super::StickOutput {}
}

/// 统一处理入口允许的输入，仅限 [`ButtonState`] 和 [`StickInput`]。
///
/// 插件不能自定义另一套输入结构：
///
/// ```compile_fail
/// use padnorm_plugin_api::Input;
///
/// struct CustomInput;
/// impl Input for CustomInput {}
/// ```
pub trait Input: sealed::Input {}

impl Input for ButtonState {}
impl Input for StickInput {}

/// 统一处理入口允许的输出，仅限 [`ButtonState`] 和 [`StickOutput`]。
///
/// 插件不能自定义另一套输出结构：
///
/// ```compile_fail
/// use padnorm_plugin_api::Output;
///
/// struct CustomOutput;
/// impl Output for CustomOutput {}
/// ```
pub trait Output: sealed::Output {}

impl Output for ButtonState {}
impl Output for StickOutput {}

/// 内置处理器和插件适配器共用的处理与复位入口。
///
/// 输入、输出由固定类型集合约束，允许按钮生成摇杆值等跨类型转换。
/// 宿主为每个绑定创建独立实例，在同一映射线程调用；`Send` 只允许转移实例所有权，
/// 不要求或允许宿主并发调用同一实例。
pub trait Processor: Default + Send {
    /// 稳定的唯一处理器标识，供配置引用，不随显示名称改变。
    const ID: &'static str;

    /// 面向用户显示的处理器名称。
    const NAME: &'static str;

    /// 由宿主在处理前解析并校验的具名配置类型。
    ///
    /// 插件应拒绝未知配置字段，逐报告处理不执行配置解析或文件读取。
    type Config: serde::de::DeserializeOwned;

    /// 本处理器接受的统一输入类型。
    type Input: Input;

    /// 本处理器返回的统一输出类型。
    type Output: Output;

    /// 在启用或替换配置前校验参数；失败时不得替换当前有效配置。
    fn validate_config(config: &Self::Config) -> std::io::Result<()>;

    /// 计算本次期望状态，不直接发送设备或操作系统事件。
    ///
    /// `now` 是宿主提供的单调经过时间，不是系统日期；同一实例内不得倒退。
    /// 处理器不得依赖实际调用次数计时，也不得在此读取配置或执行阻塞 I/O。
    fn process(&mut self, input: Self::Input, config: &Self::Config, now: Duration)
    -> Self::Output;

    /// 清除锁存、连发等运行状态，并以 `baseline` 建立输入边沿基线。
    ///
    /// 已按住的基线不能被误判成一次新的按下；宿主切层、替换配置或停用绑定时调用。
    /// 复位不生成输出，旧的持续输出由宿主统一释放。
    fn reset(&mut self, baseline: Self::Input);
}
