//! 桌面前端独立的主题、字体、窗口与预览配置。

use std::io;
use std::path::Path;
use std::path::PathBuf;

use padnorm_core::integrations::errors::error_at;
use padnorm_core::plugins::PluginItemRef;
use padnorm_message::message;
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
    pub(in crate::ui) window: WindowLayout,
}

impl GuiSettings {
    pub(in crate::ui) fn path_in(directory: &Path) -> PathBuf {
        directory.join(GUI_CONFIG_FILE)
    }

    /// 首次启动创建本文件。界面配置只取自本文件。
    pub(in crate::ui) fn load_at(path: &Path) -> io::Result<Self> {
        let text = fs_kit::read_or_create_text(path, || Self::default().serialize())?;
        Self::parse_at(path, &text)
    }

    /// 以最新磁盘配置为基线，回调仅在自动修复失效主题时返回 true。
    pub(in crate::ui) fn update_at(
        path: &Path,
        apply: impl FnOnce(&mut Self) -> io::Result<bool>,
    ) -> io::Result<Self> {
        fs_kit::save_config(
            path,
            |original| {
                let (mut settings, repaired) = match original {
                    Some(text) => Self::decode_at(path, text)?,
                    None => (Self::default(), false),
                };
                let theme_repaired = apply(&mut settings)?;
                Ok((settings, repaired || theme_repaired))
            },
            Self::validate,
            Self::serialize,
        )
        .map(|(settings, _)| settings)
    }

    pub(in crate::ui) fn read_at(path: &Path) -> io::Result<Self> {
        Self::parse_at(path, &fs_kit::read_text(path)?)
    }

    pub(in crate::ui) fn parse_at(path: &Path, text: &str) -> io::Result<Self> {
        Self::decode_at(path, text).map(|(settings, _)| settings)
    }

    fn decode_at(path: &Path, text: &str) -> io::Result<(Self, bool)> {
        serde_saphyr::from_str::<Self>(text)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
            .and_then(|mut value| {
                let selected = value.theme.is_some();
                value.validate()?;
                let repaired = selected && value.theme.is_none();
                Ok((value, repaired))
            })
            .map_err(|error| error_at(path, error))
    }

    fn serialize(&self) -> io::Result<String> {
        serde_saphyr::to_string(self).map_err(io::Error::other)
    }

    fn validate(&mut self) -> io::Result<()> {
        // 无效的插件标识只重置主题，保留字体和窗口布局。
        self.theme = self.theme.take().and_then(|theme| theme.normalized().ok());
        for (name, value) in [
            ("width", self.window.width),
            ("sidebar_width", self.window.sidebar_width),
            ("mapping.main_width", self.window.mapping.main_width),
            (
                "mapping.properties_width",
                self.window.mapping.properties_width,
            ),
            ("plugin.main_width", self.window.plugin.main_width),
            (
                "plugin.properties_width",
                self.window.plugin.properties_width,
            ),
        ] {
            if !value.is_finite() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    message::err_settings_finite_width(&name),
                ));
            }
        }
        if !self.window.height.is_finite() || self.window.height <= 0.0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                message::err_settings_positive_height(),
            ));
        }
        Ok(())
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
