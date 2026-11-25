//! 统一手柄配置；磁盘编辑与热加载使用同一入口。

use crate::mapping::gamepad::{
    ButtonBinding, GamepadButton, StickConfig, Target, TouchpadAction, TouchpadSide, TriggerConfig,
    controls::{
        axes::{CurveParameters, validate_deadzones},
        touchpad::{TouchpadConfig, TouchpadRegionConfig},
    },
    device::models::DeviceDefinition,
    outputs,
};
use crate::plugins::Registry;
use padnorm_plugin_api::{BindingConfig, ConfigControl, ConfigField, ConfigValue, ControlId};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PluginSlot {
    Button(usize),
    Stick(usize),
    Trigger(usize),
}

impl PluginSlot {
    pub(crate) fn touchpad(side: TouchpadSide, action: TouchpadAction) -> Self {
        Self::Button(
            GamepadButton::COUNT
                + usize::from(side == TouchpadSide::Right) * 2
                + usize::from(action == TouchpadAction::Press),
        )
    }

    pub(crate) fn key(self) -> String {
        match self {
            Self::Button(index) => GamepadButton::ALL.get(index).map_or_else(
                || {
                    [
                        "touchpad_left_touch",
                        "touchpad_left_press",
                        "touchpad_right_touch",
                        "touchpad_right_press",
                    ][index - GamepadButton::COUNT]
                        .into()
                },
                |button| format!("button_{}", button.name()),
            ),
            Self::Stick(0) => "left_stick".into(),
            Self::Stick(_) => "right_stick".into(),
            Self::Trigger(0) => "left_trigger".into(),
            Self::Trigger(_) => "right_trigger".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PluginOverride {
    pub(crate) target: ControlId,
    pub(crate) values: BTreeMap<String, ConfigValue>,
}

pub(crate) type PluginOverrides = BTreeMap<String, PluginOverride>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Layer {
    #[serde(default)]
    pub(crate) buttons: BTreeMap<GamepadButton, ButtonBinding>,
    #[serde(default)]
    pub(crate) left_stick: StickConfig,
    #[serde(default)]
    pub(crate) right_stick: StickConfig,
    #[serde(default)]
    pub(crate) left_trigger: TriggerConfig,
    #[serde(default)]
    pub(crate) right_trigger: TriggerConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) touchpad: Option<TouchpadConfig>,
    #[serde(default)]
    plugin_config: PluginOverrides,
}

impl Layer {
    pub(crate) fn plugin_config(&self) -> &PluginOverrides {
        &self.plugin_config
    }

    pub(crate) fn plugin_config_mut(&mut self) -> &mut PluginOverrides {
        &mut self.plugin_config
    }

    pub(crate) fn plugin_target(&self, slot: PluginSlot, registry: &Registry) -> Option<ControlId> {
        self.plugin_target_with_registry(slot, Some(registry))
    }

    fn plugin_target_with_registry(
        &self,
        slot: PluginSlot,
        registry: Option<&Registry>,
    ) -> Option<ControlId> {
        Some(match slot {
            PluginSlot::Stick(0) => self.left_stick().plugin?.key_with_registry(registry),
            PluginSlot::Stick(_) => self.right_stick().plugin?.key_with_registry(registry),
            PluginSlot::Trigger(0) => self.left_trigger().plugin?.key_with_registry(registry),
            PluginSlot::Trigger(_) => self.right_trigger().plugin?.key_with_registry(registry),
            PluginSlot::Button(index) => {
                let target = self.explicit_binding(index)?.target;
                let Target::Plugin { plugin } = target else {
                    return None;
                };
                plugin.key_with_registry(registry)
            }
        })
    }

    pub(crate) fn plugin_fields<'a>(
        &'a self,
        slot: PluginSlot,
        target: &ControlId,
        registry: &'a Registry,
    ) -> impl Iterator<Item = ConfigField> + use<'a> {
        self.plugin_controls(slot, target, registry)
            .map(|(field, control)| ConfigField {
                control,
                ..field.clone()
            })
    }

