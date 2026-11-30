use std::fmt;

use super::message;
use crate::mapping::keyboard::Key;
use crate::mapping::mouse::Action;
use crate::mapping::system::Button;

pub(crate) fn context(label: impl fmt::Display, message: impl fmt::Display) -> String {
    message::message_context(&label, &message)
}

impl crate::messages::Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mapping => message::message_mapping(),
            Self::Settings => message::message_settings(),
            Self::Isolation => message::message_isolation(),
            Self::Plugin => message::message_plugin(),
            Self::Device => message::message_device(),
            Self::App => message::message_app(),
        }
    }
}

#[cfg(not(test))]
pub(crate) fn notification_line(item: &crate::messages::Notification) -> String {
    format!("[{}] {}\n", item.category.label(), item.message)
}

#[derive(Debug)]
struct FileError(std::path::PathBuf, std::io::Error);

impl fmt::Display for FileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&context(self.0.display(), &self.1))
    }
}

impl std::error::Error for FileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.1)
    }
}

pub(crate) fn error_at(path: &std::path::Path, error: std::io::Error) -> std::io::Error {
    std::io::Error::new(error.kind(), FileError(path.to_owned(), error))
}
impl fmt::Display for Key {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ControlLeft => message::key_control_left(),
            Self::ControlRight => message::key_control_right(),
            Self::ShiftLeft => message::key_shift_left(),
            Self::ShiftRight => message::key_shift_right(),
            Self::AltLeft => message::key_alt_left(),
            Self::AltRight => message::key_alt_right(),
            Self::MetaLeft => message::key_meta_left(),
            Self::MetaRight => message::key_meta_right(),
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::E => "E",
            Self::F => "F",
            Self::G => "G",
            Self::H => "H",
            Self::I => "I",
            Self::J => "J",
            Self::K => "K",
            Self::L => "L",
            Self::M => "M",
            Self::N => "N",
            Self::O => "O",
            Self::P => "P",
            Self::Q => "Q",
            Self::R => "R",
            Self::S => "S",
            Self::T => "T",
            Self::U => "U",
            Self::V => "V",
            Self::W => "W",
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Digit0 => "0",
            Self::Digit1 => "1",
            Self::Digit2 => "2",
            Self::Digit3 => "3",
            Self::Digit4 => "4",
            Self::Digit5 => "5",
            Self::Digit6 => "6",
            Self::Digit7 => "7",
            Self::Digit8 => "8",
            Self::Digit9 => "9",
            Self::Escape => "Esc",
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::F13 => "F13",
            Self::F14 => "F14",
            Self::F15 => "F15",
            Self::F16 => "F16",
            Self::F17 => "F17",
            Self::F18 => "F18",
            Self::F19 => "F19",
            Self::F20 => "F20",
            Self::F21 => "F21",
            Self::F22 => "F22",
            Self::F23 => "F23",
            Self::F24 => "F24",
            Self::PrintScreen => "Print Screen",
            Self::ScrollLock => "Scroll Lock",
            Self::Pause => "Pause",
            Self::Backquote => "`",
            Self::Minus => "-",
            Self::Equal => "=",
            Self::Backspace => "Backspace",
            Self::Tab => "Tab",
            Self::BracketLeft => "[",
            Self::BracketRight => "]",
            Self::Backslash => "\\",
            Self::CapsLock => "Caps Lock",
            Self::Semicolon => ";",
            Self::Quote => "'",
            Self::Enter => "Enter",
            Self::Comma => ",",
            Self::Period => ".",
            Self::Slash => "/",
            Self::Space => message::key_space(),
            Self::ContextMenu => message::key_context_menu(),
            Self::Insert => "Insert",
            Self::Delete => "Delete",
            Self::Home => "Home",
            Self::End => "End",
            Self::PageUp => "Page Up",
            Self::PageDown => "Page Down",
            Self::ArrowUp => "↑",
            Self::ArrowDown => "↓",
            Self::ArrowLeft => "←",
            Self::ArrowRight => "→",
            Self::NumLock => "Num Lock",
            Self::Numpad0 => message::key_numpad0(),
            Self::Numpad1 => message::key_numpad1(),
            Self::Numpad2 => message::key_numpad2(),
            Self::Numpad3 => message::key_numpad3(),
            Self::Numpad4 => message::key_numpad4(),
            Self::Numpad5 => message::key_numpad5(),
            Self::Numpad6 => message::key_numpad6(),
            Self::Numpad7 => message::key_numpad7(),
            Self::Numpad8 => message::key_numpad8(),
            Self::Numpad9 => message::key_numpad9(),
            Self::NumpadDivide => message::key_numpad_divide(),
            Self::NumpadMultiply => message::key_numpad_multiply(),
            Self::NumpadSubtract => message::key_numpad_subtract(),
            Self::NumpadAdd => message::key_numpad_add(),
            Self::NumpadEnter => message::key_numpad_enter(),
            Self::NumpadDecimal => message::key_numpad_decimal(),
            Self::IntlBackslash => "ISO \\",
            Self::VolumeMute => message::key_volume_mute(),
            Self::VolumeDown => message::key_volume_down(),
            Self::VolumeUp => message::key_volume_up(),
            Self::MediaPlayPause => message::key_media_play_pause(),
            Self::MediaStop => message::key_media_stop(),
            Self::MediaTrackNext => message::key_media_track_next(),
            Self::MediaTrackPrevious => message::key_media_track_previous(),
        })
    }
}

