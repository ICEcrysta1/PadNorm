//! 统一手柄配置；磁盘编辑与热加载使用同一入口。

use crate::mapping::gamepad::{
    ButtonBinding, GamepadButton, StickConfig, Target, TouchpadAction, TouchpadSide, TriggerConfig,
    controls::touchpad::TouchpadConfig, device::models::DeviceDefinition, outputs,
};
use crate::plugins::Registry;
use padnorm_plugin_api::{BindingConfig, ConfigControl, ConfigField, ConfigValue, ControlId};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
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
        Some(match slot {
            PluginSlot::Stick(0) => self.left_stick().plugin?.key(registry),
            PluginSlot::Stick(_) => self.right_stick().plugin?.key(registry),
            PluginSlot::Trigger(0) => self.left_trigger().plugin?.key(registry),
            PluginSlot::Trigger(_) => self.right_trigger().plugin?.key(registry),
            PluginSlot::Button(index) => {
                let target = self.explicit_binding(index)?.target;
                let Target::Plugin { plugin } = target else {
                    return None;
                };
                plugin.key(registry)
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

    pub(crate) fn parse_for_device(content: &str, device: &DeviceDefinition) -> io::Result<Self> {
        let mut value: serde_json::Value =
            serde_saphyr::from_str(content).map_err(io::Error::other)?;
        // 中间值会丢失标量的原始类型提示，记录来源以便按字符串类型读取。
        let mut source: SourceValue = serde_saphyr::from_str(content).map_err(io::Error::other)?;
        source.mark_tagged(content);
        if let Some(layers) = value
            .get_mut("layers")
            .and_then(serde_json::Value::as_array_mut)
        {
            for (index, layer) in layers.iter_mut().enumerate() {
                filter_layer(
                    layer,
                    source.get("layers").and_then(|v| v.index(index)),
                    content,
                    device,
                );
            }
        }
        let mut profile: Self = serde_json::from_value(value).map_err(io::Error::other)?;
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
            let left_stick = layer.left_stick().plugin;
            let left_trigger = layer.left_trigger().plugin;
            let duplicate = if left_stick.is_some() && left_stick == layer.right_stick().plugin {
                Some(i18n!(ui_stick))
            } else if left_trigger.is_some() && left_trigger == layer.right_trigger().plugin {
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

struct SourceValue {
    value: SourceKind,
    defined: serde_saphyr::Location,
    tagged: bool,
}

enum SourceKind {
    Scalar,
    Sequence(Vec<SourceValue>),
    Mapping(BTreeMap<String, SourceValue>),
}

impl<'de> Deserialize<'de> for SourceValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_saphyr::Spanned::<SourceKind>::deserialize(deserializer)?;
        Ok(Self {
            value: value.value,
            defined: value.defined,
            tagged: false,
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
                Ok(SourceKind::Scalar)
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar)
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar)
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar)
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar)
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(SourceKind::Scalar)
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
    fn mark_tagged(&mut self, content: &str) {
        let tagged: std::collections::BTreeSet<_> =
            serde_saphyr::granit_parser::Parser::new_from_str(content)
                .filter_map(|event| match event.ok()? {
                    (serde_saphyr::granit_parser::Event::Scalar(_, _, _, Some(_)), span) => {
                        span.start.byte_offset()
                    }
                    _ => None,
                })
                .collect();
        self.set_tagged(&tagged);
    }

    fn set_tagged(&mut self, tagged: &std::collections::BTreeSet<usize>) {
        self.tagged = self
            .defined
            .span()
            .byte_offset()
            .and_then(|v| usize::try_from(v).ok())
            .is_some_and(|v| tagged.contains(&v));
        match &mut self.value {
            SourceKind::Sequence(values) => {
                for value in values {
                    value.set_tagged(tagged);
                }
            }
            SourceKind::Mapping(values) => {
                for value in values.values_mut() {
                    value.set_tagged(tagged);
                }
            }
            SourceKind::Scalar => {}
        }
    }

    fn get(&self, key: &str) -> Option<&Self> {
        match &self.value {
            SourceKind::Mapping(values) => values.get(key),
            _ => None,
        }
    }

    fn index(&self, index: usize) -> Option<&Self> {
        match &self.value {
            SourceKind::Sequence(values) => values.get(index),
            _ => None,
        }
    }

    fn string(&self, content: &str) -> Option<String> {
        if self.tagged || !matches!(self.value, SourceKind::Scalar) {
            return None;
        }
        let span = self.defined.span();
        let start = usize::try_from(span.byte_offset()?).ok()?;
        let end = start.checked_add(usize::try_from(span.byte_len()?).ok()?)?;
        serde_saphyr::from_str(content.get(start..end)?).ok()
    }
}

/// 按目标设备过滤输入和输出，再交给现有类型及能力校验。
fn filter_layer(
    value: &mut serde_json::Value,
    source: Option<&SourceValue>,
    content: &str,
    device: &DeviceDefinition,
) {
    let Some(layer) = value.as_object_mut() else {
        return;
    };
    let mut discarded = Vec::new();
    if let Some(buttons) = layer
        .get_mut("buttons")
        .and_then(serde_json::Value::as_object_mut)
    {
        buttons.retain(|name, binding| {
            let supported = device
                .input_buttons
                .iter()
                .any(|button| *button != GamepadButton::TouchpadClick && button.name() == name);
            let keep = supported
                && filter_binding(
                    binding,
                    source
                        .and_then(|v| v.get("buttons"))
                        .and_then(|v| v.get(name)),
                    content,
                    device,
                );
            if !keep {
                discarded.push(format!("button_{name}"));
            }
            keep
        });
    }
    let has_touchpad = device.input_buttons.contains(&GamepadButton::TouchpadClick);
    if !has_touchpad {
        layer.remove("touchpad");
    } else if let Some(touchpad) = layer
        .get_mut("touchpad")
        .and_then(serde_json::Value::as_object_mut)
    {
        for side in ["left", "right"] {
            if let Some(region) = touchpad
                .get_mut(side)
                .and_then(serde_json::Value::as_object_mut)
            {
                for action in ["touch", "press"] {
                    if let Some(binding) = region.get_mut(action)
                        && !binding.is_null()
                        && !filter_binding(
                            binding,
                            source
                                .and_then(|v| v.get("touchpad"))
                                .and_then(|v| v.get(side))
                                .and_then(|v| v.get(action)),
                            content,
                            device,
                        )
                    {
                        *binding = serde_json::Value::Null;
                        discarded.push(format!("touchpad_{side}_{action}"));
                    }
                }
            }
        }
    }
    for axis in ["left_stick", "right_stick", "left_trigger", "right_trigger"] {
        if let Some(plugin) = layer.get_mut(axis).and_then(|axis| axis.get_mut("plugin")) {
            filter_control_id(
                plugin,
                source
                    .and_then(|v| v.get(axis))
                    .and_then(|v| v.get("plugin")),
                content,
            );
        }
    }
    if let Some(config) = layer
        .get_mut("plugin_config")
        .and_then(serde_json::Value::as_object_mut)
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
                    filter_control_id(
                        target,
                        source
                            .and_then(|v| v.get("plugin_config"))
                            .and_then(|v| v.get(slot))
                            .and_then(|v| v.get("target")),
                        content,
                    );
                }
                true
            } else {
                false
            }
        });
    }
}