    fn plugin_controls<'a>(
        &'a self,
        slot: PluginSlot,
        target: &ControlId,
        registry: &'a Registry,
    ) -> impl Iterator<Item = (&'a ConfigField, ConfigControl)> + use<'a> {
        let overrides = self
            .plugin_config()
            .get(&slot.key())
            .filter(|entry| &entry.target == target);
        registry.local_fields(&target.plugin).map(move |field| {
            let mut control = field.control.clone();
            if let Some(value) = overrides.and_then(|entry| entry.values.get(&field.id)) {
                crate::plugins::apply_config_value(&mut control, value);
            }
            (field, control)
        })
    }

    pub(crate) fn binding_config(
        &self,
        slot: PluginSlot,
        target: &ControlId,
        registry: &Registry,
    ) -> BindingConfig {
        BindingConfig {
            source: slot.key(),
            values: self
                .plugin_controls(slot, target, registry)
                .map(|(field, control)| (field.id.clone(), ConfigValue::from(&control)))
                .collect(),
        }
    }

    pub(crate) fn set_plugin_value(
        &mut self,
        slot: PluginSlot,
        target: ControlId,
        id: String,
        value: ConfigValue,
        registry: &Registry,
    ) {
        if self.plugin_target(slot, registry).as_ref() != Some(&target) {
            return;
        }
        let Some(field) = registry
            .local_fields(&target.plugin)
            .find(|field| field.id == id)
        else {
            return;
        };
        let mut control = field.control.clone();
        if !crate::plugins::apply_config_value(&mut control, &value) {
            return;
        }
        let key = slot.key();
        let config = self.plugin_config_mut();
        let previous = config.get(&key).filter(|entry| entry.target == target);
        let mut values = previous.map_or_else(BTreeMap::new, |entry| entry.values.clone());
        if control == field.control {
            values.remove(&id);
        } else {
            values.insert(id, value);
        }
        if values.is_empty() {
            config.remove(&key);
        } else {
            config.insert(key, PluginOverride { target, values });
        }
    }

    pub(crate) fn for_device(device: &DeviceDefinition) -> Self {
        Self {
            buttons: device
                .input_buttons
                .iter()
                .copied()
                .filter(|button| *button != GamepadButton::TouchpadClick)
                .map(|button| (button, ButtonBinding::identity(button)))
                .collect(),
            left_stick: StickConfig::default(),
            right_stick: StickConfig::default(),
            left_trigger: TriggerConfig::default(),
            right_trigger: TriggerConfig::default(),
            touchpad: device
                .input_buttons
                .contains(&GamepadButton::TouchpadClick)
                .then(TouchpadConfig::default),
            plugin_config: BTreeMap::new(),
        }
    }

    fn validate_for_device(&self, device: &DeviceDefinition) -> io::Result<()> {
        let has_touchpad = device.input_buttons.contains(&GamepadButton::TouchpadClick);
        if self.touchpad.is_some() != has_touchpad {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_mapping_touchpad_capability),
            ));
        }
        for button in device
            .input_buttons
            .iter()
            .filter(|&&button| button != GamepadButton::TouchpadClick)
        {
            let binding = self.buttons.get(button).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(err_mapping_missing_button, button = button),
                )
            })?;
            binding.validate()?;
            binding
                .target
                .validate_for_device(device, i18n!(err_mapping_target_button))?;
        }
        for button in self.buttons.keys() {
            if *button == GamepadButton::TouchpadClick || !device.input_buttons.contains(button) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(err_mapping_source_button, device.name, button = button),
                ));
            }
        }
        for binding in self
            .touchpad
            .iter()
            .flat_map(TouchpadConfig::bindings)
            .flatten()
        {
            binding.validate()?;
            binding
                .target
                .validate_for_device(device, i18n!(err_mapping_touchpad_target))?;
        }
        self.left_stick.validate()?;
        self.right_stick.validate()?;
        self.left_trigger.validate()?;
        self.right_trigger.validate()?;
        Ok(())
    }

    fn explicit_binding(&self, index: usize) -> Option<ButtonBinding> {
        if let Some(button) = GamepadButton::ALL.get(index) {
            self.buttons.get(button).copied()
        } else {
            self.touchpad.as_ref()?.bindings()[index - GamepadButton::COUNT]
        }
    }

    pub(crate) fn source_binding(&self, index: usize) -> Option<ButtonBinding> {
        self.explicit_binding(index).or_else(|| {
            let click = GamepadButton::TouchpadClick;
            (self.touchpad.is_some()
                && [
                    click.index(),
                    GamepadButton::COUNT + 1,
                    GamepadButton::COUNT + 3,
                ]
                .contains(&index))
            .then(|| ButtonBinding::identity(click))
        })
    }

    pub(crate) fn binding(&self, button: GamepadButton) -> Option<&ButtonBinding> {
        self.buttons.get(&button)
    }

    pub(crate) fn binding_mut(&mut self, button: GamepadButton) -> Option<&mut ButtonBinding> {
        self.buttons.get_mut(&button)
    }

    pub(crate) fn touchpad(&self) -> Option<&TouchpadConfig> {
        self.touchpad.as_ref()
    }

    pub(crate) fn touchpad_mut(&mut self) -> Option<&mut TouchpadConfig> {
        self.touchpad.as_mut()
    }

    pub(crate) fn left_stick(&self) -> &StickConfig {
        &self.left_stick
    }
    pub(crate) fn left_stick_mut(&mut self) -> &mut StickConfig {
        &mut self.left_stick
    }

    pub(crate) fn right_stick(&self) -> &StickConfig {
        &self.right_stick
    }
    pub(crate) fn right_stick_mut(&mut self) -> &mut StickConfig {
        &mut self.right_stick
    }

    pub(crate) fn left_trigger(&self) -> &TriggerConfig {
        &self.left_trigger
    }
    pub(crate) fn left_trigger_mut(&mut self) -> &mut TriggerConfig {
        &mut self.left_trigger
    }

    pub(crate) fn right_trigger(&self) -> &TriggerConfig {
        &self.right_trigger
    }
    pub(crate) fn right_trigger_mut(&mut self) -> &mut TriggerConfig {
        &mut self.right_trigger
    }
}

