#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use padnorm_theme::Theme;

use super::*;
use crate::ui::test_helpers::capture_output;

fn preferences(sources: Sources, language: Language, restore_mapping: bool) -> Settings {
    let mut settings: Settings = serde_saphyr::from_str("devices: {dualsense_edge: {}}").unwrap();
    settings.repositories = sources;
    settings.language = language;
    settings.restore_mapping = restore_mapping;
    settings
}

fn applied(core: Settings, selection: Option<PluginItemRef>) -> Box<AppliedPreferences> {
    Box::new(AppliedPreferences {
        core: Some(core),
        appearance: Ok(appearance(selection, None)),
    })
}

fn appearance(selection: Option<PluginItemRef>, font: Option<String>) -> Appearance {
    Appearance {
        font,
        font_sizes: FontSizes::default(),
        selection,
        theme: Ok(Box::default()),
    }
}

impl Message {
    pub(in crate::ui) fn loaded_theme(
        request: u64,
        selection: PluginItemRef,
        theme: Theme<'static>,
    ) -> Self {
        Self::ThemeLoaded(
            request,
            Ok(Appearance {
                font: None,
                font_sizes: FontSizes::default(),
                selection: Some(selection),
                theme: Ok(Box::new(theme::Loaded {
                    theme,
                    session: None,
                })),
            }),
        )
    }
}

fn external_synced(settings: Settings) -> Message {
    Message::ExternalSynced(Duration::ZERO, Ok(Box::new(settings)))
}

const ISOLATED: &str = "PADNORM_TEST_SETTING_PAGE_ISOLATED";

fn run_isolated(test: &str, executable: &Path) -> std::process::ExitStatus {
    let name = format!("ui::pages::setting::state::page::tests::{test}");
    let mut command = std::process::Command::new(executable);
    padnorm_platform::process::background(&mut command)
        .args(["--exact", &name, "--nocapture"])
        .env(ISOLATED, "1")
        .status()
        .unwrap()
}

/// 界面语言是全局状态，在独立进程中修改。
fn in_isolated_process(test: &str) -> bool {
    if std::env::var_os(ISOLATED).is_some() {
        return true;
    }
    let status = run_isolated(test, &std::env::current_exe().unwrap());
    assert!(status.success());
    false
}