impl fmt::Display for Action {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Left => message::mouse_left(),
            Self::Right => message::mouse_right(),
            Self::Middle => message::mouse_middle(),
            Self::X1 => message::mouse_x1(),
            Self::X2 => message::mouse_x2(),
            Self::WheelUp => message::mouse_wheel_up(),
            Self::WheelDown => message::mouse_wheel_down(),
            Self::WheelLeft => message::mouse_wheel_left(),
            Self::WheelRight => message::mouse_wheel_right(),
        })
    }
}

impl fmt::Display for Button {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Shift{}", self.layer())
    }
}

/// 展示时使用当前语言，原始译文随声明保留，语言切换无需重读文件。
pub(crate) fn localized_text<'a>(
    text: &'a padnorm_plugin_api::LocalizedText,
    default_language: Option<&str>,
) -> &'a str {
    text.get(
        super::language().code(),
        default_language.unwrap_or(padnorm_plugin_api::DEFAULT_LANGUAGE),
    )
}

impl fmt::Display for crate::CleanupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        use crate::Cleanup;

        let error = &self.operation;
        let rollback = &self.cleanup;
        let context = match self.context {
            Cleanup::FileWrite => message::err_cleanup_write(),
            Cleanup::ProfileRename => {
                return formatter
                    .write_str(&message::err_mapping_rename_rollback(&error, &rollback));
            }
            Cleanup::ProfileDelete => {
                return formatter
                    .write_str(&message::err_mapping_delete_rollback(&error, &rollback));
            }
            Cleanup::PluginRestore => message::err_plugin_restore(),
            Cleanup::PluginDirectory => message::err_plugin_cleanup_directory(),
            #[cfg(padnorm_desktop)]
            Cleanup::Keyboard => message::err_device_release_keyboard(),
            #[cfg(padnorm_desktop)]
            Cleanup::Mouse => message::err_device_release_mouse(),
            #[cfg(padnorm_desktop)]
            Cleanup::Device => message::err_device_restore(),
        };
        formatter.write_str(&message::err_cleanup(&error, &context, &rollback))
    }
}

impl fmt::Display for crate::mapping::ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        use crate::mapping::TargetRole;
        use crate::mapping::ValidationError::*;

        formatter.write_str(match self {
            CurveStrength => message::err_mapping_curve_strength(),
            CurvePoints => message::err_mapping_curve_points(),
            Sensitivity => message::err_mapping_sensitivity(),
            Actuation => message::err_mapping_actuation(),
            Deadzone => message::err_mapping_deadzone(),
            ShiftTurbo => message::err_mapping_shift_turbo(),
            TurboInterval => message::err_mapping_turbo_interval(),
            TurboJitter => message::err_mapping_turbo_jitter(),
            TargetSyntax => message::err_mapping_target_syntax(),
            EmptyTarget => message::err_mapping_empty_target(),
            UnknownTarget(field) => {
                return formatter.write_str(&message::err_mapping_unknown_target(
                    &field,
                    &(message::err_mapping_target_syntax()),
                ));
            }
            SingleTarget => message::err_mapping_single_target(),
            UnsupportedTarget {
                device,
                role,
                button,
            } => {
                let role = match role {
                    TargetRole::Button => message::err_mapping_target_button(),
                    TargetRole::Touchpad => message::err_mapping_touchpad_target(),
                };
                return formatter.write_str(&message::err_mapping_unsupported_target(
                    &device, &role, &button,
                ));
            }
        })
    }
}

#[cfg(padnorm_desktop)]
pub(crate) use desktop::*;

#[cfg(padnorm_desktop)]
mod desktop {
    use std::fmt;

    use super::message;

    pub(crate) const APP_NAME: &str = "PadNorm";
    pub(crate) const APP_BRAND: &str = "PadNorm / CONTROL";
    pub(crate) const APP_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
    pub(crate) const HERTZ: &str = " Hz";
    pub(crate) const MICROSECONDS: &str = " µs";
    pub(crate) const PERCENT_SCALE_LABELS: (&str, &str, &str) = ("0", "100", "100%");

    pub(crate) fn with_unit(value: impl fmt::Display, unit: &str) -> String {
        format!("{value}{unit}")
    }