/// 四层使用相同的设备配置结构，序号固定为0、1、2、3。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Profile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) device: Option<String>,
    pub(crate) layers: [Layer; 4],
}

impl Profile {
    pub(crate) fn for_device(device: &DeviceDefinition) -> Self {
        let mut profile = Self {
            device: None,
            layers: std::array::from_fn(|_| Layer::for_device(device)),
        };
        profile.identify_device(device);
        profile
    }

    /// 统一配置所属型号。
    pub(super) fn identify_device(&mut self, device: &DeviceDefinition) {
        self.device = Some(device.id.to_owned());
    }

    /// 与 Settings::repair 一视同仁：松散解析损坏 YAML，把能识别的层/绑定/轴/触摸板/插件
    /// 配置捡回到设备默认骨架，认不出的用默认；整体校验失败返回 Err，交由上层退最后好版本。
    pub(crate) fn repair(content: &str, device: &DeviceDefinition) -> io::Result<Self> {
        use serde_json::Value;
        // 复用 parse_for_device 的 SourceValue 预处理：按原文恢复未加引号标量
        // （keyboard: n、turbo: yes、invert_y: on 等 YAML 1.1 写法）、过滤不兼容字段，
        // 再逐字段抢救到默认骨架，避免手改常见的无引号写法被整条打回默认。
        let mut root: SourceValue = serde_saphyr::from_str(content).map_err(io::Error::other)?;
        if let Some(layers) = root.get_mut("layers").and_then(SourceValue::sequence_mut) {
            for layer in layers {
                filter_layer(layer, content, device);
            }
        }
        let root = root.into_value();
        let mut profile = Self::for_device(device);
        if let Some(layers) = root.get("layers").and_then(Value::as_array) {
            for (index, layer_value) in layers.iter().enumerate().take(4) {
                let layer = &mut profile.layers[index];
                if let Some(buttons) = layer_value.get("buttons").and_then(Value::as_object) {
                    for (name, binding_value) in buttons {
                        if let Some(button) = GamepadButton::ALL
                            .iter()
                            .copied()
                            .find(|button| button.name() == name)
                            && button != GamepadButton::TouchpadClick
                            && device.input_buttons.contains(&button)
                            && let Ok(binding) =
                                serde_json::from_value::<ButtonBinding>(binding_value.clone())
                            && binding.validate().is_ok()
                            && binding
                                .target
                                .validate_for_device(device, i18n!(err_mapping_target_button))
                                .is_ok()
                        {
                            layer.buttons.insert(button, binding);
                        }
                    }
                }
                if let Some(value) = layer_value.get("left_stick")
                    && let Ok(stick) = serde_json::from_value::<StickConfig>(value.clone())
                    && stick.validate().is_ok()
                {
                    layer.left_stick = stick;
                }
                if let Some(value) = layer_value.get("right_stick")
                    && let Ok(stick) = serde_json::from_value::<StickConfig>(value.clone())
                    && stick.validate().is_ok()
                {
                    layer.right_stick = stick;
                }
                if let Some(value) = layer_value.get("left_trigger")
                    && let Ok(trigger) = serde_json::from_value::<TriggerConfig>(value.clone())
                    && trigger.validate().is_ok()
                {
                    layer.left_trigger = trigger;
                }
                if let Some(value) = layer_value.get("right_trigger")
                    && let Ok(trigger) = serde_json::from_value::<TriggerConfig>(value.clone())
                    && trigger.validate().is_ok()
                {
                    layer.right_trigger = trigger;
                }
                if device.input_buttons.contains(&GamepadButton::TouchpadClick)
                    && let Some(value) = layer_value.get("touchpad")
                    && let Ok(touchpad) = serde_json::from_value::<TouchpadConfig>(value.clone())
                {
                    layer.touchpad = Some(touchpad);
                }
                if let Some(value) = layer_value.get("plugin_config")
                    && let Ok(config) = serde_json::from_value::<PluginOverrides>(value.clone())
                {
                    *layer.plugin_config_mut() = config;
                }
            }
        }
        profile.identify_device(device);
        profile.validate_for_device(device)?;
        Ok(profile)
    }

