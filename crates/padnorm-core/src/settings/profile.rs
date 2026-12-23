//! 手柄映射配置模型、YAML 编解码、结构校验与合并。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io;

use padnorm_gamepad::models::DeviceDefinition;
use padnorm_gamepad::models::OutputKind;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::ConfigField;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::ConfigValues;
use serde::Deserialize;
use serde::Serialize;

use super::apply_draft_diff;
use crate::mapping::SystemButton;
use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::AxisConfig;
use crate::mapping::gamepad::ButtonBinding;
use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::PressSource;
use crate::mapping::gamepad::StickConfig;
use crate::mapping::gamepad::Target;
use crate::mapping::gamepad::TouchpadAction;
use crate::mapping::gamepad::TouchpadId;
use crate::mapping::gamepad::TouchpadRegion;
use crate::mapping::gamepad::TouchpadSide;
use crate::mapping::gamepad::Touchpads;
use crate::mapping::gamepad::TriggerConfig;
use crate::mapping::gamepad::controls::axes::CurveParameters;
use crate::mapping::gamepad::controls::axes::validate_deadzones;
use crate::mapping::gamepad::controls::touchpad::TouchpadConfig;
use crate::mapping::gamepad::controls::touchpad::TouchpadRegionConfig;
use crate::plugins::PluginItemRef;
use crate::plugins::Registry;
use crate::plugins::repair_config_values;
use crate::plugins::validate_item_ref;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PluginSlot {
    Button(PressSource),
    Axis(Axis),
}

impl PluginSlot {
    pub fn key(self) -> String {
        match self {
            Self::Button(source) => source.key(),
            Self::Axis(axis) => axis.name().into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginOverride {
    #[serde(deserialize_with = "PluginItemRef::deserialize_normalized")]
    pub target: PluginItemRef,
    pub(crate) values: ConfigValues,
}

pub type PluginOverrides = BTreeMap<String, PluginOverride>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    #[serde(default)]
    pub(crate) buttons: BTreeMap<GamepadButton, ButtonBinding>,
    #[serde(default)]
    axes: BTreeMap<Axis, AxisConfig>,
    #[serde(default)]
    pub(crate) touchpads: Touchpads<TouchpadConfig>,
    #[serde(default)]
    plugin_config: PluginOverrides,
}

impl Default for Layer {
    fn default() -> Self {
        let mut layer = Self {
            buttons: BTreeMap::new(),
            axes: BTreeMap::new(),
            touchpads: Touchpads::default(),
            plugin_config: PluginOverrides::new(),
        };
        layer.fill_defaults();
        layer
    }
}

impl Layer {
    pub fn plugin_config(&self) -> &PluginOverrides {
        &self.plugin_config
    }

    pub fn plugin_config_mut(&mut self) -> &mut PluginOverrides {
        &mut self.plugin_config
    }

    pub fn plugin_target(&self, slot: PluginSlot) -> Option<&PluginItemRef> {
        Some(match slot {
            PluginSlot::Axis(axis) => match self.axis(axis) {
                AxisConfig::Stick(config) => config.plugin.as_ref()?.key(),
                AxisConfig::Trigger(config) => config.plugin.as_ref()?.key(),
            },
            PluginSlot::Button(source) => {
                let Target::Plugin { plugin } = &self.binding(source)?.target else {
                    return None;
                };
                plugin.key()
            }
        })
    }

    pub fn plugin_fields<'a>(
        &'a self,
        slot: PluginSlot,
        target: &PluginItemRef,
        registry: &'a Registry,
    ) -> impl Iterator<Item = ConfigField> + use<'a> {
        self.plugin_controls(&slot.key(), target, registry)
            .map(|(field, control)| ConfigField {
                control,
                ..field.clone()
            })
    }

