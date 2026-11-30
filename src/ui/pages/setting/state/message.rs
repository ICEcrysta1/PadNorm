//! 设置页面的编辑事件与后台任务结果。

use std::collections::BTreeMap;
use std::time::Duration;

use crate::settings::Language;
use crate::settings::Settings;
use crate::ui::theme;

#[derive(Clone, Debug)]
pub(in crate::ui) enum Message {
    Address(String),
    Add,
    Remove(String),
    Toggle(String, bool),
    Language(Language),
    Theme(Option<padnorm_plugin_api::ControlId>),
    ThemeLoaded(
        u64,
        Result<(Option<padnorm_plugin_api::ControlId>, Box<theme::Palette>), String>,
    ),
    RestoreMapping(bool),
    RemoveMapping(String),
    Save,
    Reload,
    Defaults,
    Saved(Result<Box<(Settings, theme::Palette)>, String>),
    Reloaded(Result<Box<(Settings, theme::Palette)>, String>),
    ExternalChanged,
    ExternalSynced(Duration, Result<Box<Settings>, String>),
    MappingsLoaded(
        BTreeMap<String, String>,
        Result<BTreeMap<String, String>, String>,
    ),
}
