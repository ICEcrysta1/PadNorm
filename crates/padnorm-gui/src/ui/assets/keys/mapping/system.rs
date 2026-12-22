use padnorm_core::mapping::SystemButton;

pub(super) fn icon(key: SystemButton) -> &'static str {
    use SystemButton::*;

    match key {
        Shift0 => include_str!("../System/Vector/shift0.svg"),
        Shift1 => include_str!("../System/Vector/shift1.svg"),
        Shift2 => include_str!("../System/Vector/shift2.svg"),
        Shift3 => include_str!("../System/Vector/shift3.svg"),
    }
}
