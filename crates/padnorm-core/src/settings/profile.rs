//! 手柄映射配置模型、YAML 编解码、设备校验与合并。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io;

use padnorm_gamepad::models::DeviceDefinition;
use padnorm_gamepad::models::OutputKind;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_plugin_api::BindingConfig;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::ConfigField;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::ControlId;
use serde::Deserialize;
use serde::Serialize;

use super::apply_draft_diff;
use crate::mapping::SystemButton;
use crate::mapping::TargetRole;
use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::AxisConfig;
use crate::mapping::gamepad::ButtonBinding;
use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::PressSource;
use crate::mapping::gamepad::StickConfig;
use crate::mapping::gamepad::Target;
use crate::mapping::gamepad::TouchpadAction;
use crate::mapping::gamepad::TouchpadSide;
use crate::mapping::gamepad::TriggerConfig;
use crate::mapping::gamepad::controls::axes::CurveParameters;
use crate::mapping::gamepad::controls::axes::validate_deadzones;
use crate::mapping::gamepad::controls::touchpad::TouchpadConfig;
use crate::mapping::gamepad::controls::touchpad::TouchpadRegionConfig;
use crate::plugins::Registry;
use crate::plugins::validate_id;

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
    #[serde(deserialize_with = "crate::plugins::deserialize_control_id")]
    pub target: ControlId,
    pub(crate) values: BTreeMap<String, ConfigValue>,
}

pub type PluginOverrides = BTreeMap<String, PluginOverride>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    #[serde(default)]
    pub(crate) buttons: BTreeMap<GamepadButton, ButtonBinding>,
    #[serde(default)]
    axes: BTreeMap<Axis, AxisConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) touchpad: Option<TouchpadConfig>,
    #[serde(default)]
    plugin_config: PluginOverrides,
}

impl Layer {
    pub fn plugin_config(&self) -> &PluginOverrides {
        &self.plugin_config
    }

    pub fn plugin_config_mut(&mut self) -> &mut PluginOverrides {
        &mut self.plugin_config
    }

