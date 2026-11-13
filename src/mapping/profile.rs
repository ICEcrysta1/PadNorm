//! 按设备协议分发配置；磁盘编辑与热加载使用同一入口。

use super::{
    ButtonBinding, GamepadButton, StickConfig, TriggerConfig,
    dualsense::{Profile as DualSenseProfile, TouchpadConfig as DualSenseTouchpadConfig},
    xbox::Profile as XboxProfile,
};
use crate::{devices::gamepad::DeviceDefinition, settings::Settings};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub(crate) enum Layer {
    DualSense(DualSenseProfile),
    Xbox(XboxProfile),
}

impl Layer {
    pub(crate) fn for_device(device: &DeviceDefinition) -> Self {
        if device.is_xbox() {
            Self::Xbox(XboxProfile::for_device(device))
        } else {
            Self::DualSense(DualSenseProfile::for_device(device))
        }
    }

    pub(crate) fn validate_for_device(&self, device: &DeviceDefinition) -> io::Result<()> {
        match self {
            Self::DualSense(profile) if !device.is_xbox() => profile.validate_for_device(device),
            Self::Xbox(profile) if device.is_xbox() => profile.validate_for_device(device),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_mapping_protocol),
            )),
        }
    }

    pub(crate) fn binding(&self, button: GamepadButton) -> Option<&ButtonBinding> {
        match (self, button) {
            (Self::DualSense(profile), GamepadButton::DualSense(button)) => {
                profile.buttons.get(&button)
            }
            (Self::Xbox(profile), GamepadButton::Xbox(button)) => profile.buttons.get(&button),
            _ => None,
        }
    }

    pub(crate) fn binding_mut(&mut self, button: GamepadButton) -> Option<&mut ButtonBinding> {
        match (self, button) {
            (Self::DualSense(profile), GamepadButton::DualSense(button)) => {
                profile.buttons.get_mut(&button)
            }
            (Self::Xbox(profile), GamepadButton::Xbox(button)) => profile.buttons.get_mut(&button),
            _ => None,
        }
    }

    pub(crate) fn touchpad(&self) -> Option<&DualSenseTouchpadConfig> {
        match self {
            Self::DualSense(profile) => Some(&profile.touchpad),
            Self::Xbox(_) => None,
        }
    }

    pub(crate) fn touchpad_mut(&mut self) -> Option<&mut DualSenseTouchpadConfig> {
        match self {
            Self::DualSense(profile) => Some(&mut profile.touchpad),
            Self::Xbox(_) => None,
        }
    }

    pub(crate) fn left_stick(&self) -> &StickConfig {
        match self {
            Self::DualSense(profile) => &profile.left_stick,
            Self::Xbox(profile) => &profile.left_stick,
        }
    }
    pub(crate) fn left_stick_mut(&mut self) -> &mut StickConfig {
        match self {
            Self::DualSense(profile) => &mut profile.left_stick,
            Self::Xbox(profile) => &mut profile.left_stick,
        }
    }
    pub(crate) fn right_stick(&self) -> &StickConfig {
        match self {
            Self::DualSense(profile) => &profile.right_stick,
            Self::Xbox(profile) => &profile.right_stick,
        }
    }
    pub(crate) fn right_stick_mut(&mut self) -> &mut StickConfig {
        match self {
            Self::DualSense(profile) => &mut profile.right_stick,
            Self::Xbox(profile) => &mut profile.right_stick,
        }
    }
    pub(crate) fn left_trigger(&self) -> &TriggerConfig {
        match self {
            Self::DualSense(profile) => &profile.left_trigger,
            Self::Xbox(profile) => &profile.left_trigger,
        }
    }
    pub(crate) fn left_trigger_mut(&mut self) -> &mut TriggerConfig {
        match self {
            Self::DualSense(profile) => &mut profile.left_trigger,
            Self::Xbox(profile) => &mut profile.left_trigger,
        }
    }
    pub(crate) fn right_trigger(&self) -> &TriggerConfig {
        match self {
            Self::DualSense(profile) => &profile.right_trigger,
            Self::Xbox(profile) => &profile.right_trigger,
        }
    }
    pub(crate) fn right_trigger_mut(&mut self) -> &mut TriggerConfig {
        match self {
            Self::DualSense(profile) => &mut profile.right_trigger,
            Self::Xbox(profile) => &mut profile.right_trigger,
        }
    }
}

