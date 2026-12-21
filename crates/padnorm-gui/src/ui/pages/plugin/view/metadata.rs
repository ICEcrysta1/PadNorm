//! 详情栏的信息按当前安装版本取值，未安装时使用仓库预览。

use std::borrow::Cow;

use iced_controls::Element;
use iced_controls::layout::Fill;
use iced_controls::layout::alignment::Horizontal;
use iced_controls::layout::column;
use iced_controls::layout::row;
use iced_controls::text::label;
use iced_controls::text::text::Wrapping;
use padnorm_core::plugins::PluginSource;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::list::Entry;
use super::list::Origin;
use crate::ui::app::theme::Palette;

impl Page {
    pub(super) fn information<'a>(
        &self,
        palette: Palette,
        item: &Entry<'a>,
    ) -> Element<'a, Message> {
        let installed = item.origin.installed();
        let local_license = installed
            .and_then(|entry| entry.manifest.as_deref())
            .map_or("", |manifest| manifest.license.as_str());
        let (source, licenses) = match item.origin {
            Origin::Directory(entry) => (
                match entry.source {
                    PluginSource::Offline => message::plugin_installed_locally(),
                    PluginSource::Online => message::plugin_installed_online(),
                },
                [local_license, ""],
            ),
            Origin::Online(_, plugin, Some(_)) => (
                message::plugin_installed_online(),
                [local_license, plugin.listing().license.as_str()],
            ),
            Origin::Online(source, plugin, None) => (
                if source.is_official() {
                    message::ui_official()
                } else {
                    message::ui_third_party()
                },
                [
                    plugin.listing().license.as_str(),
                    plugin
                        .manifest()
                        .map_or("", |manifest| manifest.license.as_str()),
                ],
            ),
        };
        let license = licenses
            .into_iter()
            .find(|value| !value.trim().is_empty())
            .unwrap_or(message::plugin_license_reserved());
        let size = installed.and_then(|entry| self.local.sizes.get(&entry.directory));
        column![
            item.id
                .map(|id| field(palette, message::plugin_identifier(), id)),
            item.version
                .filter(|v| !v.trim().is_empty())
                .map(|version| field(palette, message::plugin_version(), version)),
            field(palette, message::ui_source(), source),
            size.map(|&bytes| field(palette, message::plugin_size(), file_size(bytes))),
            field(palette, message::plugin_license(), license),
        ]
        .spacing(12)
        .width(Fill)
        .into()
    }
}

fn field<'a>(
    palette: Palette,
    name: &'a str,
    value: impl Into<Cow<'a, str>>,
) -> Element<'a, Message> {
    row![
        label(palette, name),
        label(palette, value)
            .width(Fill)
            .wrapping(Wrapping::WordOrGlyph)
            .align_x(Horizontal::Right)
    ]
    .spacing(4)
    .width(Fill)
    .into()
}

fn file_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1024.0;
    for unit in ["KiB", "MiB", "GiB"] {
        if size < 1024.0 {
            return format!("{size:.2} {unit}");
        }
        size /= 1024.0;
    }
    format!("{size:.2} TiB")
}