    pub(crate) fn parse_for_device(content: &str, device: &DeviceDefinition) -> io::Result<Self> {
        // 单遍解析同时携带类型值、来源跨度与显式标签，过滤后再转交现有类型。
        let mut root: SourceValue = serde_saphyr::from_str(content).map_err(io::Error::other)?;
        if let Some(layers) = root.get_mut("layers").and_then(SourceValue::sequence_mut) {
            for layer in layers {
                filter_layer(layer, content, device);
            }
        }
        let mut profile: Self =
            serde_json::from_value(root.into_value()).map_err(io::Error::other)?;
        profile.identify_device(device);
        for layer in &mut profile.layers {
            for button in device.input_buttons {
                if *button != GamepadButton::TouchpadClick {
                    layer
                        .buttons
                        .entry(*button)
                        .or_insert_with(|| ButtonBinding::identity(*button));
                }
            }
            if device.input_buttons.contains(&GamepadButton::TouchpadClick)
                && layer.touchpad.is_none()
            {
                layer.touchpad = Some(TouchpadConfig::default());
            }
        }
        profile.validate_for_device(device)?;
        Ok(profile)
    }

    pub(crate) fn validate_for_device(&self, device: &DeviceDefinition) -> io::Result<()> {
        for (index, layer) in self.layers.iter().enumerate() {
            layer.validate_for_device(device)?;
            let duplicate =
                if !distinct_axis_plugins(layer.left_stick.plugin, layer.right_stick.plugin) {
                    Some(i18n!(ui_stick))
                } else if !distinct_axis_plugins(
                    layer.left_trigger.plugin,
                    layer.right_trigger.plugin,
                ) {
                    Some(i18n!(ui_trigger))
                } else {
                    None
                };
            if let Some(axis) = duplicate {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(
                        err_mapping_duplicate_axis_plugin,
                        index = index,
                        axis = axis
                    ),
                ));
            }
            let bindings = device
                .input_buttons
                .iter()
                .filter_map(|button| layer.binding(*button).copied())
                .chain(
                    layer
                        .touchpad()
                        .into_iter()
                        .flat_map(|touchpad| touchpad.bindings().into_iter().flatten()),
                );
            for binding in bindings {
                if let Target::System { system } = binding.target
                    && system.layer() == index
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        i18n!(err_mapping_self_shift, index = index, system = system),
                    ));
                }
            }
        }
        Ok(())
    }

    /// 三方字段合并：以 base 为草稿起始基线，把 ours（草稿）相对 base 改过的字段
    /// 叠加到 theirs（磁盘当前版）上，草稿未触碰的字段保留磁盘值；双方改同一字段时草稿赢。
    /// 按配置类型选择最小的独立修改单位，包括整个目标、单个配置值及整组控制点。
    pub(crate) fn merge_three_way(base: &Self, ours: &Self, theirs: &Self) -> Self {
        Self {
            device: apply_draft_diff(&base.device, &ours.device, &theirs.device),
            layers: std::array::from_fn(|index| {
                merge_layer(
                    &base.layers[index],
                    &ours.layers[index],
                    &theirs.layers[index],
                )
            }),
        }
    }

    pub(crate) fn to_yaml(&self) -> io::Result<String> {
        let yaml = serde_saphyr::to_string(self).map_err(io::Error::other)?;
        Ok(format!(
            "# device 标识配置所属的手柄型号。\n\
# layers 按顺序配置0、1、2、3层，默认使用0层。\n\
# target 使用 {{gamepad: south}}、{{keyboard: w}}、{{mouse: left}} 或 {{system: shift1}}。\n\
# 插件按钮使用 {{plugin: {{plugin: 插件GUID, id: 按钮ID}}}}，只能引用能力声明中已注册的buttons项。\n\
# 手柄目标必须属于当前型号；各层禁止映射到自身的Shift。\n\
# Shift复用toggle：false按住生效，true再次按下解除；后激活的Shift优先，解除后返回仍生效的上一层。\n\
# Shift不支持连发；保存后自动加载，无效修改不会替换当前配置。\n\
# pass_through_shift: true 时，Shift生效期间也将触发Shift的输入交给目标层映射。\n\
# buttons 管理触摸板以外的普通源键；多个源键可指向同一目标。\n\
# 同层左右摇杆或左右扳机轴不能引用同一个插件控件。\n\
# touchpad.left / right 分别设置touch（轻触）与press（按压），null保留原始输入。\n\
# 轻触映射保持到手指离开，按压期间仅执行press。\n\
# turbo_interval_ms 是连发完整周期（毫秒），按下/释放各占一半。\n\
# turbo_jitter_ms 默认为0；每周期在基础周期±偏移内独立采样，例如100±10为90–110ms。\n\
# toggle 为按一下保持、再次按下释放；普通输出可与turbo同时启用。\n\
# inner_deadzone / outer_deadzone 是0..100的百分比边界，内界必须小于外界。\n\
# 曲线：linear（线性）、ease_in（平方）、ease_out（平方根）。\n\
# 摇杆按径向距离处理；circular可将输出约束到单位圆。\n\
# actuation: null 使用DS原始扳机按下位或Xbox标准阈值30；数字为处理后行程百分比。\n\
# quick_trigger首次触发后回松即释放、再次压下即触发，回到内死区重置。\n\
# output_mode: analog保留连续行程，digital按触发状态输出0/255。\n\
# 切换模式扳机锁存首次按下行程；相反十字方向互相抵消。\n{yaml}"
        ))
    }
}