    fn plugin_controls<'a>(
        &'a self,
        source: &str,
        target: &PluginItemRef,
        registry: &'a Registry,
    ) -> impl Iterator<Item = (&'a ConfigField, ConfigControl)> + use<'a> {
        let overrides = self
            .plugin_config()
            .get(source)
            .filter(|entry| &entry.target == target);
        registry.binding_fields(&target.plugin).map(move |field| {
            let mut control = field.control.clone();
            if let Some(value) = overrides.and_then(|entry| entry.values.get(&field.id)) {
                control.apply_value(value);
            }
            (field, control)
        })
    }

    pub(crate) fn binding_values(
        &self,
        source: &str,
        target: &PluginItemRef,
        registry: &Registry,
    ) -> ConfigValues {
        self.plugin_controls(source, target, registry)
            .map(|(field, control)| (field.id.clone(), ConfigValue::from(&control)))
            .collect()
    }

    pub fn set_plugin_value(
        &mut self,
        slot: PluginSlot,
        target: PluginItemRef,
        id: String,
        value: ConfigValue,
        registry: &Registry,
    ) {
        if self.plugin_target(slot) != Some(&target) {
            return;
        }
        let Some(field) = registry
            .binding_fields(&target.plugin)
            .find(|field| field.id == id)
        else {
            return;
        };
        let mut control = field.control.clone();
        if !control.apply_value(&value) {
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

    fn fill_defaults(&mut self) {
        for button in GamepadButton::ALL {
            self.buttons
                .entry(button)
                .or_insert_with(|| ButtonBinding::identity(button));
        }
        for axis in Axis::ALL {
            self.axes
                .entry(axis)
                .or_insert_with(|| AxisConfig::for_axis(axis));
        }
    }

    pub fn binding(&self, source: impl Into<PressSource>) -> Option<&ButtonBinding> {
        match source.into() {
            PressSource::Button(button) => self.buttons.get(&button),
            PressSource::Touchpad(region, action) => {
                self.touchpads[region.pad].region(region.side)[action].as_ref()
            }
        }
    }

    pub fn binding_mut(&mut self, source: impl Into<PressSource>) -> Option<&mut ButtonBinding> {
        match source.into() {
            PressSource::Button(button) => self.buttons.get_mut(&button),
            PressSource::Touchpad(region, action) => {
                self.touchpads[region.pad].region_mut(region.side)[action].as_mut()
            }
        }
    }

    pub fn set_touchpad_binding(
        &mut self,
        region: TouchpadRegion,
        action: TouchpadAction,
        binding: Option<ButtonBinding>,
    ) {
        self.touchpads[region.pad].region_mut(region.side)[action] = binding;
    }

    pub fn axes(&self) -> impl Iterator<Item = (Axis, &AxisConfig)> {
        self.axes.iter().map(|(&axis, config)| (axis, config))
    }

    pub fn axis(&self, axis: Axis) -> &AxisConfig {
        &self.axes[&axis]
    }

    pub fn edit_axis(&mut self, axis: Axis) -> &mut AxisConfig {
        self.axes
            .entry(axis)
            .or_insert_with(|| AxisConfig::for_axis(axis))
    }
}

/// 所有型号共用的四层映射，未指定输出时按当前输入设备选择。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// 未指定时使用输入类型对应的默认输出。切换输出时保留原有按钮目标。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<OutputKind>,
    #[serde(default)]
    pub touchpad_split: Touchpads<bool>,
    pub layers: [Layer; SystemButton::ALL.len()],
}

impl Profile {
    pub fn output_kind(&self, device: &DeviceDefinition) -> OutputKind {
        self.output.unwrap_or(device.default_output)
    }

    /// 纯数字输出也按处理后的行程判定按下，保留映射和插件可用的连续行程。
    #[cfg(any(padnorm_desktop, test))]
    pub(crate) fn for_output(&self, output: OutputKind) -> Self {
        let mut profile = self.clone();
        if !output.has_analog_triggers() {
            for layer in &mut profile.layers {
                for axis in layer.axes.values_mut() {
                    if let AxisConfig::Trigger(trigger) = axis {
                        trigger
                            .actuation
                            .get_or_insert(TriggerConfig::DEFAULT_ACTUATION);
                    }
                }
            }
        }
        profile
    }

    /// 从目标文件恢复有效字段，无法识别的局部配置沿用默认值。
    pub(crate) fn repair(content: &str) -> io::Result<Self> {
        use serde_json::Value;
        let root = repair_source(content)?;
        if !root.is_object() && !content.trim().is_empty() {
            return Self::parse(content);
        }
        let mut profile = Self {
            output: root
                .get("output")
                .and_then(|value| OutputKind::deserialize(value).ok()),
            touchpad_split: Touchpads::from_fn(|pad| {
                root.get("touchpad_split")
                    .and_then(|v| v.get(pad.name()))
                    .and_then(Value::as_bool)
                    .unwrap_or_default()
            }),
            ..Default::default()
        };
        if let Some(layers) = root.get("layers").and_then(Value::as_array) {
            // 层没有独立编号，整层增删后无法确定其余映射的原始位置。
            if !layers.is_empty() && layers.len() != profile.layers.len() {
                return Self::parse(content);
            }
            for (index, (layer, layer_value)) in profile.layers.iter_mut().zip(layers).enumerate() {
                let recover_binding = |value: &Value| {
                    let binding = ButtonBinding::deserialize(value).ok()?;
                    validate_binding(&binding, index).is_ok().then_some(binding)
                };
                if let Some(buttons) = layer_value.get("buttons").and_then(Value::as_object) {
                    for (name, binding_value) in buttons {
                        if let Some(button) = GamepadButton::from_name(name)
                            && let Some(binding) = recover_binding(binding_value)
                        {
                            layer.buttons.insert(button, binding);
                        }
                    }
                }
                if let Some(axes) = layer_value.get("axes").and_then(Value::as_object) {
                    for (name, value) in axes {
                        if let Some(axis) = Axis::from_name(name)
                            && let Ok(config) = serde_json::from_value::<AxisConfig>(value.clone())
                            && config.validate(axis).is_ok()
                        {
                            *layer.edit_axis(axis) = config;
                        }
                    }
                }
                for id in TouchpadId::ALL {
                    let Some(board) = layer_value.get("touchpads").and_then(|v| v.get(id.name()))
                    else {
                        continue;
                    };
                    for side in TouchpadSide::ALL {
                        for action in TouchpadAction::ALL {
                            if let Some(value) = board
                                .get(side.name())
                                .and_then(|region| region.get(action.name()))
                                && let Some(binding) = recover_binding(value)
                            {
                                layer.set_touchpad_binding(id.region(side), action, Some(binding));
                            }
                        }
                    }
                }
                if let Some(config) = layer_value.get("plugin_config").and_then(Value::as_object) {
                    for (slot, entry) in config {
                        let values = repair_config_values(entry.get("values"));
                        if !values.is_empty()
                            && let Some(target) = entry.get("target")
                            && let Ok(target) = PluginItemRef::deserialize_normalized(target)
                        {
                            layer
                                .plugin_config
                                .insert(slot.clone(), PluginOverride { target, values });
                        }
                    }
                }
            }
        }
        profile.validate()?;
        Ok(profile)
    }

    pub(crate) fn parse(content: &str) -> io::Result<Self> {
        // 单遍解析同时携带类型值、来源跨度与显式标签，过滤后再转交现有类型。
        let (root, target_error) = profile_source(content).map_err(io::Error::other)?;
        if let Some(error) = target_error {
            return Err(io::Error::other(error));
        }
        let mut profile: Self = serde_json::from_value(root).map_err(io::Error::other)?;
        for layer in &mut profile.layers {
            layer.fill_defaults();
        }
        profile.validate()?;
        Ok(profile)
    }

    pub(crate) fn validate(&self) -> io::Result<()> {
        for (index, layer) in self.layers.iter().enumerate() {
            for button in GamepadButton::ALL {
                if !layer.buttons.contains_key(&button) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        message::err_mapping_missing_button(&button),
                    ));
                }
            }
            for (axis, config) in layer.axes() {
                config.validate(axis)?;
            }
            let duplicate = if !distinct_axis_plugins(layer, false) {
                Some(message::ui_stick())
            } else if !distinct_axis_plugins(layer, true) {
                Some(message::ui_trigger())
            } else {
                None
            };
            if let Some(axis) = duplicate {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    message::err_mapping_duplicate_axis_plugin(&index, &axis),
                ));
            }
            for binding in layer.buttons.values().chain(
                TouchpadId::ALL
                    .into_iter()
                    .flat_map(|id| layer.touchpads[id].bindings()),
            ) {
                validate_binding(binding, index)?;
            }
        }
        Ok(())
    }

    /// 三方字段合并：以 base 为草稿起始基线，把 ours（草稿）相对 base 改过的字段
    /// 叠加到 theirs（磁盘当前版）上，草稿未触碰的字段保留磁盘值；双方改同一字段时草稿赢。
    /// 按配置类型选择最小的独立修改单位，包括整个目标、单个配置值及整组控制点。
    pub(crate) fn merge_three_way(base: &Self, ours: &Self, theirs: &Self) -> Self {
        Self {
            output: apply_draft_diff(&base.output, &ours.output, &theirs.output),
            touchpad_split: Touchpads::from_fn(|id| {
                apply_draft_diff(
                    &base.touchpad_split[id],
                    &ours.touchpad_split[id],
                    &theirs.touchpad_split[id],
                )
            }),
            layers: std::array::from_fn(|index| {
                merge_layer(
                    &base.layers[index],
                    &ours.layers[index],
                    &theirs.layers[index],
                )
            }),
        }
    }

    pub fn to_yaml(&self) -> io::Result<String> {
        serde_saphyr::to_string(self).map_err(io::Error::other)
    }
}

