//! 编译期文案；静态文字不分配内存，格式化沿用 Rust 的编译期参数检查。

use std::sync::{
    LazyLock,
    atomic::{AtomicU8, Ordering},
};

use tokio::sync::watch;

use crate::settings::Language;

#[path = "locales/de.rs"]
pub(crate) mod de;
#[path = "locales/en.rs"]
pub(crate) mod en;
#[path = "locales/fr.rs"]
pub(crate) mod fr;
#[path = "locales/ja.rs"]
pub(crate) mod ja;
#[path = "locales/ko.rs"]
pub(crate) mod ko;
#[path = "locales/zh-hans.rs"]
pub(crate) mod zh_hans;
#[path = "locales/zh-hant.rs"]
pub(crate) mod zh_hant;

// 由统一配置路径应用语言；显示时只读原子值，插件通过通知接收变化。
static LANGUAGE: AtomicU8 = AtomicU8::new(0);
static LANGUAGE_UPDATES: LazyLock<watch::Sender<Language>> =
    LazyLock::new(|| watch::channel(language()).0);

pub(crate) fn language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        0 => Language::ZhHans,
        1 => Language::ZhHant,
        3 => Language::Ja,
        4 => Language::Ko,
        5 => Language::Fr,
        6 => Language::De,
        _ => Language::En,
    }
}

pub(crate) fn set_language(language: Language) {
    if LANGUAGE.swap(language as u8, Ordering::Relaxed) != language as u8 {
        LANGUAGE_UPDATES.send_replace(language);
    }
}

pub(crate) fn subscribe() -> watch::Receiver<Language> {
    LANGUAGE_UPDATES.subscribe()
}

macro_rules! i18n {
    ($key:ident) => {
        match $crate::i18n::language() {
            $crate::settings::Language::ZhHans => $crate::i18n::zh_hans::message!($key),
            $crate::settings::Language::ZhHant => $crate::i18n::zh_hant::message!($key),
            $crate::settings::Language::En => $crate::i18n::en::message!($key),
            $crate::settings::Language::Ja => $crate::i18n::ja::message!($key),
            $crate::settings::Language::Ko => $crate::i18n::ko::message!($key),
            $crate::settings::Language::Fr => $crate::i18n::fr::message!($key),
            $crate::settings::Language::De => $crate::i18n::de::message!($key),
        }
    };
    ($key:ident, $($args:tt)*) => {
        match $crate::i18n::language() {
            $crate::settings::Language::ZhHans => format!($crate::i18n::zh_hans::message!($key), $($args)*),
            $crate::settings::Language::ZhHant => format!($crate::i18n::zh_hant::message!($key), $($args)*),
            $crate::settings::Language::En => format!($crate::i18n::en::message!($key), $($args)*),
            $crate::settings::Language::Ja => format!($crate::i18n::ja::message!($key), $($args)*),
            $crate::settings::Language::Ko => format!($crate::i18n::ko::message!($key), $($args)*),
            $crate::settings::Language::Fr => format!($crate::i18n::fr::message!($key), $($args)*),
            $crate::settings::Language::De => format!($crate::i18n::de::message!($key), $($args)*),
        }
    };
}

impl std::fmt::Display for crate::CleanupError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::Cleanup;

        let error = &self.operation;
        let rollback = &self.cleanup;
        let context = match self.context {
            Cleanup::FileWrite => i18n!(err_cleanup_write),
            Cleanup::ProfileRename => {
                return formatter.write_str(&i18n!(
                    err_mapping_rename_rollback,
                    error = error,
                    rollback = rollback
                ));
            }
            Cleanup::ProfileDelete => {
                return formatter.write_str(&i18n!(
                    err_mapping_delete_rollback,
                    error = error,
                    rollback = rollback
                ));
            }
            Cleanup::PluginRestore => i18n!(err_plugin_restore),
            Cleanup::PluginDirectory => i18n!(err_plugin_cleanup_directory),
            #[cfg(windows)]
            Cleanup::Keyboard => i18n!(err_device_release_keyboard),
            #[cfg(windows)]
            Cleanup::Mouse => i18n!(err_device_release_mouse),
            #[cfg(windows)]
            Cleanup::Device => i18n!(err_device_restore),
        };
        formatter.write_str(&i18n!(
            err_cleanup,
            previous = error,
            context = context,
            error = rollback
        ))
    }
}

impl std::fmt::Display for crate::mapping::gamepad::inputs::ReportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(i18n!(err_device_dualsense_report))
    }
}

#[cfg(windows)]
impl std::fmt::Display for crate::mapping::send_input::InputAction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&match self {
            Self::Keyboard(key, pressed) => {
                let action = if *pressed {
                    i18n!(err_input_press)
                } else {
                    i18n!(err_input_release)
                };
                i18n!(err_input_keyboard, key = key, action = action)
            }
            Self::Mouse(action, pressed) => {
                let verb = if *pressed {
                    i18n!(err_input_output)
                } else {
                    i18n!(err_input_release)
                };
                i18n!(err_input_mouse, action = action, verb = verb)
            }
        })
    }
}

#[cfg(windows)]
impl std::fmt::Display for crate::mapping::send_input::SendInputError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&match self {
            Self::Failed(context, error) => {
                i18n!(err_input_send_failed, context = context, error = error)
            }
            Self::Rejected(context, sent) => {
                i18n!(err_input_rejected, context = context, sent = sent)
            }
        })
    }
}

