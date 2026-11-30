//! 本地插件偏好的读取、校验和损坏恢复。

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use padnorm_plugin_api::ConfigValue;
use serde::Deserialize;
use serde::Serialize;

use super::Registry;

pub(super) type Preferences = BTreeMap<String, Preference>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Preference {
    pub enabled: bool,
    pub last_used: u64,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) config: BTreeMap<String, ConfigValue>,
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

pub(super) fn read_preferences(path: &Path) -> io::Result<Preferences> {
    use crate::files::io::read_if_present;
    use crate::files::io::repair_file;

    let Some(text) = read_if_present(path)? else {
        return Ok(Preferences::new());
    };
    if let Ok(preferences) = serde_saphyr::from_str::<Preferences>(&text) {
        return Ok(preferences);
    }
    let salvaged = repair_preferences(&text);
    let yaml = serde_saphyr::to_string(&salvaged).map_err(io::Error::other)?;
    let current = repair_file(path, Some(&text), &yaml)?;
    Ok(parse_preferences(&current))
}

/// 严格解析偏好，损坏则抢救可识别条目（read_preferences 与 save 共用）。
pub(super) fn parse_preferences(text: &str) -> Preferences {
    serde_saphyr::from_str(text).unwrap_or_else(|_| repair_preferences(text))
}

/// 松散解析损坏的 plugins.yaml，捡回能识别的偏好条目，认不出的丢弃（整体乱码则空默认）。
fn repair_preferences(content: &str) -> Preferences {
    use serde_json::Value;
    let Ok(root) = serde_saphyr::from_str::<BTreeMap<String, Value>>(content) else {
        return Preferences::new();
    };
    root.into_iter()
        .filter_map(|(guid, value)| {
            serde_json::from_value::<Preference>(value)
                .ok()
                .map(|preference| (guid, preference))
        })
        .collect()
}

pub(super) fn with_preferences(mut registry: Registry) -> io::Result<Registry> {
    registry.preferences = read_preferences(&preferences_path()?)?;
    Ok(registry)
}

#[cfg(test)]
#[path = "../../tests/src/plugins/preferences_test.rs"]
mod tests;