    pub(crate) fn version(value: &str) -> String {
        format!("v{value}")
    }

    pub(crate) fn plugin_id(id: &str) -> String {
        format!("ID · {id}")
    }

    pub(crate) fn detail(label: impl fmt::Display, value: impl fmt::Display) -> String {
        format!("{label} · {value}")
    }

    pub(crate) fn status_with_bullet(status: &str) -> String {
        format!("•  {status}")
    }

    pub(crate) fn mapping_time(duration: std::time::Duration) -> String {
        format!(" {:.0}", duration.as_secs_f64() * 1_000_000.0)
    }

    pub(crate) fn control_title(plugin: &str, control: &str) -> String {
        format!("{plugin} / {control}")
    }

    pub(crate) fn elapsed(timestamp: u64) -> String {
        use std::time::SystemTime;
        use std::time::UNIX_EPOCH;

        let age = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .saturating_sub(timestamp);
        match age {
            0..60 => message::ui_just_now().to_owned(),
            60..3600 => message::ui_minutes_ago(&(age / 60)),
            3600..86400 => message::ui_hours_ago(&(age / 3600)),
            _ => message::ui_days_ago(&(age / 86400)),
        }
    }

    pub(crate) fn button_label(
        button: crate::mapping::GamepadButton,
        model: crate::mapping::gamepad::device::models::DeviceKind,
    ) -> &'static str {
        use crate::mapping::GamepadButton;
        use crate::mapping::gamepad::device::models::DeviceKind;

