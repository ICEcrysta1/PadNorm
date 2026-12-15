//! 设置页面的编辑事件与后台任务结果。

use std::collections::BTreeMap;
use std::time::Duration;

use padnorm_core::plugins::PluginItemRef;
use padnorm_core::settings::Language;
use padnorm_core::settings::Settings;
use padnorm_message::Text;

use crate::ui::theme;

#[derive(Clone, Debug)]
pub(in crate::ui) struct Appearance {
    pub(in crate::ui) font: Option<String>,
    pub(in crate::ui) theme: Result<(Option<PluginItemRef>, Box<theme::Palette>), Text>,
}

#[derive(Clone, Debug)]
pub(in crate::ui) struct AppliedPreferences {
    pub(super) core: Option<Settings>,
    pub(super) appearance: Result<Appearance, Text>,
}

#[derive(Clone, Debug)]
pub(in crate::ui) enum Message {
    Address(String),
    Add,
    Remove(String),
    Toggle(String, bool),
    Language(Language),
    Theme(Option<PluginItemRef>),
    Font(Option<String>),
    ThemeLoaded(u64, Result<Appearance, Text>),
    RestoreMapping(bool),
    RemoveMapping(String),
    Save,
    Reload,
    Defaults,
    Saved(Result<Box<AppliedPreferences>, Text>),
    Reloaded(Result<Box<AppliedPreferences>, Text>),
    ExternalChanged,
    ExternalSynced(Duration, Result<Box<Settings>, Text>),
    MappingsLoaded(
        BTreeMap<String, String>,
        Result<BTreeMap<String, String>, Text>,
    ),
}