/// 草稿未动时保留磁盘值；同一修改单位内冲突时采用草稿值。
fn apply_draft_diff<T: Clone + PartialEq>(base: &T, ours: &T, theirs: &T) -> T {
    if base == ours {
        theirs.clone()
    } else {
        ours.clone()
    }
}

/// 仅在合并破坏同组约束时退回合法草稿，其他修改单位不受影响。
fn valid_pair<A: Copy, B: Copy>(
    merged: (A, B),
    ours: (A, B),
    valid: impl Fn(A, B) -> bool,
) -> (A, B) {
    if !valid(merged.0, merged.1) && valid(ours.0, ours.1) {
        ours
    } else {
        merged
    }
}

fn distinct_axis_plugins<T: Eq>(left: Option<T>, right: Option<T>) -> bool {
    left.is_none() || left != right
}

/// 字段默认按完整值比较，独立的子字段可指定合并方法。结构体新增字段时须明确其规则。
macro_rules! merge_fields {
    ($kind:ident, $base:ident, $ours:ident, $theirs:ident; $($field:ident $(=> $merge:expr)?),+ $(,)?) => {
        $kind {
            $($field: merge_fields!(@value &$base.$field, &$ours.$field, &$theirs.$field $(, $merge)?),)+
        }
    };
    (@value $base:expr, $ours:expr, $theirs:expr, $merge:expr) => {
        ($merge)($base, $ours, $theirs)
    };
    (@value $base:expr, $ours:expr, $theirs:expr) => {
        apply_draft_diff($base, $ours, $theirs)
    };
}

fn merge_entries<K: Ord + Clone, V>(
    base: &BTreeMap<K, V>,
    ours: &BTreeMap<K, V>,
    theirs: &BTreeMap<K, V>,
    merge: impl Fn(&K, Option<&V>, Option<&V>, Option<&V>) -> Option<V>,
) -> BTreeMap<K, V> {
    let keys: BTreeSet<_> = ours.keys().chain(theirs.keys()).collect();
    keys.into_iter()
        .filter_map(|key| {
            merge(key, base.get(key), ours.get(key), theirs.get(key))
                .map(|value| (key.clone(), value))
        })
        .collect()
}

fn merge_optional<T: Clone + PartialEq>(
    base: &Option<T>,
    ours: &Option<T>,
    theirs: &Option<T>,
    merge: impl FnOnce(&T, &T, &T) -> T,
) -> Option<T> {
    match (base, ours, theirs) {
        (Some(base), Some(ours), Some(theirs)) => Some(merge(base, ours, theirs)),
        _ => apply_draft_diff(base, ours, theirs),
    }
}

fn merge_layer(base: &Layer, ours: &Layer, theirs: &Layer) -> Layer {
    let mut merged = merge_fields!(Layer, base, ours, theirs;
        buttons => |base, ours, theirs| {
            merge_entries(base, ours, theirs, |_, base, ours, theirs| {
                match (base, ours, theirs) {
                    (Some(base), Some(ours), Some(theirs)) => Some(merge_button(base, ours, theirs)),
                    _ => apply_draft_diff(&base, &ours, &theirs).copied(),
                }
            })
        },
        left_stick => merge_stick,
        right_stick => merge_stick,
        left_trigger => merge_trigger,
        right_trigger => merge_trigger,
        touchpad => |base, ours, theirs| merge_optional(base, ours, theirs, merge_touchpad),
        plugin_config => |_, _, _| PluginOverrides::new(),
    );
    (merged.left_stick.plugin, merged.right_stick.plugin) = valid_pair(
        (merged.left_stick.plugin, merged.right_stick.plugin),
        (ours.left_stick.plugin, ours.right_stick.plugin),
        distinct_axis_plugins,
    );
    (merged.left_trigger.plugin, merged.right_trigger.plugin) = valid_pair(
        (merged.left_trigger.plugin, merged.right_trigger.plugin),
        (ours.left_trigger.plugin, ours.right_trigger.plugin),
        distinct_axis_plugins,
    );
    merged.plugin_config = merge_plugin_config(base, ours, theirs, &merged);
    merged
}

