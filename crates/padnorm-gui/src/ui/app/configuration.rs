//! 桌面前端独立的主题、字体、窗口与预览配置。

use std::io;
use std::path::Path;
use std::path::PathBuf;

use fs_kit::ConfigFile;
use padnorm_core::integrations::errors::error_at;
use padnorm_core::plugins::PluginItemRef;
use padnorm_message::message;
use padnorm_theme::FONT_SIZE_RANGE;
use padnorm_theme::FontSizes;
use serde::Deserialize;
use serde::Serialize;

pub(in crate::ui) const GUI_CONFIG_FILE: &str = "gui.yaml";

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::ui) struct GuiSettings {
    /// 是否在未连接实体设备时显示映射预览。
    pub(in crate::ui) debug: bool,
    #[serde(
        serialize_with = "serialize_theme",
        deserialize_with = "deserialize_theme"
    )]
    pub(in crate::ui) theme: Option<PluginItemRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::ui) font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::ui) text_size: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::ui) caption_size: Option<u8>,
    pub(in crate::ui) window: WindowLayout,
}

impl GuiSettings {
    pub(in crate::ui) fn font_sizes(&self) -> FontSizes {
        let defaults = FontSizes::default();
        FontSizes {
            text: self
                .text_size
                .filter(|size| FONT_SIZE_RANGE.contains(size))
                .unwrap_or(defaults.text),
            caption: self
                .caption_size
                .filter(|size| FONT_SIZE_RANGE.contains(size))
                .unwrap_or(defaults.caption),
        }
    }

    pub(in crate::ui) fn path_in(directory: &Path) -> PathBuf {
        directory.join(GUI_CONFIG_FILE)
    }

    /// 首次启动创建本文件。界面配置只取自本文件。
    pub(in crate::ui) fn load_at(path: &Path) -> io::Result<Self> {
        ConfigFile::read(path)?.load_with(|file| {
            if file.bytes().is_none() {
                Self::default().persist(file)
            } else {
                Self::load_file(file, Ok)
            }
        })
        .map_err(|error| error_at(path, error))
    }

    pub(in crate::ui) fn read_at(path: &Path) -> io::Result<Self> {
        Self::read_theme_at(path, Ok)
    }

    pub(in crate::ui) fn read_theme_at(
        path: &Path,
        available: impl Fn(Option<PluginItemRef>) -> io::Result<Option<PluginItemRef>>,
    ) -> io::Result<Self> {
        ConfigFile::read(path)?.load_with(|file| Self::load_file(file, &available))
            .map_err(|error| error_at(path, error))
    }

    pub(in crate::ui) fn from_bytes(path: &Path, bytes: Option<&[u8]>) -> io::Result<Self> {
        let bytes = bytes.ok_or_else(|| error_at(path, io::ErrorKind::NotFound.into()))?;
        ConfigFile::from_bytes(path, bytes)
            .load_with(|file| Self::load_file(file, Ok))
            .map_err(|error| error_at(path, error))
    }

    fn load_file(
        file: &ConfigFile<'_>,
        available: impl FnOnce(Option<PluginItemRef>) -> io::Result<Option<PluginItemRef>>,
    ) -> io::Result<Self> {
        let (mut settings, mut repaired) = Self::decode(file)?;
        if settings.theme.is_some() && available(settings.theme.clone())?.is_none() {
            file.backup()?;
            settings.theme = None;
            repaired = true;
        }
        if repaired {
            settings.persist(file)
        } else {
            Ok(settings)
        }
    }

    pub(in crate::ui) fn update_at(
        path: &Path,
        apply: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<Self> {
        let file = ConfigFile::read(path)?;
        let mut settings = if file.bytes().is_some() {
            Self::decode(&file).map_err(|error| error_at(path, error))?.0
        } else {
            Self::default()
        };
        apply(&mut settings)?;
        settings.persist(&file).map_err(|error| error_at(path, error))
    }

    fn decode(file: &ConfigFile<'_>) -> io::Result<(Self, bool)> {
        file.parse_or_repair(Self::parse, |text| {
            // 无效的插件标识只重置主题，保留字体和窗口布局。
            let mut settings = Self::parse_layout(text?)?;
            settings.theme = None;
            Ok(settings)
        })
    }

    fn persist(&self, file: &ConfigFile<'_>) -> io::Result<Self> {
        let yaml = serde_saphyr::to_string(self).map_err(io::Error::other)?;
        file.write(&yaml, Self::parse)
    }

    fn parse(text: &str) -> io::Result<Self> {
        let mut settings = Self::parse_layout(text)?;
        settings.theme = settings.theme.map(PluginItemRef::normalized).transpose()?;
        Ok(settings)
    }

    fn parse_layout(text: &str) -> io::Result<Self> {
        let settings = serde_saphyr::from_str::<Self>(text)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let window = settings.window;
        for (name, value) in [
            ("width", window.width),
            ("sidebar_width", window.sidebar_width),
            ("mapping.main_width", window.mapping.main_width),
            ("mapping.properties_width", window.mapping.properties_width),
            ("plugin.main_width", window.plugin.main_width),
            ("plugin.properties_width", window.plugin.properties_width),
        ] {
            if !value.is_finite() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    message::err_settings_finite_width(&name),
                ));
            }
        }
        if !window.height.is_finite() || window.height <= 0.0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                message::err_settings_positive_height(),
            ));
        }
        Ok(settings)
    }
}

fn serialize_theme<S: serde::Serializer>(
    theme: &Option<PluginItemRef>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match theme {
        None => serializer.serialize_str("default"),
        Some(theme) => theme.serialize(serializer),
    }
}

fn deserialize_theme<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<PluginItemRef>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Selection {
        BuiltIn(String),
        Plugin(PluginItemRef),
    }
    match Selection::deserialize(deserializer)? {
        Selection::BuiltIn(name) if name == "default" => Ok(None),
        Selection::BuiltIn(name) => Err(serde::de::Error::unknown_variant(&name, &["default"])),
        Selection::Plugin(theme) => Ok(Some(theme)),
    }
}

/// 各页面分别记录主内容与属性栏的宽度。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::ui) struct PageLayout {
    pub(in crate::ui) main_width: f32,
    pub(in crate::ui) properties_width: f32,
}

/// 客户区、全局导航和页面分栏均使用逻辑像素。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::ui) struct WindowLayout {
    pub(in crate::ui) width: f32,
    pub(in crate::ui) height: f32,
    pub(in crate::ui) sidebar_width: f32,
    pub(in crate::ui) mapping: PageLayout,
    pub(in crate::ui) plugin: PageLayout,
}

impl Default for WindowLayout {
    fn default() -> Self {
        Self {
            width: 1280.0,
            height: 720.0,
            sidebar_width: 256.0,
            mapping: PageLayout {
                main_width: 700.0,
                properties_width: 316.0,
            },
            plugin: PageLayout {
                main_width: 296.0,
                properties_width: 720.0,
            },
        }
    }
}
