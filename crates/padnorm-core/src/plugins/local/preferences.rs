//! 本地插件偏好的读取、校验和损坏恢复。

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use fs_kit::ConfigFile;
use padnorm_message::message;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::ConfigValues;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use super::registry::Registry;
use crate::integrations::errors::error_at;
use crate::plugins::package::manifest::invalid;
use crate::plugins::package::manifest::validate_guid;

pub(super) type Preferences = BTreeMap<String, Preference>;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Preference {
    pub(super) id: String,
    pub enabled: bool,
    pub last_used: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) repository: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) config: ConfigValues,
}

pub(super) fn preferences_path() -> io::Result<PathBuf> {
    Ok(crate::files::directory()?.join("plugins.yaml"))
}

pub(super) fn read_preferences(path: &Path) -> io::Result<Preferences> {
    ConfigFile::read(path)?
        .load_with(|file| {
            let (preferences, repaired) = decode_preferences(file)?;
            if repaired {
                write_preferences(file, &preferences)
            } else {
                Ok(preferences)
            }
        })
        .map_err(|error| error_at(path, error))
}

pub(super) fn decode_preferences(file: &ConfigFile<'_>) -> io::Result<(Preferences, bool)> {
    if file.bytes().is_none() {
        return Ok((Preferences::new(), false));
    }
    file.parse_or_repair(parse_preferences, |text| repair_preferences(text?))
}

pub(super) fn write_preferences(
    file: &ConfigFile<'_>,
    preferences: &Preferences,
) -> io::Result<Preferences> {
    let yaml = serde_saphyr::to_string(preferences).map_err(io::Error::other)?;
    file.write(&yaml, parse_preferences)
}

fn parse_preferences(text: &str) -> io::Result<Preferences> {
    let preferences: Preferences = serde_saphyr::from_str(text).map_err(io::Error::other)?;
    for guid in preferences.keys() {
        validate_guid(guid)?;
        if guid.bytes().any(|byte| byte.is_ascii_uppercase()) {
            return Err(invalid(message::err_plugin_invalid_guid(guid)));
        }
    }
    Ok(preferences)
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
        let enabled = value.get("enabled").and_then(Value::as_bool) == Some(true);
        let preference = preferences
            .entry(guid.to_ascii_lowercase())
            .and_modify(|previous| previous.enabled &= enabled)
            .or_insert(Preference {
                enabled,
                ..Default::default()
            });
        if let Some(last_used) = value.get("last_used").and_then(Value::as_u64) {
            preference.last_used = last_used;
        }
        if let Some(id) = value.get("id").and_then(Value::as_str) {
            preference.id = id.to_owned();
        }
        if let Some(url) = value.get("repository").and_then(Value::as_str) {
            preference.repository = Some(url.to_owned());
        }
        preference
            .config
            .extend(repair_config_values(value.get("config")));
    }
    Ok(preferences)
}

impl Registry {
    // 同一 GUID 换了声明 ID 时，不能沿用原插件的启用状态、配置或仓库。
    pub(super) fn apply_preferences(&mut self, mut preferences: Preferences) -> Preferences {
        let mut unmatched = Preferences::new();
        for manifest in self.manifests() {
            if preferences
                .get(&manifest.guid)
                .is_some_and(|item| item.id != manifest.id)
                && let Some((guid, preference)) = preferences.remove_entry(&manifest.guid)
            {
                unmatched.insert(guid, preference);
            }
        }
        self.preferences = preferences;
        unmatched
    }
}

pub(super) fn with_preferences(mut registry: Registry) -> io::Result<Registry> {
    registry.apply_preferences(read_preferences(&preferences_path()?)?);
    Ok(registry)
}

#[cfg(test)]
#[path = "../../../tests/src/plugins/local/preferences_test.rs"]
mod tests;
