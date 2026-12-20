//! 插件页面的编辑事件与后台任务结果。

use std::path::PathBuf;
use std::sync::Arc;

use padnorm_core::plugins::PluginSource;
use padnorm_core::plugins::Registry;
use padnorm_core::plugins::repository;
use padnorm_message::Text;
use padnorm_plugin_api::ConfigControl;

use super::images::LocalIcons;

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

#[derive(Clone, Debug)]
pub(in crate::ui) enum Message {
    Select(PathBuf),
    Filter(Filter),
    Sort(SortOrder),
    Toggle(String, bool),
    Install,
    RefreshOnline,
    Uninstall(PathBuf),
    Search(String),
    ToggleGroup(PluginSource),
    SelectOnline(String, String),
    Download(Box<repository::Plugin>),
    Finished,
    LocalIcons(Arc<Registry>, Result<Box<LocalIcons>, Text>),
    Configure(PathBuf, usize, ConfigControl),
    Undo,
    Redo,
    Reload,
    Save,
}