    pub fn plugin_target(&self, slot: PluginSlot) -> Option<&ControlId> {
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
                control.apply_value(value);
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

    pub fn set_plugin_value(
        &mut self,
        slot: PluginSlot,
        target: ControlId,
        id: String,
        value: ConfigValue,
        registry: &Registry,
    ) {
        if self.plugin_target(slot) != Some(&target) {
            return;
        }
        let Some(field) = registry
            .local_fields(&target.plugin)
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

    pub(crate) fn for_device(device: &DeviceDefinition) -> Self {
        let mut layer = Self::default();
        layer.fill_device_defaults(device);
        layer
    }

    fn fill_device_defaults(&mut self, device: &DeviceDefinition) {
        for button in device.mapping_buttons() {
            self.buttons
                .entry(button)
                .or_insert_with(|| ButtonBinding::identity(button));
        }
        for axis in Axis::ALL {
            self.axes
                .entry(axis)
                .or_insert_with(|| AxisConfig::for_axis(axis));
        }
        if device.has_touchpad() {
            self.touchpad.get_or_insert_with(TouchpadConfig::default);
        }
    }

    fn validate_for_device(
        &self,
        device: &DeviceDefinition,
        same_device: bool,
        allow_inactive_targets: bool,
    ) -> io::Result<()> {
        if self.touchpad.is_some() != device.has_touchpad() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                message::err_mapping_touchpad_capability(),
            ));
        }
        for button in device.mapping_buttons() {
            if !self.buttons.contains_key(&button) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    message::err_mapping_missing_button(&button),
                ));
            }
        }
        for (&button, binding) in &self.buttons {
            if !same_device && !device.has_default_button(button) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    message::err_mapping_source_button(&device.name, &button),
                ));
            }
            binding.validate()?;
            if !allow_inactive_targets {
                binding
                    .target
                    .validate_for_device(device, TargetRole::Button)?;
            }
        }
        for binding in self.touchpad.iter().flat_map(TouchpadConfig::bindings) {
            binding.validate()?;
            if !allow_inactive_targets {
                binding
                    .target
                    .validate_for_device(device, TargetRole::Touchpad)?;
            }
        }
        for (&axis, config) in &self.axes {
            config.validate(axis)?;
        }
        Ok(())
    }

    pub(crate) fn source_binding(&self, source: PressSource) -> Option<ButtonBinding> {
        match source {
            PressSource::Button(button) => Some(self.button_binding(button)),
            PressSource::Touchpad(side, action) => self.touchpad.as_ref()?.region(side)[action]
                .clone()
                .or_else(|| {
                    (action == TouchpadAction::Press)
                        .then(|| ButtonBinding::identity(GamepadButton::Touchpad))
                }),
        }
    }

    /// SDL 实报的扩展键在首次编辑前按原键直通，不写入默认配置。
    pub fn button_binding(&self, button: GamepadButton) -> ButtonBinding {
        self.buttons
            .get(&button)
            .cloned()
            .unwrap_or_else(|| ButtonBinding::identity(button))
    }

    pub fn set_button_binding(
        &mut self,
        device: &DeviceDefinition,
        button: GamepadButton,
        binding: ButtonBinding,
    ) {
        if !device.has_default_button(button) && binding == ButtonBinding::identity(button) {
            self.buttons.remove(&button);
        } else {
            self.buttons.insert(button, binding);
        }
    }

    pub fn binding(&self, source: impl Into<PressSource>) -> Option<&ButtonBinding> {
        match source.into() {
            PressSource::Button(button) => self.buttons.get(&button),
            PressSource::Touchpad(side, action) => {
                self.touchpad.as_ref()?.region(side)[action].as_ref()
            }
        }
    }

    pub fn binding_mut(&mut self, source: impl Into<PressSource>) -> Option<&mut ButtonBinding> {
        match source.into() {
            PressSource::Button(button) => self.buttons.get_mut(&button),
            PressSource::Touchpad(side, action) => {
                self.touchpad.as_mut()?.region_mut(side)[action].as_mut()
            }
        }
    }

    pub fn set_touchpad_binding(
        &mut self,
        side: TouchpadSide,
        action: TouchpadAction,
        binding: Option<ButtonBinding>,
    ) {
        if let Some(touchpad) = &mut self.touchpad {
            touchpad.region_mut(side)[action] = binding;
        }
    }

    pub fn touchpad(&self) -> Option<&TouchpadConfig> {
        self.touchpad.as_ref()
    }

    pub fn touchpad_mut(&mut self) -> Option<&mut TouchpadConfig> {
        self.touchpad.as_mut()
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

/// 四层使用相同的设备配置结构，序号固定为0、1、2、3。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) device: Option<String>,
    /// 未指定时使用输入类型对应的默认输出。切换输出时保留原有按钮目标。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<OutputKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touchpad_split: Option<bool>,
    pub layers: [Layer; SystemButton::ALL.len()],
}

impl Profile {
    pub fn device_id(&self) -> Option<&str> {
        self.device.as_deref()
    }

    pub(crate) fn for_device(device: &DeviceDefinition) -> Self {
        let mut profile = Self {
            device: None,
            output: None,
            touchpad_split: None,
            layers: std::array::from_fn(|_| Layer::for_device(device)),
        };
        profile.identify_device(device);
        profile
    }

    /// 统一配置所属型号，保留旧配置中已经绑定的左右半区。
    pub(crate) fn identify_device(&mut self, device: &DeviceDefinition) {
        self.device = Some(device.id.to_owned());
        self.touchpad_split = device.has_touchpad().then(|| {
            self.touchpad_split.unwrap_or_else(|| {
                self.layers
                    .iter()
                    .filter_map(Layer::touchpad)
                    .flat_map(|touchpad| [&touchpad.left, &touchpad.right])
                    .any(|region| !region.is_empty())
            })
        });
    }