fn merge_plugin_config(
    base: &Layer,
    ours: &Layer,
    theirs: &Layer,
    merged: &Layer,
) -> PluginOverrides {
    if ours.plugin_config.is_empty() && theirs.plugin_config.is_empty() {
        return PluginOverrides::new();
    }
    let slots = (0..GamepadButton::COUNT + 4)
        .map(PluginSlot::Button)
        .chain([
            PluginSlot::Stick(0),
            PluginSlot::Stick(1),
            PluginSlot::Trigger(0),
            PluginSlot::Trigger(1),
        ])
        .map(|slot| (slot.key(), slot))
        .collect::<BTreeMap<_, _>>();
    merge_entries(
        &base.plugin_config,
        &ours.plugin_config,
        &theirs.plugin_config,
        |key, old, draft, disk| {
            // 省略槽位和显式空映射都表示没有覆盖值。
            let [old, draft, disk] =
                [old, draft, disk].map(|entry| entry.filter(|entry| !entry.values.is_empty()));
            if let Some(&slot) = slots.get(key) {
                let [before, edited, external, target] = [base, ours, theirs, merged]
                    .map(|layer| layer.plugin_target_with_registry(slot, None));
                if before != target || edited != target || external != target {
                    let target = target?;
                    // 切换到别的控件表示离开原控件，原控件的字段并未被清空。
                    let [draft, disk] =
                        [(draft, edited), (disk, external)].map(|(entry, binding)| {
                            entry.filter(|entry| entry.target == target).or(
                                if binding.as_ref() == Some(&target) {
                                    None
                                } else {
                                    old
                                },
                            )
                        });
                    return merge_override(&target, old, draft, disk);
                }
            }
            // 绑定未切换时也保留休眠的覆盖配置，以完整控件标识区分配置归属。
            let target = if draft == old { disk } else { draft.or(disk) }?;
            merge_override(&target.target, old, draft, disk)
        },
    )
}

fn merge_button(
    base: &ButtonBinding,
    ours: &ButtonBinding,
    theirs: &ButtonBinding,
) -> ButtonBinding {
    let mut merged = merge_fields!(ButtonBinding, base, ours, theirs;
        target, turbo, turbo_interval_ms, turbo_jitter_ms, toggle, pass_through_shift,
    );
    (merged.target, merged.turbo) = valid_pair(
        (merged.target, merged.turbo),
        (ours.target, ours.turbo),
        |target, turbo| ButtonBinding::validate_turbo_target(target, turbo).is_ok(),
    );
    (merged.turbo_interval_ms, merged.turbo_jitter_ms) = valid_pair(
        (merged.turbo_interval_ms, merged.turbo_jitter_ms),
        (ours.turbo_interval_ms, ours.turbo_jitter_ms),
        |interval, jitter| ButtonBinding::validate_turbo_timing(interval, jitter).is_ok(),
    );
    merged
}

fn merge_stick(base: &StickConfig, ours: &StickConfig, theirs: &StickConfig) -> StickConfig {
    let mut merged = merge_fields!(StickConfig, base, ours, theirs;
        plugin, inner_deadzone, outer_deadzone, curve, curve_parameters => merge_curve,
        sensitivity, invert_y, circular,
    );
    (merged.inner_deadzone, merged.outer_deadzone) = valid_pair(
        (merged.inner_deadzone, merged.outer_deadzone),
        (ours.inner_deadzone, ours.outer_deadzone),
        |inner, outer| validate_deadzones(inner, outer).is_ok(),
    );
    merged
}

fn merge_trigger(
    base: &TriggerConfig,
    ours: &TriggerConfig,
    theirs: &TriggerConfig,
) -> TriggerConfig {
    let mut merged = merge_fields!(TriggerConfig, base, ours, theirs;
        plugin, inner_deadzone, outer_deadzone, curve, curve_parameters => merge_curve,
        actuation, quick_trigger, output_mode,
    );
    (merged.inner_deadzone, merged.outer_deadzone) = valid_pair(
        (merged.inner_deadzone, merged.outer_deadzone),
        (ours.inner_deadzone, ours.outer_deadzone),
        |inner, outer| validate_deadzones(inner, outer).is_ok(),
    );
    merged
}