/// 四层使用相同的设备配置结构，序号固定为0、1、2、3。
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Profile {
    pub(crate) layers: [Layer; 4],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileFile<T> {
    layers: [T; 4],
}

impl Profile {
    pub(crate) fn for_device(device: &DeviceDefinition) -> Self {
        Self {
            layers: std::array::from_fn(|_| Layer::for_device(device)),
        }
    }

    pub(crate) fn parse_for_device(content: &str, device: &DeviceDefinition) -> io::Result<Self> {
        let layers = if device.is_xbox() {
            let file: ProfileFile<XboxProfile> =
                serde_saphyr::from_str(content).map_err(io::Error::other)?;
            file.layers.map(Layer::Xbox)
        } else {
            let file: ProfileFile<DualSenseProfile> =
                serde_saphyr::from_str(content).map_err(io::Error::other)?;
            file.layers.map(Layer::DualSense)
        };
        let profile = Self { layers };
        profile.validate_for_device(device)?;
        Ok(profile)
    }

    pub(crate) fn validate_for_device(&self, device: &DeviceDefinition) -> io::Result<()> {
        for (index, layer) in self.layers.iter().enumerate() {
            layer.validate_for_device(device)?;
            let bindings = device
                .buttons
                .iter()
                .filter_map(|button| layer.binding(*button).copied())
                .chain(
                    layer
                        .touchpad()
                        .into_iter()
                        .flat_map(|touchpad| touchpad.bindings().into_iter().flatten()),
                );
            for binding in bindings {
                if let super::Target::System { system } = binding.target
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

    pub(crate) fn load_active(
        directory: &Path,
        settings: &Settings,
        device: &'static DeviceDefinition,
    ) -> io::Result<(PathBuf, Self)> {
        let path = settings.active_profile_path(directory, device.id)?;
        if settings.devices[device.id].active == "default.yaml" {
            crate::settings::create_if_missing(&path, &Self::for_device(device).to_yaml()?)?;
        }
        let (_, profile) = Self::read_at(&path, device)?;
        Ok((path, profile))
    }

    pub(crate) fn to_yaml(&self) -> io::Result<String> {
        let yaml = serde_saphyr::to_string(self).map_err(io::Error::other)?;
        Ok(format!(
            "# layers 按顺序配置0、1、2、3层，默认使用0层。\n\
# target 使用 {{dualsense: cross}}、{{xbox: a}}、{{keyboard: w}}、{{mouse: left}} 或 {{system: shift1}}。\n\
# 插件按钮使用 {{plugin: {{plugin: 插件GUID, id: 按钮ID}}}}，只能引用能力声明中已注册的buttons项。\n\
# 手柄目标必须属于当前型号；各层禁止映射到自身的Shift。\n\
# Shift复用toggle：false按住生效，true再次按下解除；后激活的Shift优先，解除后返回仍生效的上一层。\n\
# Shift不支持连发；保存后自动加载，无效修改不会替换当前配置。\n\
# pass_through_shift: true 时，Shift生效期间也将触发Shift的输入交给目标层映射。\n\
# buttons 管理触摸板以外的普通源键；多个源键可指向同一目标。\n\
# DS touchpad.left / right 分别设置touch（轻触）与press（按压），null保留原始输入。\n\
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

    pub(in crate::mapping) fn read_at(
        path: &Path,
        device: &DeviceDefinition,
    ) -> io::Result<(String, Self)> {
        (|| {
            let text = fs::read_to_string(path)?;
            let profile = Self::parse_for_device(&text, device)?;
            Ok((text, profile))
        })()
        .map_err(|error: io::Error| {
            io::Error::new(error.kind(), format!("{}：{error}", path.display()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::{Target, system::Button as SystemButton};

    #[test]
    fn turbo_jitter_roundtrips_for_all_devices_layers_and_touch_regions() {
        let legacy: ButtonBinding =
            serde_saphyr::from_str("target: {keyboard: n}\nturbo: true\nturbo_interval_ms: 100\n")
                .unwrap();
        assert_eq!(legacy.turbo_jitter_ms, 0);
        for device in crate::devices::gamepad::DEVICES {
            let mut profile = Profile::for_device(device);
            for layer in &mut profile.layers {
                for button in device.buttons {
                    if let Some(binding) = layer.binding_mut(*button) {
                        binding.turbo = true;
                        binding.turbo_jitter_ms = 10;
                    }
                }
                if let Some(touchpad) = layer.touchpad_mut() {
                    let binding = Some(ButtonBinding {
                        turbo_jitter_ms: 10,
                        ..legacy
                    });
                    touchpad.left.touch = binding;
                    touchpad.left.press = binding;
                    touchpad.right.touch = binding;
                    touchpad.right.press = binding;
                }
            }
            let yaml = profile.to_yaml().unwrap();
            assert_eq!(Profile::parse_for_device(&yaml, device).unwrap(), profile);
        }
    }

    #[test]
    fn layers_roundtrip_and_reject_self_shift_for_all_devices() {
        for device in crate::devices::gamepad::DEVICES {
            let mut profile = Profile::for_device(device);
            for (index, &system) in SystemButton::ALL.iter().enumerate() {
                let source = device.buttons[0];
                for layer in 0..4 {
                    profile.layers[layer].binding_mut(source).unwrap().target =
                        Target::System { system };
                    if layer == index {
                        assert!(profile.validate_for_device(device).is_err());
                    } else {
                        assert!(profile.validate_for_device(device).is_ok());
                        let yaml = profile.to_yaml().unwrap();
                        assert_eq!(Profile::parse_for_device(&yaml, device).unwrap(), profile);
                        assert!(
                            yaml.contains(&format!(
                                "system: {}",
                                system.to_string().to_lowercase()
                            ))
                        );
                    }
                    profile.layers[layer].binding_mut(source).unwrap().target = source.into();
                }
            }
            if profile.layers[0].touchpad().is_some() {
                profile.layers[1].touchpad_mut().unwrap().left.touch =
                    Some(ButtonBinding::identity(Target::System {
                        system: SystemButton::Shift1,
                    }));
                assert!(profile.validate_for_device(device).is_err());
            }
        }
        for yaml in [
            "{system: shift4}",
            "{system: shift1, keyboard: w}",
            "{system: shift1, system: shift2}",
        ] {
            assert!(serde_saphyr::from_str::<Target>(yaml).is_err());
        }
        let mut binding = ButtonBinding::identity(Target::System {
            system: SystemButton::Shift1,
        });
        binding.turbo = true;
        assert!(binding.validate().is_err());
    }
}
