//! 已安装与在线插件共用的清单、身份和配置校验。

use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use padnorm_i18n::message;
use padnorm_plugin_api::Button;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::ConfigScope;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::Control;
use padnorm_plugin_api::DEFAULT_LANGUAGE;
use padnorm_plugin_api::LocalizedText;
use padnorm_plugin_api::Manifest;

use crate::files::io::checked_target;
use crate::files::io::read_text;

/// 按当前界面语言显示插件声明的文本，缺失时使用插件自己的默认语言。
pub(crate) fn localized_text<'a>(
    text: &'a LocalizedText,
    default_language: Option<&str>,
) -> &'a str {
    text.get(
        padnorm_i18n::language().code(),
        default_language.unwrap_or(DEFAULT_LANGUAGE),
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

fn is_physical_config_control(control: &Control) -> bool {
    matches!(control, Control::Button(button) if !matches!(button, Button::Plugin(_)))
        || matches!(control, Control::Axis(axis) if axis.kind() == padnorm_plugin_api::AxisKind::Trigger)
}

pub(crate) fn apply_config_value(control: &mut ConfigControl, value: &ConfigValue) -> bool {
    match (control, value) {
        (ConfigControl::Toggle { value: current }, ConfigValue::Toggle(value)) => *current = *value,
        (
            ConfigControl::Slider {
                min,
                max,
                value: current,
                ..
            },
            ConfigValue::Slider(value),
        ) if (*min..=*max).contains(value) => *current = *value,
        (ConfigControl::Button { value: current }, ConfigValue::Button(value))
            if value.as_ref().is_none_or(is_physical_config_control) =>
        {
            current.clone_from(value);
        }
        _ => return false,
    }
    true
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
            } if !is_physical_config_control(control) => {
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
    for item in manifest
        .sticks
        .iter()
        .chain(&manifest.buttons)
        .chain(&manifest.triggers)
    {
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
        .map_err(|_| invalid(message::err_plugin_relative_file(&file)))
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

pub(super) fn validate_id(id: &str) -> io::Result<()> {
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

pub(super) fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}