fn filter_binding(
    value: &mut serde_json::Value,
    source: Option<&SourceValue>,
    content: &str,
    device: &DeviceDefinition,
) -> bool {
    let Some(target) = value
        .get_mut("target")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return true;
    };
    restore_string(
        target.get_mut("keyboard"),
        source
            .and_then(|v| v.get("target"))
            .and_then(|v| v.get("keyboard")),
        content,
        true,
    );
    let recognized = ["gamepad", "keyboard", "mouse", "system", "plugin"];
    if !target.is_empty() && !target.keys().any(|key| recognized.contains(&key.as_str())) {
        return false;
    }
    target.retain(|key, _| recognized.contains(&key.as_str()));
    if target.len() > 1 {
        return true;
    }
    if let Some(plugin) = target.get_mut("plugin") {
        filter_control_id(
            plugin,
            source
                .and_then(|v| v.get("target"))
                .and_then(|v| v.get("plugin")),
            content,
        );
    }
    !target
        .get("gamepad")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|name| {
            !outputs::buttons(device.kind)
                .iter()
                .any(|button| button.name() == name)
        })
}

fn filter_control_id(value: &mut serde_json::Value, source: Option<&SourceValue>, content: &str) {
    if let Some(id) = value.as_object_mut() {
        id.retain(|key, _| key == "plugin" || key == "id");
        for key in ["plugin", "id"] {
            restore_string(
                id.get_mut(key),
                source.and_then(|v| v.get(key)),
                content,
                false,
            );
        }
    }
}

fn restore_string(
    value: Option<&mut serde_json::Value>,
    source: Option<&SourceValue>,
    content: &str,
    boolean_only: bool,
) {
    if let Some(value) = value
        && if boolean_only {
            value.is_boolean()
        } else {
            !value.is_string()
        }
        && let Some(text) = source.and_then(|source| source.string(content))
    {
        *value = text.into();
    }
}

#[cfg(test)]
#[path = "../../tests/src/settings/profile_test.rs"]
mod tests;