fn merge_curve(
    base: &CurveParameters,
    ours: &CurveParameters,
    theirs: &CurveParameters,
) -> CurveParameters {
    // 控制点可按 X 重排，持久化后没有稳定身份，整组采用同一版本的坐标。
    let mut merged = if base.points() == ours.points() {
        theirs
    } else {
        ours
    }
    .clone();
    merged.strength = apply_draft_diff(&base.strength, &ours.strength, &theirs.strength);
    merged
}

fn merge_touchpad(
    base: &TouchpadConfig,
    ours: &TouchpadConfig,
    theirs: &TouchpadConfig,
) -> TouchpadConfig {
    merge_fields!(TouchpadConfig, base, ours, theirs; left => merge_region, right => merge_region)
}

fn merge_region(
    base: &TouchpadRegionConfig,
    ours: &TouchpadRegionConfig,
    theirs: &TouchpadRegionConfig,
) -> TouchpadRegionConfig {
    let binding = |base, ours, theirs| merge_optional(base, ours, theirs, merge_button);
    merge_fields!(TouchpadRegionConfig, base, ours, theirs; touch => binding, press => binding)
}

fn merge_override(
    target: &ControlId,
    base: Option<&PluginOverride>,
    ours: Option<&PluginOverride>,
    theirs: Option<&PluginOverride>,
) -> Option<PluginOverride> {
    // 同一控件的缺省条目等价于空值表；计算完字段差异才移除空的外层条目。
    let empty = BTreeMap::new();
    let [base, ours, theirs] = [base, ours, theirs].map(|entry| {
        entry
            .filter(|entry| &entry.target == target)
            .map_or(&empty, |entry| &entry.values)
    });
    let values = merge_entries(base, ours, theirs, |_, base, ours, theirs| {
        apply_draft_diff(&base, &ours, &theirs).cloned()
    });
    (!values.is_empty()).then(|| PluginOverride {
        target: target.clone(),
        values,
    })
}

struct SourceValue {
    value: SourceKind,
    defined: serde_saphyr::Location,
    tagged: bool,
}

enum SourceKind {
    Scalar(serde_json::Value),
    Sequence(Vec<SourceValue>),
    Mapping(BTreeMap<String, SourceValue>),
}

impl<'de> Deserialize<'de> for SourceValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let spanned =
            serde_saphyr::Spanned::<serde_saphyr::Tagged<SourceKind>>::deserialize(deserializer)?;
        Ok(Self {
            value: spanned.value.0,
            defined: spanned.defined,
            tagged: spanned.value.1.is_some(),
        })
    }
}

impl<'de> Deserialize<'de> for SourceKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = SourceKind;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("YAML 值")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar(serde_json::Value::Null))
            }
            fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar(value.into()))
            }
            fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar(value.into()))
            }
            fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar(value.into()))
            }
            fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar(value.into()))
            }
            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar(value.into()))
            }
            fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar(value.into()))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut values = Vec::new();
                while let Some(value) = seq.next_element()? {
                    values.push(value);
                }
                Ok(SourceKind::Sequence(values))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut values = BTreeMap::new();
                while let Some((key, value)) = map.next_entry()? {
                    values.insert(key, value);
                }
                Ok(SourceKind::Mapping(values))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

impl SourceValue {
    fn get_mut(&mut self, key: &str) -> Option<&mut Self> {
        match &mut self.value {
            SourceKind::Mapping(values) => values.get_mut(key),
            _ => None,
        }
    }

    fn sequence_mut(&mut self) -> Option<&mut Vec<SourceValue>> {
        match &mut self.value {
            SourceKind::Sequence(values) => Some(values),
            _ => None,
        }
    }

    fn mapping_mut(&mut self) -> Option<&mut BTreeMap<String, SourceValue>> {
        match &mut self.value {
            SourceKind::Mapping(values) => Some(values),
            _ => None,
        }
    }

    fn scalar(&self) -> Option<&serde_json::Value> {
        match &self.value {
            SourceKind::Scalar(value) => Some(value),
            _ => None,
        }
    }

    /// 未显式标记的标量按来源跨度取原文；布尔与数字的原文即其字符串拼写。
    fn string(&self, content: &str) -> Option<String> {
        if self.tagged || !matches!(self.value, SourceKind::Scalar(_)) {
            return None;
        }
        let span = self.defined.span();
        let start = usize::try_from(span.byte_offset()?).ok()?;
        let end = start.checked_add(usize::try_from(span.byte_len()?).ok()?)?;
        Some(content.get(start..end)?.to_owned())
    }

    fn into_value(self) -> serde_json::Value {
        match self.value {
            SourceKind::Scalar(value) => value,
            SourceKind::Sequence(values) => {
                serde_json::Value::Array(values.into_iter().map(Self::into_value).collect())
            }
            SourceKind::Mapping(values) => serde_json::Value::Object(
                values
                    .into_iter()
                    .map(|(key, value)| (key, value.into_value()))
                    .collect(),
            ),
        }
    }
}

