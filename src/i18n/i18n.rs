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
