//! 插件页面的编辑事件与后台任务结果。

use std::path::PathBuf;
use std::sync::Arc;

use padnorm_core::plugins::Registry;
use padnorm_core::plugins::repository;
use padnorm_message::Text;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::Configuration;

use super::super::images::LocalIcons;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Filter {
    All,
    Enabled,
    Disabled,
    Updates,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::ui) enum SortOrder {
    Name,
    Time,
    #[default]
    Recent,
}

#[derive(Clone, Debug)]
pub(in crate::ui) enum Message {
    Select(PathBuf),
    Filter(Filter),
    Sort(SortOrder),
    Toggle(String, bool),
    Install,
    Uninstall(PathBuf),
    Search(String),
    LocalSearch(String),
    OnlineFilter(Filter),
    OnlineSort(SortOrder),
    SelectOnline(String, String),
    Download(Box<repository::Plugin>),
    Finished,
    LocalIcons(Arc<Registry>, Result<Box<LocalIcons>, Text>),
    Configure(PathBuf, usize, ConfigControl),
    SaveConfiguration(PathBuf, Configuration, Configuration),
}
