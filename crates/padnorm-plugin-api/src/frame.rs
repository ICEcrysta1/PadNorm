//! 插件收到的输入帧、绑定来源和返回的输出贡献。

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::ButtonState;
use crate::ConfigValues;
use crate::RawInputSnapshot;
use crate::StickInput;

/// 按本插件声明 ID 分组的逻辑控件数据。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ControlMap<S, T> {
    pub buttons: BTreeMap<String, ButtonState>,
    pub sticks: BTreeMap<String, S>,
    pub triggers: BTreeMap<String, T>,
}

/// 当前映射层送给插件的逻辑状态。
pub type InputControls = ControlMap<StickInput, ButtonState>;

/// 当前选中的局部绑定。没有生效来源时，控件 ID 不出现在绑定表中。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ActiveBinding {
    pub source: String,
    pub config: ConfigValues,
}

/// 同一次采样的原始输入由各插件共享，绑定数据由同一配置下的各帧共享。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InputFrame {
    pub raw: Arc<RawInputSnapshot>,
    pub controls: InputControls,
    pub bindings: BTreeMap<String, Arc<ActiveBinding>>,
}

/// 首次输入或绑定来源交接时复位，普通按键边沿不触发复位。
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetReason {
    Session,
    BindingSourceChanged,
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
pub type OutputFrame = ControlMap<StickContribution, TriggerContribution>;

/// 绝对行程使用 0..=255，增量采用同一单位；合成行程进入宿主扳机处理。
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TriggerContribution {
    pub pressed: bool,
    pub value: u8,
    pub delta: f64,
}
