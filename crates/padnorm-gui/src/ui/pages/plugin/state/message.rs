//! 插件页面的编辑事件与后台任务结果。

use std::path::PathBuf;
use std::sync::Arc;

use padnorm_core::plugins::PluginEntry;
use padnorm_core::plugins::PluginSource;
use padnorm_core::plugins::Registry;
use padnorm_core::plugins::repository;
use padnorm_message::Text;
use padnorm_plugin_api::ConfigControl;

use super::local::LocalAssets;
use super::readme::Document;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Filter {
    All,
    Downloadable,
    Enabled,
    Disabled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::ui) enum SortOrder {
    Name,
    #[default]
    Time,
    Recent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Selection {
    Directory(PathBuf),
    Online {
        source: String,
        guid: String,
        id: String,
    },
}

impl Selection {
    pub(in crate::ui::pages::plugin) fn matches_online(
        &self,
        source: &repository::Source,
        release: &repository::Release,
    ) -> bool {
        matches!(self, Self::Online { source: url, guid, id }
            if url == &source.url && guid == &release.guid && id == &release.id)
    }
}

#[derive(Clone, Debug)]
pub(in crate::ui) enum Message {
    Select(Selection),
    Filter(Filter),
    Sort(SortOrder),
    SetEnabled(Box<PluginEntry>, bool),
    InstallLocal,
    InstallOnline(String, Box<repository::Plugin>),
    Uninstall(Box<PluginEntry>),
    Search(String),
    ToggleGroup(PluginSource),
    Finished,
    LocalAssets(Arc<Registry>, Result<Arc<LocalAssets>, Text>),
    ReadmeLoaded(Box<Document>),
    OpenLink(String),
    Configure(Arc<Registry>, PathBuf, usize, ConfigControl),
    Undo,
    Redo,
    DiscardChanges,
    Save,
}
