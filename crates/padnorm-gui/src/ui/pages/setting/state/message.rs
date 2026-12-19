//! 设置页面的编辑事件与后台任务结果。

use std::collections::BTreeMap;
use std::time::Duration;

use padnorm_core::plugins::PluginItemRef;
use padnorm_core::settings::Language;
use padnorm_core::settings::Settings;
use padnorm_message::Text;
use padnorm_theme::Theme;

use crate::ui::app::theme;

#[derive(Clone, Debug)]
pub(in crate::ui) struct Appearance {
    pub(in crate::ui) font: Option<String>,
    pub(in crate::ui) selection: Option<PluginItemRef>,
    pub(in crate::ui) theme: Result<Box<theme::Loaded>, Text>,
}

#[derive(Clone, Debug)]
pub(in crate::ui) struct AppliedPreferences {
    pub(super) core: Option<Settings>,
    pub(super) appearance: Result<Appearance, Text>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::ui) enum Section {
    Repositories,
    Mappings,
    Other,
}

#[derive(Clone, Debug)]
pub(in crate::ui) enum Message {
    Search(String),
    ToggleSection(Section),
    Undo,
    Redo,
    Address(String),
    Add,
    Remove(String),
    Toggle(String, bool),
    Language(Language),
    Theme(Option<PluginItemRef>),
    Font(Option<String>),
    ThemeLoaded(u64, Result<Appearance, Text>),
    /// 仅通知当前主题重新求值，不读取或修改设置。
    RefreshTheme(u64),
    ThemeRefreshed(u64, Result<Box<Theme<'static>>, Text>),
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
