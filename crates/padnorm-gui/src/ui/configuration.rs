//! 桌面前端独立的主题、窗口与预览配置。

use std::io;
use std::path::Path;
use std::path::PathBuf;

use padnorm::integrations::errors::to_text;
use padnorm_message::message;
use padnorm_plugin_api::ControlId;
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
    pub(in crate::ui) theme: Option<ControlId>,
    pub(in crate::ui) window: WindowLayout,
}

impl GuiSettings {
    pub(in crate::ui) fn path_in(directory: &Path) -> PathBuf {
        directory.join(GUI_CONFIG_FILE)
    }

    /// 首次启动创建本文件。界面配置只取自本文件。
    pub(in crate::ui) fn load_at(path: &Path) -> io::Result<Self> {
        match files::read_if_present(path)? {
            Some(text) => Self::parse_at(path, &text),
            None => {
                files::create_if_missing(path, &Self::default().serialize()?)?;
                Self::read_at(path)
            }
        }
    }

    /// 保存前以现有磁盘配置为基线，并由通用文件层防止覆盖并发修改。
    pub(in crate::ui) fn update_at(
        path: &Path,
        apply: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<Self> {
        files::save_config(
            path,
            |original| {
                original.map_or_else(|| Ok(Self::default()), |text| Self::parse_at(path, text))
            },
            apply,
            Self::validate,
            Self::serialize,
        )
        .map(|(settings, _)| settings)
    }

    pub(in crate::ui) fn read_at(path: &Path) -> io::Result<Self> {
        Self::parse_at(path, &files::read_text(path)?)
    }

    pub(super) fn parse_snapshot(path: &Path, snapshot: Option<&[u8]>) -> io::Result<Self> {
        let text = snapshot
            .map_or_else(
                || Err(io::ErrorKind::NotFound.into()),
                |bytes| {
                    std::str::from_utf8(bytes)
                        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
                },
            )
            .map_err(|source| files::FileError::Read {
                path: path.to_owned(),
                source,
            })?;
        Self::parse_at(path, text)
    }

    fn parse_at(path: &Path, text: &str) -> io::Result<Self> {
        serde_saphyr::from_str::<Self>(text)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
            .and_then(|mut value| {
                value.validate()?;
                Ok(value)
            })
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    message::message_context(&path.display(), &to_text(&error)).with_source(error),
                )
            })
    }

    fn serialize(&self) -> io::Result<String> {
        serde_saphyr::to_string(self).map_err(io::Error::other)
    }

    fn validate(&mut self) -> io::Result<()> {
        for (name, value) in [
            ("left_width", self.window.left_width),
            ("main_width", self.window.main_width),
            ("right_width", self.window.right_width),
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
    theme: &Option<ControlId>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match theme {
        None => serializer.serialize_str("default"),
        Some(theme) => theme.serialize(serializer),
    }
}

fn deserialize_theme<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ControlId>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Selection {
        BuiltIn(String),
        Plugin(ControlId),
    }
    match Selection::deserialize(deserializer)? {
        Selection::BuiltIn(name) if name == "default" => Ok(None),
        Selection::BuiltIn(name) => Err(serde::de::Error::unknown_variant(&name, &["default"])),
        Selection::Plugin(theme) => Ok(Some(theme)),
    }
}

/// 分区宽度与客户区高度使用逻辑像素。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::ui) struct WindowLayout {
    pub(in crate::ui) left_width: f32,
    pub(in crate::ui) main_width: f32,
    pub(in crate::ui) right_width: f32,
    pub(in crate::ui) height: f32,
}

impl Default for WindowLayout {
    fn default() -> Self {
        Self {
            left_width: 280.0,
            main_width: 680.0,
            right_width: 440.0,
            height: 720.0,
        }
    }
}
