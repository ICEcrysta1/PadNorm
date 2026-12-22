//! 插件清单、显示文字和能力声明。

use std::collections::BTreeMap;
use std::collections::BTreeSet;

/// 缺少当前语言译文且插件未指定默认语言时使用的语言代码。
pub const DEFAULT_LANGUAGE: &str = "en";

/// 展示文字统一使用以语言代码为键的映射，单语言也只填写对应语言键。
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct LocalizedText(pub BTreeMap<String, String>);

impl LocalizedText {
    /// 读取指定语言的非空译文，校验必填语言时使用。
    pub fn translation(&self, language: &str) -> Option<&str> {
        Self::translation_in(&self.0, language)
    }

    /// 当前语言的译文缺失或空白时，直接回退到插件默认语言。
    pub fn get(&self, language: &str, default_language: &str) -> &str {
        Self::resolve(&self.0, language, default_language)
    }

    /// 从借用的语言映射中选择译文，使用与插件声明相同的回退规则。
    pub fn resolve<'a>(
        entries: &'a BTreeMap<String, String>,
        language: &str,
        default_language: &str,
    ) -> &'a str {
        Self::translation_in(entries, language)
            .or_else(|| Self::translation_in(entries, default_language))
            .unwrap_or_default()
    }

    fn translation_in<'a>(
        entries: &'a BTreeMap<String, String>,
        language: &str,
    ) -> Option<&'a str> {
        entries
            .get(language)
            .map(String::as_str)
            .filter(|text| !Self::is_blank(text))
    }

    pub fn is_empty(&self) -> bool {
        self.0.values().all(|text| Self::is_blank(text))
    }

    fn is_blank(text: &str) -> bool {
        text.trim().is_empty()
    }
}

/// 声明表中的一个注册项，计算行为由外置 Lua 入口提供。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlDeclaration {
    pub id: String,
    pub name: LocalizedText,
    /// 相对插件目录的 PNG 图标路径。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// 插件注册的主题名称与稳定标识，外观由 Lua 的 theme 回调提供。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeDeclaration {
    pub id: String,
    pub name: LocalizedText,
}

/// 一个插件可以按声明顺序注册多个摇杆、按钮、扳机和主题。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    /// 插件作者声明的固定 GUID，用于插件去重及与在线仓库对应。
    pub guid: String,
    pub name: LocalizedText,
    /// 多语言展示文字的默认语言；省略时使用英语。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_language: Option<String>,
    /// 插件自身的版本号。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    /// 插件作者声明的许可证名称或表达式，供宿主展示。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license: String,
    #[serde(default, skip_serializing_if = "LocalizedText::is_empty")]
    pub description: LocalizedText,
    /// 各语言的 Markdown 说明文件，路径相对清单目录，随 files 安装。
    #[serde(default, skip_serializing_if = "LocalizedText::is_empty")]
    pub readme: LocalizedText,
    /// 本地及在线安装需要的相对文件路径，以 manifest.yaml 所在目录为根，不包含服务器信息。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// 插件列表中使用的 PNG logo，路径相对插件目录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    /// 插件自行指定的声明式配置文件，路径相对 manifest.yaml 所在目录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_file: Option<String>,
    #[serde(default)]
    pub sticks: Vec<ControlDeclaration>,
    #[serde(default)]
    pub buttons: Vec<ControlDeclaration>,
    #[serde(default)]
    pub triggers: Vec<ControlDeclaration>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub themes: Vec<ThemeDeclaration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    Button,
    Stick,
    Trigger,
}

impl Manifest {
    pub const FILE_NAME: &str = "manifest.yaml";

    /// 安装包先包含清单本身，再按声明顺序列出其余文件，同一路径只处理一次。
    pub fn package_files(&self) -> impl Iterator<Item = &str> {
        let mut seen = BTreeSet::new();
        std::iter::once(Self::FILE_NAME).chain(
            self.files.iter().map(String::as_str).filter(move |&file| {
                !file.eq_ignore_ascii_case(Self::FILE_NAME) && seen.insert(file)
            }),
        )
    }

    /// 三类控件共享 ID 空间，按类别和各自的声明顺序枚举。
    pub fn controls(&self) -> impl Iterator<Item = (ControlKind, &ControlDeclaration)> {
        [
            (ControlKind::Button, &self.buttons),
            (ControlKind::Stick, &self.sticks),
            (ControlKind::Trigger, &self.triggers),
        ]
        .into_iter()
        .flat_map(|(kind, items)| items.iter().map(move |item| (kind, item)))
    }
}
