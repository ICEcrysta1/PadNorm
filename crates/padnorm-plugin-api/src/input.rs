//! 实体控件标识、原始输入快照与控件状态。

use std::collections::BTreeMap;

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

/// 实体控件的类别和身份，配置中的按钮选择也使用该类型。
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhysicalControl {
    Button(Button),
    Axis(Axis),
}

impl PhysicalControl {
    /// 只有提供按下状态的输入可用于按钮配置。
    pub fn is_press_source(&self) -> bool {
        match self {
            Self::Button(_) => true,
            Self::Axis(axis) => axis.kind() == AxisKind::Trigger,
        }
    }
}

/// 按钮的按下状态与独立模拟行程。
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

/// 单次原始输入的抽象快照，不携带设备型号、协议报告或输出句柄。
///
/// 不支持的控件不出现在表中，不能用“未按下”代替“不支持”。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RawInputSnapshot {
    pub buttons: BTreeMap<Button, ButtonState>,
    pub axes: BTreeMap<Axis, AxisInput>,
    pub touchpads: [Option<TouchpadState>; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gyro: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accel: Option<[f32; 3]>,
}