#[cfg(windows)]
impl std::fmt::Display for crate::mapping::gamepad::DeviceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::mapping::gamepad::DeviceError::*;

        formatter.write_str(match self {
            BluetoothReport => i18n!(err_device_bluetooth_report),
            ReportId => i18n!(err_device_report_id),
            HidDescriptor => i18n!(err_device_hid_descriptor),
            HidPath => i18n!(err_device_hid_path),
            Property => i18n!(err_device_property),
            InstanceKind => i18n!(err_device_instance_kind),
            UsbPort => i18n!(err_device_usb_port),
            UsbIpPort => i18n!(err_device_usbip_port),
            BusCreate => i18n!(err_device_bus_create),
            XInputSlots => i18n!(err_device_xinput_slots),
            XboxAttach => i18n!(err_device_xbox_attach),
            XboxFeedback => i18n!(err_device_xbox_feedback),
            XInputReady => i18n!(err_device_xinput_ready),
            XboxFeedbackLock => i18n!(err_device_xbox_feedback_lock),
            XboxSubmit => i18n!(err_device_xbox_submit),
            DualSenseBackend => i18n!(err_device_dualsense_backend),
            RawQueue => i18n!(err_device_raw_queue),
            PluginReaperPanicked => i18n!(err_plugin_reaper_panicked),
            UsbIpStart(address) => {
                return formatter.write_str(&i18n!(err_device_usbip_start, address));
            }
            RawAttach(model) => {
                return formatter.write_str(&i18n!(err_device_raw_attach, model));
            }
            Disconnected(model) => {
                return formatter.write_str(&i18n!(err_device_disconnected, model));
            }
            Library(path, error) => {
                return formatter.write_str(&i18n!(
                    err_device_library,
                    path.display(),
                    error = error
                ));
            }
            SdlLoad(path, error) => {
                return formatter.write_str(&i18n!(
                    err_device_sdl_load,
                    path.display(),
                    error = error
                ));
            }
        })
    }
}

#[cfg(windows)]
impl std::fmt::Display for crate::mapping::gamepad::device::HidHideError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::mapping::gamepad::device::HidHideError::*;

        formatter.write_str(match self {
            Busy => i18n!(err_hidhide_busy),
            ListLength => i18n!(err_hidhide_list_length),
            StateLength => i18n!(err_hidhide_state_length),
            IsolationAck => i18n!(err_hidhide_isolation_ack),
            RestoreTimeout => i18n!(err_hidhide_restoring),
            GuardianRestore(status) => {
                return formatter.write_str(&i18n!(err_hidhide_guardian_restore, status = status));
            }
            Inverse => i18n!(err_hidhide_inverse),
            DisabledEntries => i18n!(err_hidhide_disabled_entries),
            GuardianReady(result) => {
                return formatter.write_str(&i18n!(err_hidhide_guardian_ready, result = result));
            }
            StartupChanged => i18n!(err_hidhide_startup_changed),
            SuspendEncoding => i18n!(err_device_suspend_encoding),
            SuspendArguments => i18n!(err_device_suspend_arguments),
            CycleInstance => i18n!(err_device_cycle_instance),
            CycleStatus(status) => {
                return formatter.write_str(&i18n!(err_device_cycle_status, status = status));
            }
            ReenumerationTimeout => i18n!(err_device_reenumeration_timeout),
            InvalidInstance => i18n!(err_device_invalid_instance),
            TaskTimeout => i18n!(err_device_task_timeout),
            TaskFailed(exit_code) => {
                return formatter.write_str(&i18n!(err_device_task_failed, exit_code = exit_code));
            }
            SuspendReady => i18n!(err_device_suspend_ready),
            SuspendTimeout => i18n!(err_device_suspend_timeout),
        })
    }
}

impl std::fmt::Display for crate::mapping::ValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::mapping::{TargetRole, ValidationError::*};

        formatter.write_str(match self {
            CurveStrength => i18n!(err_mapping_curve_strength),
            CurvePoints => i18n!(err_mapping_curve_points),
            Sensitivity => i18n!(err_mapping_sensitivity),
            Actuation => i18n!(err_mapping_actuation),
            Deadzone => i18n!(err_mapping_deadzone),
            ShiftTurbo => i18n!(err_mapping_shift_turbo),
            TurboInterval => i18n!(err_mapping_turbo_interval),
            TurboJitter => i18n!(err_mapping_turbo_jitter),
            TargetSyntax => i18n!(err_mapping_target_syntax),
            EmptyTarget => i18n!(err_mapping_empty_target),
            UnknownTarget(field) => {
                return formatter.write_str(&i18n!(
                    err_mapping_unknown_target,
                    field = field,
                    expected = i18n!(err_mapping_target_syntax)
                ));
            }
            SingleTarget => i18n!(err_mapping_single_target),
            UnsupportedTarget {
                device,
                role,
                button,
            } => {
                let role = match role {
                    TargetRole::Button => i18n!(err_mapping_target_button),
                    TargetRole::Touchpad => i18n!(err_mapping_touchpad_target),
                };
                return formatter.write_str(&i18n!(
                    err_mapping_unsupported_target,
                    device,
                    role = role,
                    button = button
                ));
            }
        })
    }
}