    pub fn output_kind(&self, device: &DeviceDefinition) -> OutputKind {
        self.output.unwrap_or(device.default_output)
    }

    pub fn touchpad_split(&self) -> bool {
        self.touchpad_split.unwrap_or_default()
    }

    /// 与 Settings::repair 一视同仁：松散解析损坏 YAML，把能识别的层/绑定/轴/触摸板/插件
    /// 配置捡回到设备默认骨架，认不出的用默认；整体校验失败返回 Err，交由上层退最后好版本。
    pub(crate) fn repair(content: &str, device: &DeviceDefinition) -> io::Result<Self> {
        use serde_json::Value;
        // 复用 parse_for_device 的 SourceValue 预处理：按原文恢复未加引号标量
        // （keyboard: n、turbo: yes、invert_y: on 等 YAML 1.1 写法）、过滤不兼容字段，
        // 再逐字段抢救到默认骨架，避免手改常见的无引号写法被整条打回默认。
        let (root, output, _) = profile_source(content, device)?;
        let mut profile = Self::for_device(device);
        profile.output = output;
        profile.touchpad_split = root.get("touchpad_split").and_then(Value::as_bool);
        if let Some(layers) = root.get("layers").and_then(Value::as_array) {
            for (layer, layer_value) in profile.layers.iter_mut().zip(layers) {
                if let Some(buttons) = layer_value.get("buttons").and_then(Value::as_object) {
                    for (name, binding_value) in buttons {
                        if let Some(button) = GamepadButton::from_name(name)
                            && let Ok(binding) =
                                serde_json::from_value::<ButtonBinding>(binding_value.clone())
                            && binding.validate().is_ok()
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
                if let Some(value) = layer_value.get("touchpad")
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
        let (root, _, target_error) = profile_source(content, device)?;
        if let Some(error) = target_error {
            return Err(io::Error::other(error));
        }
        let mut profile: Self = serde_json::from_value(root).map_err(io::Error::other)?;
        for layer in &mut profile.layers {
            layer.fill_device_defaults(device);
        }
        profile.identify_device(device);
        profile.validate_for_device(device)?;
        Ok(profile)
    }

    pub(crate) fn validate_for_device(&self, device: &DeviceDefinition) -> io::Result<()> {
        let same_device = self.device_id() == Some(device.id);
        for (index, layer) in self.layers.iter().enumerate() {
            layer.validate_for_device(device, same_device, self.output.is_some() || same_device)?;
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
            let bindings = layer
                .buttons
                .values()
                .chain(layer.touchpad.iter().flat_map(TouchpadConfig::bindings));
            for binding in bindings {
                if let Target::System { system } = binding.target
                    && system.layer() == index
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        message::err_mapping_self_shift(&index, &system),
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
            output: apply_draft_diff(&base.output, &ours.output, &theirs.output),
            touchpad_split: apply_draft_diff(
                &base.touchpad_split,
                &ours.touchpad_split,
                &theirs.touchpad_split,
            ),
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
        touchpad => |base, ours, theirs| merge_optional(base, ours, theirs, merge_touchpad),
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

fn profile_source(
    content: &str,
    device: &DeviceDefinition,
) -> io::Result<(serde_json::Value, Option<OutputKind>, Option<Text>)> {
    let mut root: SourceValue = serde_saphyr::from_str(content).map_err(io::Error::other)?;
    let output = root
        .get_mut("output")
        .and_then(|output| output.scalar())
        .and_then(|output| OutputKind::deserialize(output).ok());
    let owner = root
        .get_mut("device")
        .and_then(|owner| owner.scalar())
        .and_then(serde_json::Value::as_str);
    let same_device = owner == Some(device.id);
    if !device.has_touchpad()
        && let Some(fields) = root.mapping_mut()
    {
        fields.remove("touchpad_split");
    }
    // 严格读取先报告规范化后首个已知错误；修复仍逐项解析，跳过无效绑定。
    let mut target_error = None;
    if let Some(layers) = root.get_mut("layers").and_then(SourceValue::sequence_mut) {
        for layer in layers {
            filter_layer(
                layer,
                content,
                device,
                same_device,
                output.is_some() || same_device,
                &mut target_error,
            );
        }
    }
    Ok((root.into_value(), output, target_error))
}

/// 同型号离线保留 SDL 扩展键，跨型号导入只接收目标型号的默认来源。
fn filter_layer(
    layer: &mut SourceValue,
    content: &str,
    device: &DeviceDefinition,
    same_device: bool,
    allow_inactive_targets: bool,
    target_error: &mut Option<Text>,
) {
    let Some(fields) = layer.mapping_mut() else {
        return;
    };
    let supports_button = |button| same_device || device.has_default_button(button);
    let mut discarded = Vec::new();
    if let Some(buttons) = fields.get_mut("buttons").and_then(SourceValue::mapping_mut) {
        buttons.retain(|name, binding| {
            let supported = GamepadButton::from_name(name).is_some_and(supports_button);
            let keep = supported
                && filter_binding(
                    binding,
                    content,
                    device,
                    allow_inactive_targets,
                    target_error,
                );
            if !keep {
                discarded.push(format!("button_{name}"));
            }
            keep
        });
    }
    let has_touchpad = device.has_touchpad();
    if !has_touchpad {
        fields.remove("touchpad");
    } else if let Some(touchpad) = fields
        .get_mut("touchpad")
        .and_then(SourceValue::mapping_mut)
    {
        for side in TouchpadSide::ALL {
            if let Some(region) = touchpad
                .get_mut(side.name())
                .and_then(SourceValue::mapping_mut)
            {
                for action in TouchpadAction::ALL {
                    if let Some(binding) = region.get_mut(action.name())
                        && !binding.scalar().is_some_and(serde_json::Value::is_null)
                        && !filter_binding(
                            binding,
                            content,
                            device,
                            allow_inactive_targets,
                            target_error,
                        )
                    {
                        binding.value = SourceKind::Scalar(serde_json::Value::Null);
                        discarded.push(PressSource::Touchpad(side, action).key());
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
                || slot
                    .strip_prefix("button_")
                    .and_then(GamepadButton::from_name)
                    .is_some_and(supports_button)
                || (has_touchpad
                    && PressSource::all().any(|source| {
                        matches!(source, PressSource::Touchpad(..)) && source.key() == *slot
                    }));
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

fn filter_binding(
    value: &mut SourceValue,
    content: &str,
    device: &DeviceDefinition,
    allow_inactive_targets: bool,
    target_error: &mut Option<Text>,
) -> bool {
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
    match target
        .get("gamepad")
        .and_then(SourceValue::scalar)
        .and_then(serde_json::Value::as_str)
    {
        // 沿用原过滤口径：认不出的按键名同样视为不支持，随条目一起丢弃。
        Some(name) => GamepadButton::from_name(name)
            .is_some_and(|button| allow_inactive_targets || device.supports_output_button(button)),
        None => true,
    }
}

/// 目标引用还会校验 ID；直接给 serde 会把此错误的消息字段展平。
fn filter_control_target(value: &mut SourceValue, content: &str, target_error: &mut Option<Text>) {
    filter_control_id(value, content);
    if target_error.is_some() {
        return;
    }
    let SourceKind::Mapping(id) = &value.value else {
        return;
    };
    let fields = ["plugin", "id"].map(|key| {
        id.get(key)
            .and_then(SourceValue::scalar)
            .and_then(serde_json::Value::as_str)
    });
    if let [Some(plugin), Some(control)] = fields
        && let Err(error) = validate_id(plugin).and_then(|()| validate_id(control))
    {
        *target_error = Some(crate::integrations::errors::to_text(&error));
    }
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
