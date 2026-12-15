//! 本地插件偏好的读取、校验和损坏恢复。

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::ConfigValues;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use super::Registry;
use super::manifest::validate_guid;

pub(super) type Preferences = BTreeMap<String, Preference>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Preference {
    pub enabled: bool,
    pub last_used: u64,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) config: ConfigValues,
}

impl Default for Preference {
    fn default() -> Self {
        Self {
            enabled: true,
            last_used: 0,
            config: BTreeMap::new(),
        }
    }
}

pub(super) fn preferences_path() -> io::Result<PathBuf> {
    Ok(crate::files::directory()?.join("plugins.yaml"))
}

pub(super) fn read_preferences(path: &Path, registry: &Registry) -> io::Result<Preferences> {
    use fs_kit::read_if_present;
    use fs_kit::repair_file;

    let Some(text) = read_if_present(path)? else {
        return Ok(Preferences::new());
    };
    if let Some(preferences) = decode_preferences(&text) {
        return Ok(preferences);
    }
    // 已有文件完全不可解析时，不能把所有插件当成没有偏好记录的手动安装。
    let salvaged = repair_preferences(&text).unwrap_or_else(|_| {
        registry
            .manifests()
            .iter()
            .map(|manifest| {
                (
                    manifest.guid.clone(),
                    Preference {
                        enabled: false,
                        ..Default::default()
                    },
                )
            })
            .collect()
    });
    let yaml = serde_saphyr::to_string(&salvaged).map_err(io::Error::other)?;
    let current = repair_file(path, Some(&text), &yaml)?;
    parse_preferences(&current)
}

/// 保存时若磁盘原文已经无法解析，保留现有文件和运行中的注册快照。
pub(super) fn parse_preferences(text: &str) -> io::Result<Preferences> {
    decode_preferences(text).map_or_else(|| repair_preferences(text), Ok)
}

fn decode_preferences(text: &str) -> Option<Preferences> {
    let preferences: Preferences = serde_saphyr::from_str(text).ok()?;
    preferences
        .keys()
        .all(|guid| {
            validate_guid(guid).is_ok() && !guid.bytes().any(|byte| byte.is_ascii_uppercase())
        })
        .then_some(preferences)
}

/// 偏好与映射覆盖都逐项修复，不让一个失效的按键清空其它配置或解除停用。
pub(crate) fn repair_config_values(values: Option<&Value>) -> ConfigValues {
    let Some(fields) = values.and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    fields
        .iter()
        .filter_map(|(id, value)| Some((id.clone(), ConfigValue::deserialize(value).ok()?)))
        .collect()
}

fn repair_preferences(content: &str) -> io::Result<Preferences> {
    let root: BTreeMap<String, Value> =
        serde_saphyr::from_str(content).map_err(io::Error::other)?;
    let mut preferences = Preferences::new();
    for (guid, value) in root {
        if validate_guid(&guid).is_err() {
            continue;
        }
        // 条目或启停字段损坏时保持停用。同一 GUID 大小写冲突时，停用优先。
        let preference = preferences.entry(guid.to_ascii_lowercase()).or_default();
        preference.enabled &= value.is_object()
            && value
                .get("enabled")
                .is_none_or(|enabled| enabled.as_bool() == Some(true));
        if let Some(last_used) = value.get("last_used").and_then(Value::as_u64) {
            preference.last_used = last_used;
        }
        preference
            .config
            .extend(repair_config_values(value.get("config")));
    }
    Ok(preferences)
}

pub(super) fn with_preferences(mut registry: Registry) -> io::Result<Registry> {
    registry.preferences = read_preferences(&preferences_path()?, &registry)?;
    Ok(registry)
}

#[cfg(test)]
#[path = "../../tests/src/plugins/preferences_test.rs"]
mod tests;