/// 按目标设备过滤输入和输出，再交给现有类型及能力校验。
fn filter_layer(layer: &mut SourceValue, content: &str, device: &DeviceDefinition) {
    let Some(fields) = layer.mapping_mut() else {
        return;
    };
    let mut discarded = Vec::new();
    if let Some(buttons) = fields.get_mut("buttons").and_then(SourceValue::mapping_mut) {
        buttons.retain(|name, binding| {
            let supported = device
                .input_buttons
                .iter()
                .any(|button| *button != GamepadButton::TouchpadClick && button.name() == name);
            let keep = supported && filter_binding(binding, content, device);
            if !keep {
                discarded.push(format!("button_{name}"));
            }
            keep
        });
    }
    let has_touchpad = device.input_buttons.contains(&GamepadButton::TouchpadClick);
    if !has_touchpad {
        fields.remove("touchpad");
    } else if let Some(touchpad) = fields
        .get_mut("touchpad")
        .and_then(SourceValue::mapping_mut)
    {
        for side in ["left", "right"] {
            if let Some(region) = touchpad.get_mut(side).and_then(SourceValue::mapping_mut) {
                for action in ["touch", "press"] {
                    if let Some(binding) = region.get_mut(action)
                        && !binding.scalar().is_some_and(serde_json::Value::is_null)
                        && !filter_binding(binding, content, device)
                    {
                        binding.value = SourceKind::Scalar(serde_json::Value::Null);
                        discarded.push(format!("touchpad_{side}_{action}"));
                    }
                }
            }
        }
    }
    for axis in ["left_stick", "right_stick", "left_trigger", "right_trigger"] {
        if let Some(plugin) = fields.get_mut(axis).and_then(|axis| axis.get_mut("plugin")) {
            filter_control_id(plugin, content);
        }
    }
    if let Some(config) = fields
        .get_mut("plugin_config")
        .and_then(SourceValue::mapping_mut)
    {
        config.retain(|slot, entry| {
            let supported = ["left_stick", "right_stick", "left_trigger", "right_trigger"]
                .contains(&slot.as_str())
                || device.input_buttons.iter().any(|button| {
                    *button != GamepadButton::TouchpadClick && slot == &button.plugin_slot().key()
                })
                || (has_touchpad
                    && [
                        "touchpad_left_touch",
                        "touchpad_left_press",
                        "touchpad_right_touch",
                        "touchpad_right_press",
                    ]
                    .contains(&slot.as_str()));
            if supported && !discarded.contains(slot) {
                if let Some(target) = entry.get_mut("target") {
                    filter_control_id(target, content);
                }
                true
            } else {
                false
            }
        });
    }
}

fn filter_binding(value: &mut SourceValue, content: &str, device: &DeviceDefinition) -> bool {
    let Some(target) = value.get_mut("target").and_then(SourceValue::mapping_mut) else {
        return true;
    };
    restore_string(target.get_mut("keyboard"), content, true);
    let recognized = ["gamepad", "keyboard", "mouse", "system", "plugin"];
    if !target.is_empty() && !target.keys().any(|key| recognized.contains(&key.as_str())) {
        return false;
    }
    target.retain(|key, _| recognized.contains(&key.as_str()));
    if target.len() > 1 {
        return true;
    }
    if let Some(plugin) = target.get_mut("plugin") {
        filter_control_id(plugin, content);
    }
    !target
        .get("gamepad")
        .and_then(SourceValue::scalar)
        .and_then(serde_json::Value::as_str)
        .is_some_and(|name| {
            !outputs::buttons(device.kind)
                .iter()
                .any(|button| button.name() == name)
        })
}

fn filter_control_id(value: &mut SourceValue, content: &str) {
    if let Some(id) = value.mapping_mut() {
        id.retain(|key, _| key == "plugin" || key == "id");
        for key in ["plugin", "id"] {
            restore_string(id.get_mut(key), content, false);
        }
    }
}

/// YAML 会把未加引号的键名解析成布尔或数字；按来源原文恢复为字符串。
/// null 与显式标签保持原类型，不参与恢复。
fn restore_string(value: Option<&mut SourceValue>, content: &str, boolean_only: bool) {
    let Some(value) = value else {
        return;
    };
    let eligible = value.scalar().is_some_and(|scalar| {
        if boolean_only {
            scalar.is_boolean()
        } else {
            scalar.is_boolean() || scalar.is_number()
        }
    });
    if eligible && let Some(text) = value.string(content) {
        value.value = SourceKind::Scalar(text.into());
    }
}

#[cfg(test)]
#[path = "../../tests/src/settings/profile_test.rs"]
mod tests;