fn validate_binding(binding: &ButtonBinding, index: usize) -> io::Result<()> {
    binding.validate()?;
    if let Target::System { system } = binding.target
        && system.layer() == index
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            message::err_mapping_self_shift(&index, &system),
        ));
    }
    Ok(())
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

fn distinct_axis_plugins(layer: &Layer, triggers: bool) -> bool {
    let mut sticks = BTreeSet::new();
    let mut pedals = BTreeSet::new();
    layer.axes().all(|(_, config)| match config {
        AxisConfig::Stick(config) if !triggers => config
            .plugin
            .as_ref()
            .is_none_or(|plugin| sticks.insert(plugin)),
        AxisConfig::Trigger(config) if triggers => config
            .plugin
            .as_ref()
            .is_none_or(|plugin| pedals.insert(plugin)),
        _ => true,
    })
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
                    _ => apply_draft_diff(&base, &ours, &theirs).cloned(),
                }
            })
        },
        axes => |base, ours, theirs| merge_entries(base, ours, theirs, |_, base, ours, theirs| {
            match (base, ours, theirs) {
                (Some(AxisConfig::Stick(base)), Some(AxisConfig::Stick(ours)), Some(AxisConfig::Stick(theirs))) =>
                    Some(AxisConfig::Stick(merge_stick(base, ours, theirs))),
                (Some(AxisConfig::Trigger(base)), Some(AxisConfig::Trigger(ours)), Some(AxisConfig::Trigger(theirs))) =>
                    Some(AxisConfig::Trigger(merge_trigger(base, ours, theirs))),
                _ => apply_draft_diff(&base, &ours, &theirs).cloned(),
            }
        }),
        touchpads => merge_touchpads,
        plugin_config => |_, _, _| PluginOverrides::new(),
    );
    for triggers in [false, true] {
        if !distinct_axis_plugins(&merged, triggers) && distinct_axis_plugins(ours, triggers) {
            for (&axis, config) in &mut merged.axes {
                match (config, ours.axes.get(&axis)) {
                    (AxisConfig::Stick(config), Some(AxisConfig::Stick(ours))) if !triggers => {
                        config.plugin.clone_from(&ours.plugin)
                    }
                    (AxisConfig::Trigger(config), Some(AxisConfig::Trigger(ours))) if triggers => {
                        config.plugin.clone_from(&ours.plugin)
                    }
                    _ => {}
                }
            }
        }
    }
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
    let slots = PressSource::all()
        .map(PluginSlot::Button)
        .chain(Axis::ALL.into_iter().map(PluginSlot::Axis))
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
                let [before, edited, external, target] =
                    [base, ours, theirs, merged].map(|layer| layer.plugin_target(slot));
                if before != target || edited != target || external != target {
                    let target = target?;
                    // 切换到别的控件表示离开原控件，原控件的字段并未被清空。
                    let [draft, disk] =
                        [(draft, edited), (disk, external)].map(|(entry, binding)| {
                            entry
                                .filter(|entry| &entry.target == target)
                                .or(if binding == Some(target) { None } else { old })
                        });
                    return merge_override(target, old, draft, disk);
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
    if ButtonBinding::validate_turbo_target(&merged.target, merged.turbo).is_err()
        && ButtonBinding::validate_turbo_target(&ours.target, ours.turbo).is_ok()
    {
        merged.target.clone_from(&ours.target);
        merged.turbo = ours.turbo;
    }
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

fn merge_touchpads(
    base: &Touchpads<TouchpadConfig>,
    ours: &Touchpads<TouchpadConfig>,
    theirs: &Touchpads<TouchpadConfig>,
) -> Touchpads<TouchpadConfig> {
    Touchpads::from_fn(|id| merge_touchpad(&base[id], &ours[id], &theirs[id]))
}

fn merge_touchpad(
    base: &TouchpadConfig,
    ours: &TouchpadConfig,
    theirs: &TouchpadConfig,
) -> TouchpadConfig {
    merge_fields!(TouchpadConfig, base, ours, theirs;
        left => merge_region, right => merge_region, whole => merge_region,
    )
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
    target: &PluginItemRef,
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
                f.write_str("a YAML value")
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

/// 文档缺失层头时，解析器可能把下一个完整按键当成错误位置。先确认层级，再处理局部语法错误。
fn repair_source(content: &str) -> io::Result<serde_json::Value> {
    let mut source = match profile_source(content) {
        Ok((root, _)) if !root.is_array() => return Ok(root),
        source => source,
    };
    let mut lines: Vec<_> = content.lines().collect();
    if restore_layer_header(&mut lines).is_some() {
        source = profile_source(&lines.join("\n"));
    }
    match source {
        Ok((root, _)) => Ok(root),
        Err(error) => error
            .location()
            .and_then(|at| {
                discard_invalid_block(&mut lines, (at.line() as usize).checked_sub(1)?)?;
                let (root, _) = profile_source(&lines.join("\n")).ok()?;
                root.get("layers")?.as_array()?.first()?;
                Some(root)
            })
            .ok_or_else(|| io::Error::other(error)),
    }
}

/// 按剩余层数确认首层归属，只从完整的按键或分区继续，跳过失去父项的属性。
fn restore_layer_header(lines: &mut Vec<&str>) -> Option<()> {
    let mut layers = lines.split(|line| line.trim_end() == "- buttons:");
    let prefix = layers.next()?;
    if prefix.iter().any(|line| line.starts_with("- ")) {
        return None;
    }
    let missing = SystemButton::ALL.len().checked_sub(layers.count())?;
    let header = prefix
        .iter()
        .take_while(|line| {
            matches!(
                line.split_once(':').map(|(key, _)| key),
                Some("output" | "touchpad_split" | "  first" | "  second")
            )
        })
        .count();
    match missing {
        0 if header == prefix.len() => {
            lines.insert(header, "layers:");
        }
        1 => {
            let start = prefix[header..].iter().position(|line| {
                let Some((key, _)) = line.split_once(':') else {
                    return false;
                };
                matches!(key, "  axes" | "  touchpads" | "  plugin_config")
                    || key
                        .strip_prefix("    ")
                        .and_then(GamepadButton::from_name)
                        .is_some()
            })?;
            lines.splice(header..header + start, ["layers:", "- buttons:"]);
        }
        _ => return None,
    }
    Some(())
}

fn discard_invalid_block(lines: &mut Vec<&str>, row: usize) -> Option<()> {
    let broken = *lines.get(row)?;
    let indent = |line: &str| line.len() - line.trim_start().len();
    let depth = indent(broken);
    if depth == 0 || broken.trim_start().starts_with('-') {
        return None;
    }
    // 标量后多缩进的整段都没有合法父项，否则只跳过出错字段及其子项。
    let nested = lines[..row]
        .iter()
        .rev()
        .find(|line| !line.trim().is_empty())
        .is_some_and(|parent| indent(parent) < depth && !parent.trim_end().ends_with(':'));
    let end = lines[row + 1..]
        .iter()
        .position(|line| {
            !line.trim().is_empty() && (indent(line) < depth || (indent(line) == depth && !nested))
        })
        .map_or(lines.len(), |count| row + 1 + count);
    lines.drain(row..end);
    Some(())
}

fn profile_source(content: &str) -> Result<(serde_json::Value, Option<Text>), serde_saphyr::Error> {
    let mut root: SourceValue = serde_saphyr::from_str(content)?;
    // 严格读取先报告规范化后首个已知错误；修复仍逐项解析，跳过无效绑定。
    let mut target_error = None;
    if let Some(layers) = root.get_mut("layers").and_then(SourceValue::sequence_mut) {
        for layer in layers {
            filter_layer(layer, content, &mut target_error);
        }
    }
    Ok((root.into_value(), target_error))
}

/// 只过滤未知控件和失效的关联配置，设备与输出协议不参与配置裁剪。
fn filter_layer(layer: &mut SourceValue, content: &str, target_error: &mut Option<Text>) {
    let Some(fields) = layer.mapping_mut() else {
        return;
    };
    let mut discarded = Vec::new();
    if let Some(buttons) = fields.get_mut("buttons").and_then(SourceValue::mapping_mut) {
        buttons.retain(|name, binding| {
            let keep = GamepadButton::from_name(name).is_some()
                && filter_binding(binding, content, target_error);
            if !keep {
                discarded.push(format!("button_{name}"));
            }
            keep
        });
    }
    if let Some(touchpads) = fields
        .get_mut("touchpads")
        .and_then(SourceValue::mapping_mut)
    {
        for id in TouchpadId::ALL {
            let Some(touchpad) = touchpads
                .get_mut(id.name())
                .and_then(SourceValue::mapping_mut)
            else {
                continue;
            };
            for side in TouchpadSide::ALL {
                if let Some(region) = touchpad
                    .get_mut(side.name())
                    .and_then(SourceValue::mapping_mut)
                {
                    for action in TouchpadAction::ALL {
                        if let Some(binding) = region.get_mut(action.name())
                            && !binding.scalar().is_some_and(serde_json::Value::is_null)
                            && !filter_binding(binding, content, target_error)
                        {
                            binding.value = SourceKind::Scalar(serde_json::Value::Null);
                            discarded.push(PressSource::Touchpad(id.region(side), action).key());
                        }
                    }
                }
            }
        }
    }
    if let Some(axes) = fields.get_mut("axes").and_then(SourceValue::mapping_mut) {
        axes.retain(|name, value| {
            if Axis::from_name(name).is_none() {
                return false;
            }
            if let Some(plugin) = value.get_mut("plugin") {
                filter_control_target(plugin, content, target_error);
            }
            true
        });
    }
    if let Some(config) = fields
        .get_mut("plugin_config")
        .and_then(SourceValue::mapping_mut)
    {
        config.retain(|slot, entry| {
            let supported = Axis::from_name(slot).is_some()
                || PressSource::all().any(|source| source.key() == *slot);
            if supported && !discarded.contains(slot) {
                if let Some(target) = entry.get_mut("target") {
                    filter_control_target(target, content, target_error);
                }
                true
            } else {
                false
            }
        });
    }
}

fn filter_binding(value: &mut SourceValue, content: &str, target_error: &mut Option<Text>) -> bool {
    let Some(target) = value.get_mut("target") else {
        return true;
    };
    let Some(target) = target.mapping_mut() else {
        target_error.get_or_insert_with(message::err_mapping_target_syntax);
        return true;
    };
    restore_string(target.get_mut("keyboard"), content, true);
    let recognized = ["gamepad", "keyboard", "mouse", "system", "plugin"];
    if !target.is_empty() && !target.keys().any(|key| recognized.contains(&key.as_str())) {
        return false;
    }
    target.retain(|key, _| recognized.contains(&key.as_str()));
    match target.len() {
        0 => {
            target_error.get_or_insert_with(message::err_mapping_empty_target);
            return true;
        }
        1 => {}
        _ => {
            target_error.get_or_insert_with(message::err_mapping_single_target);
            return true;
        }
    }
    if let Some(plugin) = target.get_mut("plugin") {
        filter_control_target(plugin, content, target_error);
    }
    target
        .get("gamepad")
        .and_then(SourceValue::scalar)
        .and_then(serde_json::Value::as_str)
        .is_none_or(|name| GamepadButton::from_name(name).is_some())
}

/// 目标引用还会校验 ID；直接给 serde 会把此错误的消息字段展平。
fn filter_control_target(value: &mut SourceValue, content: &str, target_error: &mut Option<Text>) {
    let Some(id) = value.mapping_mut() else {
        return;
    };
    id.retain(|key, _| key == "plugin" || key == "id");
    restore_string(id.get_mut("id"), content, false);
    if target_error.is_some() {
        return;
    }
    let fields = ["plugin", "id"].map(|key| {
        id.get(key)
            .and_then(SourceValue::scalar)
            .and_then(serde_json::Value::as_str)
    });
    if let [Some(plugin), Some(control)] = fields
        && let Err(error) = validate_item_ref(plugin, control)
    {
        *target_error = Some(crate::integrations::errors::to_text(&error));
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
