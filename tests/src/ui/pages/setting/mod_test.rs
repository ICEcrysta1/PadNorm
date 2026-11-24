use super::*;
use crate::plugins::repository::Index;

fn preferences(sources: Sources, language: Language, restore_mapping: bool) -> Settings {
    let mut settings = Settings::parse("debug: false\ndevices:\n  dualsense_edge: {}\n").unwrap();
    settings.repositories = sources;
    settings.language = language;
    settings.restore_mapping = restore_mapping;
    settings
}

fn external_synced(settings: Settings) -> Message {
    Message::ExternalSynced(Duration::ZERO, Ok(Box::new(settings)))
}

#[test]
fn completed_preferences_reject_theme_loads_started_while_working() {
    let _guard = crate::messages::serial_guard();
    use std::os::windows::process::CommandExt;
    const ISOLATED: &str = "PADNORM_TEST_THEME_SAVE_RACE";
    if std::env::var_os(ISOLATED).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "ui::pages::setting::tests::completed_preferences_reject_theme_loads_started_while_working", "--nocapture"])
                .env(ISOLATED, "1")
                .creation_flags(0x08000000)
                .status()
                .unwrap();
        assert!(status.success());
        return;
    }
    let root = std::env::temp_dir().join(format!("padnorm-theme-save-race-{}", std::process::id()));
    let directory = root.join("offline/colors");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("manifest.yaml"), "id: colors\nguid: 4d6a812c-2fc9-48e5-9084-7288db269218\nname: {en: Colors}\nfiles: [main.lua]\nthemes: [{id: a, name: {en: A}}, {id: b, name: {en: B}}]\n").unwrap();
    std::fs::write(directory.join("main.lua"), "return {}").unwrap();
    let registry = crate::plugins::Registry::load(&root).unwrap();
    let selections: Vec<_> = registry
        .themes()
        .map(|(manifest, theme)| padnorm_plugin_api::ControlId {
            plugin: manifest.guid.clone(),
            id: theme.id.clone(),
        })
        .collect();
    assert_eq!(selections.len(), 2);
    crate::plugins::publish(registry).unwrap();
    for reload in [false, true] {
        let mut page = Page::new(
            root.join("settings.yaml"),
            Sources::default(),
            true,
            Some(selections[0].clone()),
        );
        drop(page.update(Message::Theme(Some(selections[1].clone()))));
        drop(page.update(if reload {
            Message::Reload
        } else {
            Message::Save
        }));
        // 插件操作在保存期间完成，启动仍持有主题 A 的加载请求。
        drop(page.load_theme());
        let request = page.theme_request;
        let mut applied = preferences(page.saved.clone(), page.saved_language, true);
        applied.theme = Some(selections[1].clone());
        let result = Ok((applied, Default::default()));
        drop(page.update(if reload {
            Message::Reloaded(result)
        } else {
            Message::Saved(result)
        }));
        // 成功结果与错误结果都不能覆盖刚应用的主题 B 或其状态。
        for result in [
            Ok((Some(selections[0].clone()), Default::default())),
            Err("旧请求错误".into()),
        ] {
            assert_eq!(
                page.update(Message::ThemeLoaded(request, result)).units(),
                0
            );
            assert_eq!(page.saved_theme, Some(selections[1].clone()));
            assert_eq!(page.draft_theme, page.saved_theme);
            assert!(page.work.is_none());
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn mapping_removals_survive_late_reads_and_failed_saves() {
    let mut page = Page::new(
        PathBuf::from("unused/settings.yaml"),
        Sources::default(),
        true,
        None,
    );
    let original = BTreeMap::from([
        ("offline".into(), "DualSense Edge".into()),
        ("other".into(), "Xbox 360".into()),
    ]);
    drop(page.update(Message::MappingsLoaded(
        BTreeMap::new(),
        Ok(original.clone()),
    )));
    drop(page.update(Message::RemoveMapping("offline".into())));
    let mut latest = original.clone();
    latest.insert("new".into(), "DualSense".into());
    drop(page.update(Message::MappingsLoaded(original, Ok(latest.clone()))));
    assert!(!page.draft_mappings.contains_key("offline"));
    assert!(page.draft_mappings.contains_key("new"));
    drop(page.update(Message::Save));
    drop(page.update(Message::Saved(Err("写入失败".into()))));
    assert!(!page.draft_mappings.contains_key("offline"));
    assert!(page.saved_mappings.contains_key("offline"));
    let mut applied = preferences(page.saved.clone(), page.saved_language, true);
    for (id, name) in &page.draft_mappings {
        applied
            .controller_state
            .mapped
            .insert(id.clone(), Vec::new());
        applied
            .controller_state
            .device_names
            .insert(id.clone(), name.clone());
    }
    drop(page.update(Message::Saved(Ok((applied.clone(), Default::default())))));
    let expected = page.saved_mappings.clone();
    drop(page.update(Message::MappingsLoaded(latest.clone(), Ok(latest))));
    assert_eq!(page.saved_mappings, expected);
    assert_eq!(page.draft_mappings, expected);
    drop(page.update(Message::RemoveMapping("other".into())));
    drop(page.update(Message::Reloaded(Ok((applied, Default::default())))));
    assert_eq!(page.draft_mappings, expected);
}

#[test]
fn late_indexes_do_not_restore_removed_sources_or_overwrite_drafts() {
    let _guard = crate::messages::serial_guard();
    let mut old = Sources::default();
    old.add("https://removed.example/online_repo.yaml").unwrap();
    let mut page = Page::new(
        PathBuf::from("unused/settings.yaml"),
        old.clone(),
        true,
        None,
    );
    drop(page.enter());
    drop(page.update(Message::Saved(Ok((
        preferences(Sources::default(), page.saved_language, true),
        Default::default(),
    )))));
    drop(page.update(Message::Address(
        "https://draft.example/online_repo.yaml".into(),
    )));
    drop(page.update(Message::Add));
    let draft = page.draft.clone();
    let expired = Catalog {
        indexes: old
            .list()
            .into_iter()
            .map(|source| Index {
                source,
                plugins: Vec::new(),
                fetched_at: Some(1),
                error: Some("旧请求".into()),
            })
            .collect(),
    };
    for index in expired.indexes.iter().cloned() {
        drop(page.update(Message::CatalogUpdated(old.clone(), Update::Index(index))));
    }
    assert!(page.catalog.indexes.is_empty());
    drop(page.update(Message::Refreshed(old, Ok(expired))));
    assert!(page.catalog.indexes.is_empty());
    assert!(page.refreshing);
    let current = Catalog {
        indexes: Sources::default()
            .list()
            .into_iter()
            .map(|source| Index {
                source,
                plugins: Vec::new(),
                fetched_at: Some(2),
                error: None,
            })
            .collect(),
    };
    for index in current.indexes.iter().cloned() {
        drop(page.update(Message::CatalogUpdated(
            Sources::default(),
            Update::Index(index),
        )));
    }
    assert_eq!(page.catalog.indexes.len(), 1);
    assert!(page.refreshing);
    drop(page.update(Message::Refreshed(Sources::default(), Ok(current))));
    assert_eq!(page.catalog.indexes.len(), 1);
    assert!(page.catalog.indexes[0].source.is_official());
    assert_eq!(page.catalog.indexes[0].fetched_at, Some(2));
    assert_eq!(page.draft, draft);
    assert_ne!(page.draft, page.saved);
    assert!(!page.refreshing);
    let saved_language = page.saved_language;
    let language = if saved_language == Language::Fr {
        Language::De
    } else {
        Language::Fr
    };
    drop(page.update(Message::Language(language)));
    let selected_theme = padnorm_plugin_api::ControlId {
        plugin: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
        id: "violet".into(),
    };
    drop(page.update(Message::Theme(Some(selected_theme))));
    assert_eq!(page.draft_theme, None);
    assert_eq!(page.saved_theme, None);
    assert_eq!(page.draft_language, language);
    assert_eq!(page.saved_language, saved_language);
    assert_eq!(crate::i18n::language(), saved_language);
    drop(page.update(Message::Save));
    drop(page.update(Message::Saved(Err("写入失败".into()))));
    assert!(
        crate::messages::drain()
            .iter()
            .any(|n| n.message == "写入失败")
    );
    assert_eq!(page.draft, draft);
    assert_eq!(page.saved, Sources::default());
    drop(page.update(Message::Reload));
    drop(page.update(Message::Reloaded(Err("读取失败".into()))));
    assert!(
        crate::messages::drain()
            .iter()
            .any(|n| n.message == "读取失败")
    );
    assert_eq!(page.draft, draft);
    assert_eq!(page.saved, Sources::default());
    assert_eq!(page.draft_language, language);
    assert_eq!(page.saved_language, saved_language);
    assert_eq!(crate::i18n::language(), saved_language);
    assert!(page.work.is_none());
    assert_eq!(page.draft_theme, None);
    assert_eq!(page.saved_theme, None);
    drop(page.update(Message::ThemeLoaded(
        page.theme_request - 1,
        Err("旧主题结果".into()),
    )));
    // 过期主题结果被忽略，不产生新报错。
    assert!(crate::messages::drain().is_empty());
    for message in [
        Message::Saved(Ok((
            preferences(page.saved.clone(), saved_language, true),
            Default::default(),
        ))),
        Message::Reloaded(Ok((
            preferences(page.saved.clone(), saved_language, true),
            Default::default(),
        ))),
    ] {
        assert_eq!(page.update(message).units(), 0);
        assert!(!page.refreshing);
        assert_eq!(page.catalog.indexes.len(), 1);
        assert_eq!(page.catalog.indexes[0].fetched_at, Some(2));
    }
    let mut sources = page.saved.clone();
    sources.add("https://new.example/online_repo.yaml").unwrap();
    assert!(
        page.update(Message::Saved(Ok((
            preferences(sources, saved_language, true),
            Default::default()
        ))))
        .units()
            > 0
    );
    assert!(page.refreshing);
}

/// 全局设置外部变更：全局应用新语言，未脏草稿跟随、脏草稿保留（不覆盖未保存修改）。
#[test]
fn external_settings_change_applies_language_and_preserves_dirty_draft() {
    let original_language = crate::i18n::language();
    let mut page = Page::new(
        PathBuf::from("unused/settings.yaml"),
        Sources::default(),
        true,
        None,
    );
    page.saved_language = Language::En;
    page.draft_language = Language::En;

    // 脏草稿：用户改了语言未保存；外部变更全局应用新语言但保留草稿。
    page.draft_language = Language::ZhHans;
    drop(page.update(external_synced(preferences(
        Sources::default(),
        Language::Ja,
        true,
    ))));
    assert_eq!(page.saved_language, Language::Ja);
    assert_eq!(page.draft_language, Language::ZhHans);
    assert_eq!(crate::i18n::language(), Language::Ja);

    // 未脏草稿：跟随外部新语言。
    page.draft_language = page.saved_language;
    drop(page.update(external_synced(preferences(
        Sources::default(),
        Language::Ko,
        true,
    ))));
    assert_eq!(page.saved_language, Language::Ko);
    assert_eq!(page.draft_language, Language::Ko);
    assert_eq!(crate::i18n::language(), Language::Ko);

    crate::i18n::set_language(original_language);
}

/// 仓库外部变更按 url 三方合并：草稿改过的仓库优先，外部对其它仓库的修改保留，
/// 避免整份保留脏草稿导致保存时撤销外部修改。
#[test]
fn external_repository_change_merges_with_dirty_draft() {
    let mut page = Page::new(
        PathBuf::from("unused/settings.yaml"),
        Sources::default(),
        true,
        None,
    );
    let mut base = Sources::default();
    base.add("https://a.example/online_repo.yaml").unwrap();
    base.add("https://b.example/online_repo.yaml").unwrap();
    page.saved = base.clone();
    page.draft = base.clone();
    // 用户草稿：停用仓库 A（未保存）。
    page.draft
        .set_enabled("https://a.example/online_repo.yaml", false)
        .unwrap();
    // 外部修改：停用仓库 B。
    let mut external = base.clone();
    external
        .set_enabled("https://b.example/online_repo.yaml", false)
        .unwrap();
    drop(page.update(external_synced(preferences(
        external.clone(),
        Language::En,
        true,
    ))));
    // 合并结果：A 保留草稿停用，B 采纳外部停用，两者都不丢。
    let draft = page.draft.list();
    let a = draft.iter().find(|s| s.url.contains("a.example")).unwrap();
    let b = draft.iter().find(|s| s.url.contains("b.example")).unwrap();
    assert!(!a.enabled);
    assert!(!b.enabled);
    assert_eq!(page.saved, external);
}

#[test]
fn external_change_is_resynced_after_save_or_reload() {
    let original_language = crate::i18n::language();
    let mut page = Page::new(
        PathBuf::from("unused/settings.yaml"),
        Sources::default(),
        true,
        None,
    );
    for work in [Work::Save, Work::Reload] {
        page.saved_language = Language::En;
        page.draft_language = Language::En;
        page.work = Some(work);
        assert_eq!(page.update(Message::ExternalChanged).units(), 0);
        assert!(page.pending_external);
        let stale = Ok((
            preferences(Sources::default(), Language::En, true),
            Default::default(),
        ));
        let completed = match work {
            Work::Save => Message::Saved(stale),
            Work::Reload => Message::Reloaded(stale),
        };
        assert!(page.update(completed).units() > 0);
        assert!(page.syncing_external);
        drop(page.update(external_synced(preferences(
            Sources::default(),
            Language::Ja,
            true,
        ))));
        assert_eq!(page.saved_language, Language::Ja);
        assert_eq!(page.draft_language, Language::Ja);
    }
    crate::i18n::set_language(original_language);
}
