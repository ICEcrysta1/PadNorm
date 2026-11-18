use super::*;
use crate::mapping::dualsense::Button as DualSenseButton;

fn device() -> &'static DeviceDefinition {
    crate::devices::gamepad::find("xbox_360").unwrap()
}

#[test]
fn xbox_profiles_reject_ds_targets_and_keep_namespaces_on_roundtrip() {
    let mut profile = Profile::for_device(device());
    profile.buttons.get_mut(&Button::A).unwrap().target = Button::DpadUp.into();
    let yaml = profile.to_yaml().unwrap();
    assert_eq!(Profile::parse_for_device(&yaml, device()).unwrap(), profile);
    assert!(yaml.contains("xbox: dpad_up"));
    assert!(
        Profile::parse_for_device(&yaml.replace("xbox: dpad_up", "keyboard: w"), device()).is_ok()
    );
    assert!(
        Profile::parse_for_device(
            &yaml.replace("xbox: dpad_up", "xbox: a\n      mouse: left"),
            device()
        )
        .is_err()
    );
    profile.buttons.get_mut(&Button::A).unwrap().target = DualSenseButton::Cross.into();
    assert!(profile.validate_for_device(device()).is_err());
}
