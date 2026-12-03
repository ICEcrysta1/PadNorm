//! 设置页面的编辑事件与后台任务结果。

use std::collections::BTreeMap;
use std::time::Duration;

use padnorm::settings::Language;
use padnorm::settings::Settings;
use padnorm_message::Text;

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
        Result<(Option<padnorm_plugin_api::ControlId>, Box<theme::Palette>), Text>,
    ),
    RestoreMapping(bool),
    RemoveMapping(String),
    Save,
    Reload,
    Defaults,
    Saved(Result<Box<(Settings, theme::Palette)>, Text>),
    Reloaded(Result<Box<(Settings, theme::Palette)>, Text>),
    ExternalChanged,
    ExternalSynced(Duration, Result<Box<Settings>, Text>),
    MappingsLoaded(
        BTreeMap<String, String>,
        Result<BTreeMap<String, String>, Text>,
    ),
}