#[test]
fn newer_preferences_reject_stale_theme_loads() {
    // 插件注册表从 EXE 同级目录读取启用偏好，在临时程序目录中显式启用测试主题。
    if std::env::var_os(ISOLATED).is_none() {
        let root =
            std::env::temp_dir().join(format!("padnorm-theme-save-race-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let directory = root.join("plugins/offline/colors");
        std::fs::create_dir_all(&directory).unwrap();
        let guid = "4d6a812c-2fc9-48e5-9084-7288db269218";
        let manifest = format!(
            "id: colors
guid: {guid}
name: {{en: Colors}}
files: [main.lua]
themes:
  - id: a
    name: {{en: A}}
  - id: b
    name: {{en: B}}
"
        );
        std::fs::write(directory.join("manifest.yaml"), manifest).unwrap();
        std::fs::write(directory.join("main.lua"), "return {}").unwrap();
        std::fs::create_dir(root.join("config")).unwrap();
        std::fs::write(
            root.join("config/plugins.yaml"),
            format!("{guid}: {{id: colors, enabled: true}}\n"),
        )
        .unwrap();
        let executable = root.join("probe.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
        let status = run_isolated("newer_preferences_reject_stale_theme_loads", &executable);
        std::fs::remove_dir_all(root).unwrap();
        assert!(status.success());
        return;
    }
    let root = padnorm_core::files::directory().unwrap();
    let registry = padnorm_core::plugins::registry().unwrap();
    let selections: Vec<_> = registry
        .themes()
        .map(|(manifest, theme)| padnorm_core::plugins::PluginItemRef {
            plugin: manifest.guid.clone(),
            id: theme.id.clone(),
        })
        .collect();
    assert_eq!(selections.len(), 2);
    let output = Output::new(|_| {});
    for reload in [false, true] {
        let mut page = Page::new(
            root.clone(),
            &preferences(Sources::default(), Language::ZhHans, true),
            &GuiSettings {
                theme: Some(selections[0].clone()),
                ..GuiSettings::default()
            },
            output.clone(),
        );
        page.set_registry(registry.clone());
        drop(page.load_theme());
        let request = page.theme_request;
        drop(page.update(Message::Theme(Some(selections[1].clone()))));
        drop(page.update(if reload {
            Message::Reload
        } else {
            Message::Save
        }));
        // 插件操作在保存期间完成，等保存结束后再读取最新选择。
        assert_eq!(page.load_theme().units(), 0);
        let result = Ok(applied(
            preferences(page.saved.sources.clone(), page.saved.language, true),
            Some(selections[1].clone()),
        ));
        drop(page.update(Message::Applied(result)));
        // 成功结果与错误结果都不能覆盖刚应用的主题 B 或其状态。
        for result in [
            Ok(appearance(
                Some(selections[0].clone()),
                Some("旧字体".into()),
            )),
            Err("旧请求错误".into()),
        ] {
            assert_eq!(
                page.update(Message::ThemeLoaded(request, result)).units(),
                0
            );
            assert_eq!(page.saved.theme, Some(selections[1].clone()));
            assert_eq!(page.draft.theme, page.saved.theme);
            assert_eq!(page.saved.font, None);
            assert!(!page.preferences.running());
        }
    }

    let mut page = Page::new(
        root.clone(),
        &preferences(Sources::default(), Language::ZhHans, true),
        &GuiSettings::default(),
        output,
    );
    page.set_registry(registry);
    let mut gui = GuiSettings {
        theme: Some(selections[0].clone()),
        ..GuiSettings::default()
    };
    drop(page.gui_settings_changed(&gui));
    let request = page.theme_request;
    // 文件恢复为默认主题时，之前的插件主题还在求值。
    gui.theme = None;
    drop(page.gui_settings_changed(&gui));
    assert_ne!(page.theme_request, request);
    drop(page.update(Message::ThemeLoaded(
        request,
        Ok(appearance(Some(selections[0].clone()), None)),
    )));
    assert_eq!(page.saved.theme, None);

    let gui_path = GuiSettings::path_in(&root);
    GuiSettings::update_at(&gui_path, |settings| {
        settings.theme = Some(selections[0].clone());
        Ok(())
    })
    .unwrap();
    let core_path = root.join("settings.yaml");
    std::fs::write(&core_path, "language: zh-hans\n").unwrap();
    let mut gui = GuiSettings::read_at(&gui_path).unwrap();
    drop(page.gui_settings_changed(&gui));
    drop(page.update(Message::ThemeLoaded(
        page.theme_request,
        Ok(appearance(gui.theme.clone(), None)),
    )));
    let generation = page.theme.generation();
    // 保存失败后继续刷新原主题，求值失败也保留上次成功的外观和未保存草稿。
    drop(page.update(Message::Theme(Some(selections[1].clone()))));
    drop(page.update(Message::Save));
    assert_eq!(page.update(Message::RefreshTheme(generation)).units(), 0);
    assert!(
        page.update(Message::Applied(Err("保存失败".into())))
            .units()
            > 0
    );
    let mut updated = Theme::default();
    updated.radii.control = 16.0;
    drop(page.update(Message::ThemeRefreshed(
        page.theme_request,
        Ok(Box::new(updated)),
    )));
    assert!(page.update(Message::RefreshTheme(generation)).units() > 0);
    drop(page.update(Message::ThemeRefreshed(
        page.theme_request,
        Err("求值失败".into()),
    )));
    assert_eq!(page.theme.palette().radii, updated.radii);
    // 其他插件操作触发重新加载时，当前主题求值失败也不能丢掉等待中的刷新通知。
    let previous = page.theme.palette();
    drop(page.load_theme());
    assert_eq!(page.update(Message::RefreshTheme(generation)).units(), 0);
    let request = page.theme_request;
    let failed = |gui| {
        let appearance = applied_appearance(gui, Err(io::Error::other("主题求值失败")));
        Message::ThemeLoaded(request, Ok(appearance))
    };
    // 同一次读取若发现磁盘上已切换主题，加载失败应回退，并丢弃旧主题的通知。
    let mut switched = page.clone();
    let mut other = gui.clone();
    other.theme = Some(selections[1].clone());
    assert_eq!(switched.update(failed(other)).units(), 0);
    assert_eq!(switched.theme.selection(), None);
    let retry = page.update(failed(gui.clone()));
    assert_eq!(page.theme.palette(), previous);
    assert_eq!(page.theme.generation(), generation);
    assert!(retry.units() > 0);
    updated.radii.control = 9.0;
    drop(page.update(Message::ThemeRefreshed(
        page.theme_request,
        Ok(Box::new(updated)),
    )));
    assert_eq!(page.theme.palette().radii, updated.radii);
    assert_eq!(page.draft.theme.as_ref(), Some(&selections[1]));
    assert_eq!(page.theme.selection(), Some(&selections[0]));
    assert!(page.update(Message::RefreshTheme(generation)).units() > 0);
    let refresh = page.theme_request;
    drop(page.load_theme());
    let before_disable = page.theme_request;
    let unavailable = Arc::new(Registry::default());
    assert!(page.set_registry(unavailable.clone()));
    drop(page.load_theme());
    let defaults = page.theme.palette();
    let mut stale = Theme::default();
    stale.accent = stale.danger;
    // 停用前发出的通知、刷新结果和设置加载结果都不能覆盖默认主题。
    assert_ne!(generation, page.theme.generation());
    assert_eq!(page.update(Message::RefreshTheme(generation)).units(), 0);
    drop(page.update(Message::ThemeRefreshed(refresh, Ok(Box::new(stale)))));
    assert_eq!(page.theme.palette(), defaults);
    for request in [before_disable, page.theme_request] {
        drop(page.update(Message::loaded_theme(request, selections[0].clone(), stale)));
        assert_eq!(page.theme.palette().accent, defaults.accent);
        assert_eq!(page.saved.theme, None);
    }
    let backups = || {
        std::fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "bac"))
            .map(|path| fs_kit::read_text(&path).unwrap())
            .collect::<Vec<_>>()
    };
    // 旧请求选中的主题已失效，但磁盘上已换成有效主题。
    GuiSettings::update_at(&gui_path, |settings| {
        settings.theme = Some(selections[1].clone());
        Ok(())
    })
    .unwrap();
    reconcile_theme(&gui_path, &mut gui, |selection| {
        Ok(selection.filter(|theme| theme == &selections[1]))
    })
    .unwrap();
    assert_eq!(gui.theme.as_ref(), Some(&selections[1]));
    assert!(backups().is_empty());

    let original = fs_kit::read_text(&gui_path).unwrap();
    reconcile_theme(&gui_path, &mut gui, |selection| {
        Ok(selection.filter(|theme| unavailable.has_theme(theme)))
    })
    .unwrap();
    assert_eq!(gui.theme, None);
    assert_eq!(GuiSettings::read_at(&gui_path).unwrap().theme, None);
    assert_eq!(backups(), [original]);

    let invalid = "theme: {plugin: colors, id: dark}\n";
    std::fs::write(&gui_path, invalid).unwrap();
    let saved = GuiSettings::update_at(&gui_path, |gui| {
        gui.window.height = 900.0;
        Ok(())
    })
    .unwrap();
    assert_eq!(saved.theme, None);
    assert_eq!(saved.window.height, 900.0);
    assert!(backups().iter().any(|text| text == invalid));
    assert_eq!(
        std::fs::read_to_string(core_path).unwrap(),
        "language: zh-hans\n"
    );
}

#[test]
fn interface_font_is_saved_and_applied_independently_of_plugin_theme() {
    use iced_controls::style::Style;
    use iced_controls::style::font::Family;
    use iced_controls::style::system_font_families;

    const MISSING: &str = "PadNorm Font Regression Missing Family";
    let root = std::env::temp_dir().join(format!("padnorm-interface-font-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let gui_path = GuiSettings::path_in(&root);
    let (output, events) = capture_output();
    let mut page = Page::new(
        root.clone(),
        &preferences(Sources::default(), Language::En, true),
        &GuiSettings::default(),
        output,
    );
    let installed = system_font_families()
        .iter()
        .map(String::as_str)
        .find(|name| *name != padnorm_theme::FONT_FAMILY);
    let selection = installed.unwrap_or(MISSING);
    let expected = Family::Name(installed.unwrap_or(padnorm_theme::FONT_FAMILY));
    drop(page.update(Message::Font(Some(selection.into()))));
    assert!(page.draft_changed());
    let revision = page.theme.palette().revision();
    assert_eq!(
        page.theme.palette().font(),
        theme::Palette::default().font()
    );
    let saved = page
        .draft_preferences()
        .save(&page.path, &gui_path, Language::En)
        .unwrap();
    let gui = GuiSettings::read_at(&gui_path).unwrap();
    assert_eq!(gui.font.as_deref(), Some(selection));
    assert!(saved.core.is_none());
    drop(page.update(Message::Applied(Ok(Box::new(saved)))));
    assert_eq!(Style::from(page.theme.palette()).font.family, expected);
    assert_eq!(page.theme.palette().revision(), revision);
    assert!(!page.draft_changed());

    drop(page.update(Message::ThemeLoaded(
        page.theme_request,
        Ok(Appearance {
            font_sizes: gui.font_sizes(),
            font: gui.font,
            selection: gui.theme,
            theme: Err("插件主题求值失败".into()),
        }),
    )));
    let padnorm_core::integrations::output::Event::Notification(notice) =
        events.try_recv().unwrap()
    else {
        panic!("主题求值失败应发出设置错误通知");
    };
    assert_eq!(notice.category, Category::Settings);
    assert_eq!(notice.message, "插件主题求值失败".into());
    drop(page.update(Message::ThemeLoaded(
        page.theme_request,
        Err("已由后台报告的读取错误".into()),
    )));
    assert!(events.try_recv().is_err());
    assert_eq!(page.theme.palette().font().family, expected);
    assert_eq!(page.theme.palette().revision(), revision);

    drop(page.update(Message::Font(None)));
    drop(page.gui_settings_changed(&GuiSettings {
        font: Some(MISSING.into()),
        ..GuiSettings::default()
    }));
    assert_eq!(page.draft.font, None);
    assert_eq!(page.saved.font.as_deref(), Some(MISSING));
    assert_eq!(
        page.theme.palette().font(),
        theme::Palette::default().font()
    );
    let reset = page
        .draft_preferences()
        .save(&page.path, &gui_path, Language::En)
        .unwrap();
    drop(page.update(Message::Applied(Ok(Box::new(reset)))));
    assert_eq!(GuiSettings::read_at(&gui_path).unwrap().font, None);
    assert!(!page.draft_changed());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn font_sizes_are_saved_and_applied_independently() {
    use iced_controls::style::Style;

    let root = std::env::temp_dir().join(format!("padnorm-font-sizes-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let gui_path = GuiSettings::path_in(&root);
    std::fs::write(&gui_path, "theme: default\n").unwrap();
    let gui = GuiSettings::read_at(&gui_path).unwrap();
    let defaults = FontSizes::default();
    assert_eq!(gui.font_sizes(), defaults);
    let (output, _) = capture_output();
    let mut page = Page::new(
        root.clone(),
        &preferences(Sources::default(), Language::En, true),
        &gui,
        output,
    );
    drop(page.update(Message::TextSize(18)));
    drop(page.update(Message::CaptionSize(16)));
    drop(page.update(Message::Undo));
    assert_eq!(page.draft.font_sizes, FontSizes { text: 18, ..defaults });
    assert_eq!(page.theme.palette().font_sizes, defaults);

    GuiSettings::update_at(&gui_path, |gui| {
        gui.caption_size = Some(15);
        Ok(())
    })
    .unwrap();
    let saved = page.draft_preferences().save(&page.path, &gui_path, Language::En).unwrap();
    drop(page.update(Message::Applied(Ok(Box::new(saved)))));
    assert_eq!(page.saved.font_sizes, FontSizes { text: 18, caption: 15 });
    assert!(!page.draft_changed());

    drop(page.update(Message::CaptionSize(16)));
    let saved = page.draft_preferences().save(&page.path, &gui_path, Language::En).unwrap();
    drop(page.update(Message::Applied(Ok(Box::new(saved)))));
    let gui = GuiSettings::read_at(&gui_path).unwrap();
    assert_eq!(gui.font_sizes(), FontSizes { text: 18, caption: 16 });
    page.theme.update(Theme {
        foreground: [1, 2, 3],
        ..Theme::default()
    });
    let style = Style::from(page.theme.palette());
    assert_eq!((style.text_size, style.text_line_height), (18.0, 18.0));
    assert_eq!((style.caption_size, style.caption_line_height), (16.0, 16.0));
    std::fs::remove_file(gui_path).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn mapping_removals_survive_late_reads_and_failed_saves() {
    if !in_isolated_process("mapping_removals_survive_late_reads_and_failed_saves") {
        return;
    }
    let original = "devices: {dualsense_edge: {}}
controller_state:
  mapped:
    offline: {name: DualSense Edge, model: dualsense_edge, targets: []}
    other: {name: Xbox 360, model: xbox_360, targets: []}
";
    let mut page = Page::new(
        PathBuf::from("unused"),
        &serde_saphyr::from_str(original).unwrap(),
        &GuiSettings::default(),
        Output::new(|_| {}),
    );
    drop(page.update(Message::RemoveMapping("offline".into())));
    let offline = if cfg!(windows) { "OFFLINE" } else { "offline" };
    let external: Settings = serde_saphyr::from_str(
        &(original.replace("offline", offline)
            + "    new: {name: DualSense, model: dualsense, targets: []}\n"),
    )
    .unwrap();
    let latest = external.remembered_devices();
    drop(page.update(external_synced(external.clone())));
    assert!(!page.draft.mappings.contains_key(offline));
    assert!(page.draft.mappings.contains_key("new"));
    drop(page.update(Message::Save));
    drop(page.update(Message::Applied(Err("写入失败".into()))));
    assert!(!page.draft.mappings.contains_key(offline));
    assert!(page.saved.mappings.contains_key(offline));
    // 失败保留未保存的移除操作，撤销不得回退新设备或改动搜索与分组状态。
    drop(page.update(Message::Search("DualSense".into())));
    drop(page.update(Message::ToggleSection(Section::Repositories)));
    drop(page.update(Message::Undo));
    assert_eq!(page.draft.mappings, latest);
    assert_eq!(page.search, "DualSense");
    assert!(!page.sections[&Section::Repositories].is_expanded());
    drop(page.update(Message::Redo));
    assert!(!page.draft.mappings.contains_key(offline));
    assert!(page.draft.mappings.contains_key("new"));
    let mut settings: Settings = serde_saphyr::from_str(
        "devices: {dualsense_edge: {}}
controller_state:
  mapped:
    other: {name: Xbox 360, model: xbox_360, targets: []}
    new: {name: DualSense, model: dualsense, targets: []}
",
    )
    .unwrap();
    settings.repositories = page.saved.sources.clone();
    settings.language = page.saved.language;
    let expected = page.draft.mappings.clone();
    drop(page.update(Message::ExternalChanged));
    drop(page.update(Message::Save));
    drop(page.update(Message::Applied(Ok(applied(settings.clone(), None)))));
    assert_eq!(page.saved.mappings, expected);
    // 保存前开始的同步结果迟到，必须丢弃并重新读取。
    assert!(page.update(external_synced(external)).units() > 0);
    drop(page.update(external_synced(settings.clone())));
    assert_eq!(page.saved.mappings, expected);
    assert_eq!(page.draft.mappings, expected);
    drop(page.update(Message::RemoveMapping("other".into())));
    drop(page.update(Message::Applied(Ok(applied(settings, None)))));
    assert_eq!(page.draft.mappings, expected);
    assert!(!page.history.can_undo() && !page.history.can_redo());
}

#[test]
fn settings_operations_preserve_drafts_on_failure_and_apply_saved_sources() {
    if !in_isolated_process(
        "settings_operations_preserve_drafts_on_failure_and_apply_saved_sources",
    ) {
        return;
    }
    let (output, events) = capture_output();
    let mut old = Sources::default();
    old.add("https://removed.example/online_repo.yaml").unwrap();
    let mut page = Page::new(
        PathBuf::from("unused"),
        &preferences(old.clone(), Language::ZhHans, true),
        &GuiSettings::default(),
        output,
    );
    drop(page.update(Message::Applied(Ok(applied(
        preferences(Sources::default(), page.saved.language, true),
        None,
    )))));
    drop(page.update(Message::Address(
        "https://draft.example/online_repo.yaml".into(),
    )));
    drop(page.update(Message::Add));
    let draft = page.draft.sources.clone();
    assert_eq!(page.draft.sources, draft);
    assert_ne!(page.draft.sources, page.saved.sources);
    let saved_language = page.saved.language;
    let language = if saved_language == Language::Fr {
        Language::De
    } else {
        Language::Fr
    };
    drop(page.update(Message::Language(language)));
    let selected_theme = padnorm_core::plugins::PluginItemRef {
        plugin: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
        id: "violet".into(),
    };
    drop(page.update(Message::Theme(Some(selected_theme))));
    assert_eq!(page.draft.theme, None);
    assert_eq!(page.saved.theme, None);
    assert_eq!(page.draft.language, language);
    assert_eq!(page.saved.language, saved_language);
    assert_eq!(padnorm_i18n::language(), saved_language);
    drop(page.update(Message::Save));
    drop(page.update(Message::Applied(Err("写入失败".into()))));
    assert_eq!(page.draft.sources, draft);
    assert_eq!(page.saved.sources, Sources::default());
    drop(page.update(Message::Reload));
    drop(page.update(Message::Applied(Err("读取失败".into()))));
    assert_eq!(page.draft.sources, draft);
    assert_eq!(page.saved.sources, Sources::default());
    assert_eq!(page.draft.language, language);
    assert_eq!(page.saved.language, saved_language);
    assert_eq!(padnorm_i18n::language(), saved_language);
    assert!(!page.preferences.running());
    assert_eq!(page.draft.theme, None);
    assert_eq!(page.saved.theme, None);
    drop(page.update(Message::ThemeLoaded(
        page.theme_request - 1,
        Err("旧主题结果".into()),
    )));
    // 过期主题结果被忽略，不产生新报错。
    assert!(events.try_recv().is_err());
    let unchanged = applied(
        preferences(page.saved.sources.clone(), saved_language, true),
        None,
    );
    assert_eq!(page.update(Message::Applied(Ok(unchanged))).units(), 0);
    let mut sources = page.saved.sources.clone();
    sources.add("https://new.example/online_repo.yaml").unwrap();
    drop(page.update(Message::Applied(Ok(applied(
        preferences(sources.clone(), saved_language, true),
        None,
    )))));
    assert_eq!(page.saved.sources, sources);
}

#[test]
fn failed_gui_write_preserves_only_uncommitted_theme_draft() {
    if !in_isolated_process("failed_gui_write_preserves_only_uncommitted_theme_draft") {
        return;
    }
    let root = std::env::temp_dir().join(format!("padnorm-split-settings-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let core_path = root.join("settings.yaml");
    let gui_path = GuiSettings::path_in(&root);
    std::fs::write(&core_path, "language: en\n").unwrap();
    let malformed_gui = "theme: [invalid\n";
    std::fs::write(&gui_path, malformed_gui).unwrap();
    let (output, events) = capture_output();
    let mut page = Page::new(
        root.clone(),
        &preferences(Sources::default(), Language::En, true),
        &GuiSettings::default(),
        output,
    );
    let selection = PluginItemRef {
        plugin: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
        id: "violet".into(),
    };

    // GUI 文件坏掉时，核心设置仍能单独提交。
    page.draft.language = Language::Fr;
    let saved = page
        .draft_preferences()
        .save(&core_path, &gui_path, page.saved.language)
        .unwrap();
    assert_eq!(saved.core.as_ref().unwrap().language, Language::Fr);
    assert!(saved.appearance.is_err());
    drop(page.update(Message::Applied(Ok(Box::new(saved)))));
    assert_eq!(page.saved.language, Language::Fr);
    assert_eq!(page.draft.language, page.saved.language);
    assert_eq!(padnorm_i18n::language(), Language::Fr);
    assert_eq!(std::fs::read_to_string(&gui_path).unwrap(), malformed_gui);

    // 同时保存两份配置时，GUI 提交失败不能抹掉已保存的核心设置或主题草稿。
    page.saved.theme = Some(selection.clone());
    page.draft.theme = None;
    page.draft.language = Language::De;
    let saved = page
        .draft_preferences()
        .save(&core_path, &gui_path, page.saved.language)
        .unwrap();
    assert_eq!(saved.core.as_ref().unwrap().language, Language::De);
    assert!(saved.appearance.is_err());
    drop(page.update(Message::Applied(Ok(Box::new(saved)))));
    assert_eq!(page.saved.language, Language::De);
    assert_eq!(page.draft.language, page.saved.language);
    assert_eq!(page.saved.theme, Some(selection));
    assert_eq!(page.draft.theme, None);
    assert!(page.draft_changed());
    assert!(events.try_recv().is_ok());
    assert!(!page.preferences.running());

    // 修复 GUI 配置后的仅主题保存，不再写入已经提交的核心文件。
    std::fs::write(&gui_path, "theme: default\n").unwrap();
    let core_text = std::fs::read_to_string(&core_path).unwrap();
    let saved = page
        .draft_preferences()
        .save(&core_path, &gui_path, page.saved.language)
        .unwrap();
    assert!(saved.core.is_none());
    assert!(saved.appearance.is_ok());
    drop(page.update(Message::Applied(Ok(Box::new(saved)))));
    assert_eq!(std::fs::read_to_string(&core_path).unwrap(), core_text);
    assert!(!page.draft_changed());
    std::fs::remove_dir_all(root).unwrap();
}

/// 全局设置外部变更：全局应用新语言，未脏草稿跟随、脏草稿保留（不覆盖未保存修改）。
#[test]
fn external_settings_change_applies_language_and_preserves_dirty_draft() {
    if !in_isolated_process("external_settings_change_applies_language_and_preserves_dirty_draft") {
        return;
    }
    let mut page = Page::new(
        PathBuf::from("unused"),
        &preferences(Sources::default(), Language::En, true),
        &GuiSettings::default(),
        Output::new(|_| {}),
    );

    // 脏草稿：用户改了语言未保存；外部变更全局应用新语言但保留草稿。
    page.draft.language = Language::ZhHans;
    let task = page.update(external_synced(preferences(
        Sources::default(),
        Language::Ja,
        true,
    )));
    assert_eq!(task.units(), 0);
    assert_eq!(page.saved.language, Language::Ja);
    assert_eq!(page.draft.language, Language::ZhHans);
    assert_eq!(padnorm_i18n::language(), Language::Ja);

    // 未脏草稿：跟随外部新语言。
    page.draft.language = page.saved.language;
    drop(page.update(external_synced(preferences(
        Sources::default(),
        Language::Ko,
        true,
    ))));
    assert_eq!(page.saved.language, Language::Ko);
    assert_eq!(page.draft.language, Language::Ko);
    assert_eq!(padnorm_i18n::language(), Language::Ko);
}

/// 仓库外部变更按 url 三方合并：草稿改过的仓库优先，外部对其它仓库的修改保留，
/// 避免整份保留脏草稿导致保存时撤销外部修改。
#[test]
fn external_repository_change_merges_with_dirty_draft() {
    let mut page = Page::new(
        PathBuf::from("unused"),
        &preferences(Sources::default(), Language::ZhHans, true),
        &GuiSettings::default(),
        Output::new(|_| {}),
    );
    let mut base = Sources::default();
    base.add("https://a.example/online_repo.yaml").unwrap();
    base.add("https://b.example/online_repo.yaml").unwrap();
    page.saved.sources = base.clone();
    page.draft.sources = base.clone();
    // 用户草稿：停用仓库 A（未保存）。
    page.draft
        .sources
        .set_enabled("https://a.example/online_repo.yaml", false)
        .unwrap();
    // 外部修改：停用仓库 B。
    let mut external = base.clone();
    external
        .set_enabled("https://b.example/online_repo.yaml", false)
        .unwrap();
    drop(page.update(external_synced(preferences(
        external.clone(),
        page.saved.language,
        true,
    ))));
    // 合并结果：A 保留草稿停用，B 采纳外部停用，两者都不丢。
    let draft = page.draft.sources.list();
    let a = draft.iter().find(|s| s.url.contains("a.example")).unwrap();
    let b = draft.iter().find(|s| s.url.contains("b.example")).unwrap();
    assert!(!a.enabled);
    assert!(!b.enabled);
    assert_eq!(page.saved.sources, external);
}

#[test]
fn external_change_is_resynced_after_save_or_reload() {
    if !in_isolated_process("external_change_is_resynced_after_save_or_reload") {
        return;
    }
    let mut page = Page::new(
        PathBuf::from("unused"),
        &preferences(Sources::default(), Language::En, true),
        &GuiSettings::default(),
        Output::new(|_| {}),
    );
    for action in [Message::Save, Message::Reload] {
        page.saved.language = Language::En;
        page.draft.language = Language::En;
        assert!(page.update(action).units() > 0);
        assert_eq!(page.update(Message::ExternalChanged).units(), 0);
        assert!(page.pending_external);
        let stale = Ok(applied(
            preferences(Sources::default(), Language::En, true),
            None,
        ));
        assert!(page.update(Message::Applied(stale)).units() > 0);
        assert!(page.external_sync.running());
        drop(page.update(external_synced(preferences(
            Sources::default(),
            Language::Ja,
            true,
        ))));
        assert_eq!(page.saved.language, Language::Ja);
        assert_eq!(page.draft.language, Language::Ja);
    }
}