        let xbox = model == DeviceKind::Xbox360 && model.output_buttons().contains(&button);
        match (xbox, button) {
            (false, button) => match button {
                GamepadButton::South => message::dualsense_cross(),
                GamepadButton::East => message::dualsense_circle(),
                GamepadButton::West => message::dualsense_square(),
                GamepadButton::North => message::dualsense_triangle(),
                GamepadButton::DpadUp => message::mapping_dpad_up(),
                GamepadButton::DpadRight => message::mapping_dpad_right(),
                GamepadButton::DpadDown => message::mapping_dpad_down(),
                GamepadButton::DpadLeft => message::mapping_dpad_left(),
                GamepadButton::LeftShoulder => message::dualsense_l1(),
                GamepadButton::RightShoulder => message::dualsense_r1(),
                GamepadButton::LeftTrigger => message::dualsense_l2(),
                GamepadButton::RightTrigger => message::dualsense_r2(),
                GamepadButton::LeftStick => message::dualsense_l3(),
                GamepadButton::RightStick => message::dualsense_r3(),
                GamepadButton::Select => message::dualsense_create(),
                GamepadButton::Start => message::dualsense_options(),
                GamepadButton::Home => message::dualsense_ps(),
                GamepadButton::Microphone => message::dualsense_mute(),
                GamepadButton::TouchpadClick => message::dualsense_touchpad_press(),
                GamepadButton::LeftFunction => message::dualsense_fn_left(),
                GamepadButton::RightFunction => message::dualsense_fn_right(),
                GamepadButton::LeftPaddle => message::dualsense_rear_left(),
                GamepadButton::RightPaddle => message::dualsense_rear_right(),
            },
            (true, button) => match button {
                GamepadButton::South => message::xbox_a(),
                GamepadButton::East => message::xbox_b(),
                GamepadButton::West => message::xbox_x(),
                GamepadButton::North => message::xbox_y(),
                GamepadButton::DpadUp => message::mapping_dpad_up(),
                GamepadButton::DpadRight => message::mapping_dpad_right(),
                GamepadButton::DpadDown => message::mapping_dpad_down(),
                GamepadButton::DpadLeft => message::mapping_dpad_left(),
                GamepadButton::LeftShoulder => message::xbox_lb(),
                GamepadButton::RightShoulder => message::xbox_rb(),
                GamepadButton::LeftTrigger => message::xbox_lt(),
                GamepadButton::RightTrigger => message::xbox_rt(),
                GamepadButton::LeftStick => message::xbox_ls(),
                GamepadButton::RightStick => message::xbox_rs(),
                GamepadButton::Select => message::xbox_back(),
                GamepadButton::Start => message::xbox_start(),
                GamepadButton::Home => message::xbox_guide(),
                _ => unreachable!("Xbox 只展示其声明的控件"),
            },
        }
    }
    impl fmt::Display for crate::mapping::Curve {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str(match self {
                Self::Linear => message::mapping_curve_linear(),
                Self::EaseIn => message::mapping_curve_ease_in(),
                Self::EaseOut => message::mapping_curve_ease_out(),
                Self::Custom => message::mapping_curve_custom(),
            })
        }
    }

    impl fmt::Display for crate::mapping::TriggerOutput {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str(match self {
                Self::Analog => message::mapping_analog_trigger(),
                Self::Digital => message::mapping_digital_trigger(),
            })
        }
    }

    pub(crate) fn percent(value: f64) -> String {
        let number = format!("{value:.2}");
        format!("{}%", number.trim_end_matches('0').trim_end_matches('.'))
    }

    pub(crate) fn sensitivity(value: f64) -> String {
        format!("{value:.2}×")
    }

    pub(crate) fn milliseconds(value: f64) -> String {
        format!("{value} ms")
    }

    impl fmt::Display for crate::mapping::injection::InputAction {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str(&match self {
                Self::Keyboard(key, pressed) => {
                    let action = if *pressed {
                        message::err_input_press()
                    } else {
                        message::err_input_release()
                    };
                    message::err_input_keyboard(&key, &action)
                }
                Self::Mouse(action, pressed) => {
                    let verb = if *pressed {
                        message::err_input_output()
                    } else {
                        message::err_input_release()
                    };
                    message::err_input_mouse(&action, &verb)
                }
            })
        }
    }

    impl fmt::Display for crate::mapping::injection::OutputError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str(&match self {
                Self::Failed(context, error) => message::err_input_send_failed(&context, &error),
                Self::Rejected(context) => message::err_input_rejected(&context),
            })
        }
    }

    impl fmt::Display for crate::mapping::gamepad::DeviceError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            use padnorm_platform::discovery::Error as DiscoveryError;
            use padnorm_platform::virtual_usb::OutputError;
            use padnorm_viiper::Error;

            use crate::mapping::gamepad::DeviceError::*;

            formatter.write_str(match self {
                Discovery(error) => match error {
                    DiscoveryError::InvalidIdentity => message::err_device_identity(),
                    DiscoveryError::InvalidProperty => message::err_device_property(),
                    DiscoveryError::UnsupportedDevice => message::err_device_unsupported(),
                    DiscoveryError::InvalidUsbPort => message::err_device_usb_port(),
                },
                Output(error) => match error {
                    OutputError::CapacityExhausted => message::err_device_xbox_capacity(),
                    OutputError::ReadyTimeout => message::err_device_xbox_ready_timeout(),
                },
                PluginReaperPanicked => message::err_plugin_reaper_panicked(),
                Viiper(error) => match error {
                    Error::UsbIpPort => message::err_device_usbip_port(),
                    Error::BusCreate => message::err_device_bus_create(),
                    Error::FeedbackLock => message::err_device_feedback_lock(),
                    Error::XboxAttach => message::err_device_xbox_attach(),
                    Error::XboxFeedback => message::err_device_xbox_feedback(),
                    Error::XboxSubmit => message::err_device_xbox_submit(),
                    Error::DualSenseAttach => message::err_device_dualsense_attach(),
                    Error::DualSenseFeedback => message::err_device_dualsense_feedback(),
                    Error::DualSenseSubmit => message::err_device_dualsense_submit(),
                    Error::UsbIpStart(address) => {
                        return formatter.write_str(&message::err_device_usbip_start(&address));
                    }
                },
                Disconnected(model) => {
                    return formatter.write_str(&message::err_device_disconnected(&model));
                }
                Library(path, error) => {
                    return formatter
                        .write_str(&message::err_device_library(&(path.display()), &error));
                }
                SdlLoad(path, error) => {
                    return formatter
                        .write_str(&message::err_device_sdl_load(&(path.display()), &error));
                }
            })
        }
    }

    impl fmt::Display for crate::mapping::gamepad::device::IsolationError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            use padnorm_platform::hiding::ErrorKind;

            let kind = self.0.kind();
            let label = match kind {
                ErrorKind::Busy => message::err_isolation_busy(),
                ErrorKind::InvalidResponse => message::err_isolation_invalid_response(),
                ErrorKind::IsolationUnconfirmed => message::err_isolation_unconfirmed(),
                ErrorKind::RestoreTimedOut => message::err_isolation_restore_timeout(),
                ErrorKind::RestoreFailed => message::err_isolation_restore_failed(),
                ErrorKind::IncompatibleSettings => message::err_isolation_incompatible_settings(),
                ErrorKind::SettingsChanged => message::err_isolation_settings_changed(),
                ErrorKind::PreparationFailed => message::err_isolation_preparation_failed(),
                ErrorKind::PreparationTimedOut => message::err_isolation_preparation_timeout(),
                ErrorKind::InvalidDevice => message::err_isolation_invalid_device(),
            };
            if matches!(
                kind,
                ErrorKind::InvalidResponse
                    | ErrorKind::RestoreFailed
                    | ErrorKind::IncompatibleSettings
                    | ErrorKind::PreparationFailed
            ) {
                formatter.write_str(&message::message_context(&label, &self.0))
            } else {
                formatter.write_str(label)
            }
        }
    }
}
