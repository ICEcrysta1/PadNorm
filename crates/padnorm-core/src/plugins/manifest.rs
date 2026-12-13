//! 已安装与在线插件共用的清单、身份和配置校验。

use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use files::checked_target;
use files::read_text;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::ConfigScope;
use padnorm_plugin_api::ControlDeclaration;
use padnorm_plugin_api::DEFAULT_LANGUAGE;
use padnorm_plugin_api::Manifest;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginControlKind {
    Button,
    Stick,
    Trigger,
}

/// 已安装插件和在线预览共用的控件声明，不依赖注册或启用状态。
pub fn declared_controls(
    manifest: &Manifest,
) -> impl Iterator<Item = (PluginControlKind, &ControlDeclaration)> {
    [
        (PluginControlKind::Button, &manifest.buttons),
        (PluginControlKind::Stick, &manifest.sticks),
        (PluginControlKind::Trigger, &manifest.triggers),
    ]
    .into_iter()
    .flat_map(|(kind, items)| items.iter().map(move |item| (kind, item)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PluginCapabilities {
    pub mapping: bool,
    pub themes: bool,
}

impl PluginCapabilities {
    pub fn of(manifest: &Manifest) -> Self {
        Self {
            mapping: declared_controls(manifest).next().is_some(),
            themes: !manifest.themes.is_empty(),
        }
    }

    pub fn is_empty(self) -> bool {
        !self.mapping && !self.themes
    }

    /// 仅纯主题插件无需设备会话。没有扩展控件的普通脚本仍接收输入帧。
    pub(super) fn needs_session(self) -> bool {
        self.mapping || !self.themes
    }
}

#[cfg(padnorm_desktop)]
pub(super) fn name_text(manifest: &Manifest) -> Text {
    Text::localized(
        manifest.name.0.clone(),
        manifest
            .default_language
            .as_deref()
            .unwrap_or(DEFAULT_LANGUAGE),
    )
}

pub(super) fn read_configuration(
    directory: &Path,
    manifest: &Manifest,
) -> io::Result<padnorm_plugin_api::Configuration> {
    let Some(path) = &manifest.config else {
        return Ok(Default::default());
    };
    let text = read_text(&configuration_path(Some(directory), path)?)?;
    let configuration = serde_saphyr::from_str(&text).map_err(io::Error::other)?;
    let language = manifest.default_language.as_deref();
    validate_configuration(&configuration, language.unwrap_or(DEFAULT_LANGUAGE))?;
    Ok(configuration)
}

fn configuration_path(directory: Option<&Path>, file: &str) -> io::Result<PathBuf> {
    if file.eq_ignore_ascii_case("manifest.yaml") || file.eq_ignore_ascii_case("main.lua") {
        return Err(invalid(message::err_plugin_config_path()));
    }
    checked_target(directory, Path::new(file))
}

pub(super) fn validate_configuration(
    configuration: &padnorm_plugin_api::Configuration,
    default_language: &str,
) -> io::Result<()> {
    let mut ids = BTreeSet::new();
    for field in &configuration.fields {
        validate_id(&field.id)?;
        validate_name(&field.name, default_language)?;
        if !ids.insert(&field.id) {
            return Err(invalid(message::err_plugin_duplicate_field(&field.id)));
        }
        match &field.control {
            ConfigControl::Slider {
                min,
                max,
                step,
                value,
                ..
            } if ![min, max, step, value]
                .iter()
                .all(|value| value.is_finite())
                || min >= max
                || *step <= 0.0
                || *step > max - min
                || !(*min..=*max).contains(value) =>
            {
                return Err(invalid(message::err_plugin_slider(&field.id)));
            }
            ConfigControl::Button {
                value: Some(control),
            } if !control.is_physical_button_or_trigger() => {
                return Err(invalid(message::err_plugin_physical_control(&field.id)));
            }
            _ => {}
        }
    }
    for scope in [ConfigScope::Global, ConfigScope::Binding] {
        let mut fields = configuration
            .fields
            .iter()
            .filter(|field| field.scope == scope);
        while let Some(field) = fields.next() {
            if matches!(
                field.control,
                ConfigControl::Slider {
                    pair_with_next: true,
                    ..
                }
            ) && !fields.next().is_some_and(|next| {
                matches!(
                    next.control,
                    ConfigControl::Slider {
                        pair_with_next: false,
                        ..
                    }
                )
            }) {
                return Err(invalid(message::err_plugin_slider_pair(&field.id)));
            }
        }
    }
    Ok(())
}

/// 本地声明和在线索引共用的身份字段。
pub(super) fn validate_identity(
    id: &str,
    guid: &str,
    name: &padnorm_plugin_api::LocalizedText,
    default_language: &str,
) -> io::Result<()> {
    validate_id(id)?;
    validate_guid(guid)?;
    validate_id(default_language)?;
    validate_name(name, default_language)
}

/// 仅校验声明数据，在线预览不会分配控件引用或注册插件。
pub(super) fn validate_manifest(manifest: &Manifest) -> io::Result<()> {
    let language = manifest.default_language.as_deref();
    let language = language.unwrap_or(DEFAULT_LANGUAGE);
    validate_identity(&manifest.id, &manifest.guid, &manifest.name, language)?;
    if let Some(path) = &manifest.config {
        configuration_path(None, path)?;
    }
    for file in &manifest.files {
        validate_relative_file(file)?;
    }
    let mut ids = BTreeSet::new();
    for (_, item) in declared_controls(manifest) {
        validate_id(&item.id)?;
        validate_name(&item.name, language)?;
        if !ids.insert(&item.id) {
            return Err(invalid(message::err_plugin_duplicate_control(
                &manifest.id,
                &item.id,
            )));
        }
    }
    let mut themes = BTreeSet::new();
    for item in &manifest.themes {
        validate_id(&item.id)?;
        validate_name(&item.name, language)?;
        if !themes.insert(&item.id) {
            return Err(invalid(message::err_theme_duplicate(
                &manifest.id,
                &item.id,
            )));
        }
    }
    Ok(())
}

pub(super) fn validate_relative_file(file: &str) -> io::Result<()> {
    checked_target(None, Path::new(file))
        .map(drop)
        .map_err(|_| invalid(message::err_plugin_relative_file(file)))
}

pub(crate) fn validate_control_id(plugin: &str, id: &str) -> io::Result<()> {
    validate_guid(plugin)?;
    validate_id(id)
}

pub(super) fn validate_guid(guid: &str) -> io::Result<()> {
    if !guid.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        || !guid
            .bytes()
            .filter(|byte| *byte != b'-')
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(invalid(message::err_plugin_invalid_guid(&guid)));
    }
    Ok(())
}

fn validate_id(id: &str) -> io::Result<()> {
    if id.is_empty() || id.trim() != id {
        return Err(invalid(message::err_plugin_invalid_id(&id)));
    }
    Ok(())
}

fn validate_name(name: &padnorm_plugin_api::LocalizedText, language: &str) -> io::Result<()> {
    if name.translation(language).is_none() {
        return Err(invalid(message::err_plugin_empty_name()));
    }
    Ok(())
}

pub(super) fn invalid(message: impl Into<Text>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}
