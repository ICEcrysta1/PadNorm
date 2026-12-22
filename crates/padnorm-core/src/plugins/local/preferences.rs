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

use super::registry::PluginEntry;
use super::registry::PluginSource;
use super::registry::Registry;
use crate::integrations::errors::error_at;
use crate::plugins::package::manifest::invalid;
use crate::plugins::package::manifest::validate_guid;

pub(super) type Preferences = BTreeMap<String, Preference>;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Preference {
    pub(super) id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    directory: Option<PathBuf>,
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

pub(super) fn read_preferences(
    path: &Path,
    edit: impl Fn(&mut Preferences) -> bool,
) -> io::Result<Preferences> {
    ConfigFile::read(path)?
        .load_with(|file| {
            let (mut preferences, repaired) = decode_preferences(file)?;
            if edit(&mut preferences) || repaired {
                write_preferences(file, &preferences)
            } else {
                Ok(preferences)
            }
        })
        .map_err(|error| error_at(path, error))
}

/// 只在目录删除已提交后调用。中断恢复时重复清理也不会重写无关记录。
pub(super) fn forget_directory(directory: &Path) -> io::Result<()> {
    let library = super::registry::directory()?;
    let relative = directory.strip_prefix(library).map_err(io::Error::other)?;
    read_preferences(&preferences_path()?, |preferences| {
        let before = preferences.len();
        preferences.retain(|_, item| item.directory.as_deref() != Some(relative));
        before != preferences.len()
    })
    .map(drop)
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
        if let Some(directory) = value.get("directory").and_then(Value::as_str) {
            preference.directory = Some(directory.into());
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

impl Preference {
    #[cfg(padnorm_desktop)]
    pub(super) fn bind(&mut self, id: &str, directory: PathBuf) {
        id.clone_into(&mut self.id);
        self.directory = Some(directory);
    }
}

impl PluginEntry {
    pub(super) fn relative_directory(&self) -> PathBuf {
        Path::new(self.source.folder()).join(self.directory.file_name().unwrap_or_default())
    }
}

impl Registry {
    // 同 GUID 的另一个目录不能接管原插件的启用状态、配置或仓库。
    pub(super) fn apply_preferences(&mut self, mut preferences: Preferences) -> Preferences {
        let unmatched = preferences
            .extract_if(.., |guid, item| {
                PluginSource::ALL
                    .into_iter()
                    .filter_map(|source| self.installed(source, guid))
                    .max_by_key(|entry| entry.is_registered())
                    .is_none_or(|entry| {
                        !entry.matches_identity(guid, &item.id)
                            || item.directory.as_ref() != Some(&entry.relative_directory())
                    })
            })
            .collect();
        self.preferences = preferences;
        unmatched
    }
}

pub(super) fn with_preferences(mut registry: Registry) -> io::Result<Registry> {
    let preferences = read_preferences(&preferences_path()?, |preferences| {
        // 未记录目录时，只能绑定唯一匹配项，不能把启用状态交给排序靠前的副本。
        let mut changed = false;
        for (guid, item) in preferences
            .iter_mut()
            .filter(|(_, item)| item.directory.is_none())
        {
            let mut matches = registry.entries().iter().filter(|entry| {
                (item.repository.is_none() || entry.source == PluginSource::Online)
                    && entry.manifest.as_ref().is_some_and(|manifest| {
                        manifest.guid == *guid && (item.id.is_empty() || item.id == manifest.id)
                    })
            });
            if let Some(entry) = matches.next()
                && matches.next().is_none()
                && entry.is_registered()
            {
                item.directory = Some(entry.relative_directory());
                changed = true;
            }
        }
        changed
    })?;
    registry.apply_preferences(preferences);
    Ok(registry)
}

#[cfg(test)]
#[path = "../../../tests/src/plugins/local/preferences_test.rs"]
mod tests;
