#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use padnorm_i18n::render_in;
use padnorm_message::Language;
use padnorm_plugin_api::ConfigValue;

use super::*;
use crate::plugins::apply_config_value;
use crate::plugins::manifest::validate_configuration;

fn diagnostic_text(text: &Text) -> std::borrow::Cow<'_, str> {
    render_in(Language::ZhHans, text)
}

macro_rules! resolve_target {
    ($name:ident, $field:ident, $resolve:ident) => {
        impl Registry {
            pub(super) fn $resolve(&self, key: &ControlId) -> Option<$name> {
                self.$field
                    .iter()
                    .find(|target| target.key() == key)
                    .cloned()
            }
        }
    };
}
resolve_target!(ButtonTarget, buttons, resolve_button);
resolve_target!(StickTarget, sticks, resolve_stick);
resolve_target!(TriggerTarget, triggers, resolve_trigger);

fn manifest() -> Manifest {
    serde_saphyr::from_str(
            "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nsticks: [{id: a, name: {en: 摇杆A}}]\nbuttons: [{id: d, name: {en: 按键D}}]\ntriggers: [{id: g, name: {en: 扳机G}}]\n",
        ).unwrap()
}

#[test]
fn reload_reuses_unchanged_entries_and_refreshes_changed_assets() {
    let root = std::env::temp_dir().join(format!("padnorm-reload-{}", std::process::id()));
    let directory = root.join("offline/example");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("manifest.yaml"),
        "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nlogo: icon.png\nconfig: config.yaml\nbuttons: [{id: action, name: {en: 按键}}]\n",
    )
    .unwrap();
    std::fs::write(
        directory.join("config.yaml"),
        "fields: [{id: speed, name: {en: Speed}, scope: global, type: slider, min: 1, max: 10, value: 5, step: 1}]",
    )
    .unwrap();
    let first = resvg::tiny_skia::Pixmap::new(2, 1)
        .unwrap()
        .encode_png()
        .unwrap();
    std::fs::write(directory.join("icon.png"), &first).unwrap();
    let registry = Registry::load(&root).unwrap();
    let icon = registry.logo(&registry.entries()[0]).unwrap() as *const PngIcon;
    // 清单原文与图标/配置元数据均未变化：复用已解码结果，不重新解码 PNG。
    let refreshed = registry.reload(&root).unwrap();
    let reused = refreshed.logo(&refreshed.entries()[0]).unwrap() as *const PngIcon;
    assert!(std::ptr::eq(icon, reused));
    assert_eq!(
        registry.configuration("019b6bae-8fc4-49c9-aef2-2e392d022e7e"),
        refreshed.configuration("019b6bae-8fc4-49c9-aef2-2e392d022e7e")
    );
    // 图标文件变化即使清单原文不变也必须重新解码。
    let second = resvg::tiny_skia::Pixmap::new(3, 1)
        .unwrap()
        .encode_png()
        .unwrap();
    std::fs::write(directory.join("icon.png"), &second).unwrap();
    let changed = refreshed.reload(&root).unwrap();
    assert_eq!(changed.logo(&changed.entries()[0]).unwrap().width, 3);
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn reload_rejects_asset_junction_even_when_it_points_inside_the_plugin() {
    use padnorm_platform::filesystem::test_support;

    let root = std::env::temp_dir().join(format!("padnorm-asset-junction-{}", std::process::id()));
    let directory = root.join("offline/example");
    let assets = directory.join("assets");
    let real_assets = directory.join("real-assets");
    fs::create_dir_all(&assets).unwrap();
    fs::write(
        directory.join("manifest.yaml"),
        "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: Example}\nlogo: assets/icon.png\nconfig: assets/config.yaml\n",
    )
    .unwrap();
    fs::write(assets.join("config.yaml"), "fields: []").unwrap();
    resvg::tiny_skia::Pixmap::new(1, 1)
        .unwrap()
        .save_png(assets.join("icon.png"))
        .unwrap();
    let registry = Registry::load(&root).unwrap();
    assert!(registry.entries()[0].is_registered());
    assert!(registry.logo(&registry.entries()[0]).is_some());

    fs::rename(&assets, &real_assets).unwrap();
    test_support::create_directory_link(&real_assets, &assets).unwrap();
    let reloaded = registry.reload(&root).unwrap();
    let entry = &reloaded.entries()[0];
    assert!(!entry.is_registered());
    assert!(reloaded.logo(entry).is_none());
    assert_eq!(entry.diagnostics.len(), 2);
    assert!(
        entry
            .diagnostics
            .iter()
            .all(|item| diagnostic_text(&item.message).contains("重解析点"))
    );
    test_support::remove_directory_link(&assets).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn localized_declarations_accept_any_order_and_fall_back_to_default_language() {
    for legacy in ["旧格式名称", "[{en: Old name}]"] {
        assert!(serde_saphyr::from_str::<padnorm_plugin_api::LocalizedText>(legacy).is_err());
    }
    assert!(serde_json::from_str::<padnorm_plugin_api::LocalizedText>("\"Old name\"").is_err());
    let yaml = r#"
id: localized
guid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e
default_language: fr
license: GPLv3
name: {zh-hans: 中文名称, en: English name, fr: Nom par défaut, de: ' '}
description: {zh-hans: 中文简介, fr: Description par défaut}
buttons: [{id: action, name: {fr: Bouton, en: Button, zh-hans: 按钮}}]
sticks: [{id: stick, name: {fr: Stick monolingue}}]
triggers: [{id: trigger, name: {fr: Gâchette}}]
"#;
    let manifest: Manifest = serde_saphyr::from_str(yaml).unwrap();
    let reordered: Manifest = serde_saphyr::from_str(&yaml.replace(
        "zh-hans: 中文名称, en: English name, fr: Nom par défaut",
        "fr: Nom par défaut, zh-hans: 中文名称, en: English name",
    ))
    .unwrap();
    assert_eq!(manifest, reordered);
    assert_eq!(manifest.license, "GPLv3");
    assert_eq!(manifest.name.get("zh-hans", "fr"), "中文名称");
    assert_eq!(manifest.name.get("en", "fr"), "English name");
    assert_eq!(manifest.name.get("ko", "fr"), "Nom par défaut");
    assert_eq!(manifest.name.get("de", "fr"), "Nom par défaut");
    assert!(manifest.name.translation("de").is_none());
    let mut blank = manifest.clone();
    blank.description = serde_saphyr::from_str("{fr: ' ', ko: ''}").unwrap();
    assert!(blank.description.is_empty());
    assert!(blank.description.get("ko", "fr").is_empty());
    assert!(
        !serde_json::to_value(&blank)
            .unwrap()
            .as_object()
            .unwrap()
            .contains_key("description")
    );
    blank.name.0.insert("fr".into(), " ".into());
    assert!(validate_manifest(&blank).is_err());
    assert_eq!(
        manifest.description.get("ko", "fr"),
        "Description par défaut"
    );
    assert_eq!(manifest.buttons[0].name.get("de", "fr"), "Bouton");
    assert_eq!(manifest.sticks[0].name.get("en", "fr"), "Stick monolingue");
    assert_eq!(manifest.triggers[0].name.get("en", "fr"), "Gâchette");
    let wire = serde_json::to_string(&manifest).unwrap();
    assert_eq!(serde_json::from_str::<Manifest>(&wire).unwrap(), manifest);
    let configuration: padnorm_plugin_api::Configuration = serde_saphyr::from_str(
            "fields: [{id: enabled, name: {fr: Activer, en: Enable, zh-hans: 启用}, description: {fr: Description}, type: toggle, value: true}, {id: fallback, name: {fr: Activer}, type: toggle, value: false}]",
        )
        .unwrap();
    validate_configuration(&configuration, "fr").unwrap();
    assert!(validate_configuration(&configuration, "en").is_err());
    let field = &configuration.fields[0];
    assert_eq!(field.name.get("zh-hans", "fr"), "启用");
    assert_eq!(field.name.get("de", "fr"), "Activer");
    assert_eq!(field.description.get("de", "fr"), "Description");
    let wire = serde_json::to_string(&configuration).unwrap();
    assert_eq!(
        serde_json::from_str::<padnorm_plugin_api::Configuration>(&wire).unwrap(),
        configuration
    );
    let mut registry = Registry::default();
    let mut missing_default = manifest.clone();
    missing_default.name.0.remove("fr");
    assert!(registry.register(missing_default).is_err());
    let mut missing_default = manifest.clone();
    missing_default.buttons[0].name.0.remove("fr");
    assert!(registry.register(missing_default).is_err());
    let mut missing_default = configuration;
    missing_default.fields[0].name.0.remove("fr");
    assert!(validate_configuration(&missing_default, "fr").is_err());
    registry.register(manifest).unwrap();
    assert_eq!(registry.button_targets()[0].key().id, "action");
    assert_eq!(registry.sticks()[0].key().id, "stick");
    assert_eq!(registry.triggers()[0].key().id, "trigger");
}

#[test]
fn declarations_resolve_stable_ids_after_registration_order_and_name_changes() {
    let yaml = "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nbuttons: [{id: first, name: {en: 第一个}}, {id: second, name: {en: 第二个}}]\nsticks: [{id: axis, name: {en: 摇杆}}, {id: axis2, name: {en: 摇杆2}}]\ntriggers: [{id: fire, name: {en: 扳机}}, {id: fire2, name: {en: 扳机2}}]\n";
    let mut first = Registry::default();
    first
        .register(serde_saphyr::from_str(yaml).unwrap())
        .unwrap();
    let target = first.button_targets()[0].clone();
    let stick = first.sticks()[0].clone();
    let trigger = first.triggers()[0].clone();
    let saved_stick = serde_saphyr::to_string(stick.key()).unwrap();
    let saved_trigger = serde_saphyr::to_string(trigger.key()).unwrap();
    let saved = serde_saphyr::to_string(target.key()).unwrap();
    assert!(saved.contains("plugin: 019b6bae-8fc4-49c9-aef2-2e392d022e7e"));
    assert!(saved.contains("id: first"));
    let mut other = manifest();
    other.id = "other".into();
    other.guid = "00000000-0000-4000-8000-000000000001".into();
    let mut registry = Registry::default();
    registry.register(other).unwrap();
    let mut reordered: Manifest = serde_saphyr::from_str(yaml).unwrap();
    reordered.id = "改名后的插件ID".into();
    reordered.buttons.reverse();
    reordered.sticks.reverse();
    reordered.triggers.reverse();
    reordered.name.0.insert("en".into(), "改名后的插件".into());
    for control in reordered
        .buttons
        .iter_mut()
        .chain(&mut reordered.sticks)
        .chain(&mut reordered.triggers)
    {
        control.name.0.insert("en".into(), "改名后的控件".into());
    }
    registry.register(reordered).unwrap();
    let key: ControlId = serde_saphyr::from_str(&saved).unwrap();
    let resolved = registry.resolve_button(&key).unwrap();
    assert_eq!(resolved, target);
    assert_eq!(resolved.key(), &key);
    let key: ControlId = serde_saphyr::from_str(&saved_stick).unwrap();
    let resolved = registry.resolve_stick(&key).unwrap();
    assert_eq!(resolved, stick);
    assert_eq!(resolved.key(), &key);
    let key: ControlId = serde_saphyr::from_str(&saved_trigger).unwrap();
    let resolved = registry.resolve_trigger(&key).unwrap();
    assert_eq!(resolved, trigger);
    assert_eq!(resolved.key(), &key);
    assert!(
        registry
            .resolve_button(&ControlId {
                plugin: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
                id: "axis".into()
            })
            .is_none()
    );
}

#[test]
fn config_slider_pairs_preserve_independent_values_and_require_a_partner_in_scope() {
    let yaml = r#"
fields:
  - {id: x, name: {en: X}, type: slider, min: 0, max: 100, step: 1, value: 25, pair_with_next: true}
  - {id: enabled, name: {en: Enabled}, type: toggle, value: true, scope: binding}
  - {id: y, name: {en: Y}, type: slider, min: 0, max: 100, step: 1, value: 50}
"#;
    let mut configuration: padnorm_plugin_api::Configuration =
        serde_saphyr::from_str(yaml).unwrap();
    validate_configuration(&configuration, "en").unwrap();
    assert!(apply_config_value(
        &mut configuration.fields[0].control,
        &ConfigValue::Slider(25.5)
    ));
    let saved = serde_saphyr::to_string(&configuration).unwrap();
    let round_trip: padnorm_plugin_api::Configuration = serde_saphyr::from_str(&saved).unwrap();
    assert_eq!(configuration, round_trip);
    assert_eq!(
        ConfigValue::from(&configuration.fields[2].control),
        ConfigValue::Slider(50.0)
    );

    configuration.fields[1].scope = ConfigScope::Global;
    assert!(validate_configuration(&configuration, "en").is_err());
    configuration.fields[1].scope = ConfigScope::Binding;
    configuration.fields[2].scope = ConfigScope::Binding;
    assert!(validate_configuration(&configuration, "en").is_err());
}

#[test]
fn external_declarations_are_required_sorted_and_reread_from_disk() {
    let root = std::env::temp_dir().join(format!(
        "padnorm-plugins-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    assert!(Registry::load(&root).unwrap().manifests().is_empty());
    fs::create_dir(&root).unwrap();
    fs::write(root.join("README.md"), "插件目录").unwrap();
    fs::create_dir(root.join("legacy")).unwrap();
    fs::write(
        root.join("legacy/manifest.yaml"),
        serde_saphyr::to_string(&manifest()).unwrap(),
    )
    .unwrap();
    assert!(Registry::load(&root).unwrap().manifests().is_empty());
    fs::create_dir_all(root.join("offline/b")).unwrap();
    let missing = Registry::load(&root).unwrap();
    assert!(missing.manifests().is_empty());
    assert_eq!(missing.entries().len(), 1);
    #[cfg(padnorm_desktop)]
    assert_eq!(missing.entries()[0].name(Language::ZhHans), "b");
    assert_eq!(missing.entries()[0].directory, root.join("offline/b"));
    assert!(missing.entries()[0].manifest.is_none());
    assert_eq!(missing.entries()[0].updated_at, None);
    assert!(!missing.entries()[0].is_registered());
    assert_eq!(missing.entries()[0].diagnostics, missing.diagnostics());
    assert_eq!(missing.diagnostics()[0].level, DiagnosticLevel::Error);
    assert!(diagnostic_text(&missing.diagnostics()[0].message).contains("manifest.yaml"));
    let path = root.join("offline").join("b").join("manifest.yaml");
    fs::write(
            &path,
            "id: b\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 初始名称}\nversion: 开发预览\nauthor: 插件作者\ndescription: {en: 列表展示用简介}\nbuttons: [{id: action, name: {en: 动作}}]\n",
        )
        .unwrap();
    fs::create_dir(root.join("offline/a")).unwrap();
    fs::write(
        root.join("offline/a/manifest.yaml"),
        "id: a\nguid: 00000000-0000-4000-8000-000000000001\nname: {en: A}\n",
    )
    .unwrap();
    let loaded = Registry::load(&root).unwrap();
    assert_eq!(loaded.manifests()[0].id, "a");
    assert_eq!(loaded.manifests()[1].name.get("en", "en"), "初始名称");
    assert_eq!(loaded.entries().len(), 2);
    assert!(loaded.entries().iter().all(PluginEntry::is_registered));
    #[cfg(padnorm_desktop)]
    assert_eq!(loaded.entries()[1].name(Language::ZhHans), "初始名称");
    assert_eq!(
        loaded.entries()[1].updated_at,
        Some(fs::metadata(&path).unwrap().modified().unwrap())
    );
    let metadata = loaded.entries()[1].manifest.as_ref().unwrap();
    assert_eq!(metadata.guid, "019b6bae-8fc4-49c9-aef2-2e392d022e7e");
    assert_eq!(metadata.version, "开发预览");
    assert_eq!(metadata.author, "插件作者");
    assert!(
        loaded.entries()[0]
            .manifest
            .as_ref()
            .unwrap()
            .author
            .is_empty()
    );
    assert_eq!(metadata.description.get("en", "en"), "列表展示用简介");
    assert_eq!(metadata.buttons[0].id, "action");
    let key = loaded.button_targets()[0].key();
    fs::write(
            &path,
            "id: b\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 修改后的名称}\nbuttons: [{id: action, name: {en: 新动作名称}}]\n",
        )
        .unwrap();
    let reloaded = Registry::load(&root).unwrap();
    assert!(reloaded.resolve_button(key).is_some());
    assert_eq!(reloaded.manifests()[1].name.get("en", "en"), "修改后的名称");
    assert_eq!(
        reloaded.manifests()[1].buttons[0].name.get("en", "en"),
        "新动作名称"
    );
    fs::write(
        &path,
        "id: b\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 错误声明}\nbutton: []\n",
    )
    .unwrap();
    let invalid = Registry::load(&root).unwrap();
    assert_eq!(invalid.manifests().len(), 1);
    assert_eq!(invalid.entries().len(), 2);
    assert!(invalid.entries()[0].is_registered());
    assert!(!invalid.entries()[1].is_registered());
    #[cfg(padnorm_desktop)]
    assert_eq!(invalid.entries()[1].name(Language::ZhHans), "b");
    assert!(
        diagnostic_text(&invalid.diagnostics()[0].message).contains(&path.display().to_string())
    );
    fs::write(
        &path,
        "id: b\nguid: 00000000-0000-4000-8000-000000000001\nname: {en: 重复插件}\n",
    )
    .unwrap();
    let duplicate = Registry::load(&root).unwrap();
    assert_eq!(duplicate.manifests().len(), 1);
    assert_eq!(duplicate.entries().len(), 2);
    assert!(!duplicate.entries()[1].is_registered());
    #[cfg(padnorm_desktop)]
    assert_eq!(duplicate.entries()[1].name(Language::ZhHans), "重复插件");
    assert_eq!(duplicate.entries()[1].manifest.as_ref().unwrap().id, "b");
    assert_eq!(
        duplicate.entries()[1].diagnostics[0].plugin.as_deref(),
        Some("00000000-0000-4000-8000-000000000001")
    );
    assert_eq!(duplicate.diagnostics()[0].level, DiagnosticLevel::Error);
    assert!(diagnostic_text(&duplicate.diagnostics()[0].message).contains("GUID 重复"));
    fs::create_dir_all(root.join("online/conflict")).unwrap();
    fs::write(
        root.join("online/conflict/manifest.yaml"),
        "id: online\nguid: 00000000-0000-4000-8000-000000000001\nname: {en: 在线重复}\n",
    )
    .unwrap();
    let conflict = Registry::load(&root).unwrap();
    assert!(conflict.manifests().is_empty());
    assert_eq!(conflict.entries().len(), 3);
    assert_eq!(conflict.entries()[0].source, PluginSource::Offline);
    assert_eq!(conflict.entries()[2].source, PluginSource::Online);
    assert!(conflict.entries().iter().all(|entry| {
        !entry.is_registered()
            && entry
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic_text(&diagnostic.message).contains("两边均拒绝加载"))
    }));
    assert!(
        root.canonicalize()
            .unwrap()
            .starts_with(std::env::temp_dir().canonicalize().unwrap())
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn png_logo_and_control_icons_load_and_bad_images_only_warn() {
    let root = std::env::temp_dir().join(format!("padnorm-png-{}", std::process::id()));
    let directory = root.join("offline/plugin");
    fs::create_dir_all(&directory).unwrap();
    let mut image = resvg::tiny_skia::Pixmap::new(80, 40).unwrap();
    image.fill(resvg::tiny_skia::Color::from_rgba8(240, 80, 20, 128));
    image.save_png(directory.join("button.png")).unwrap();
    fs::write(directory.join("broken.png"), "不是 PNG").unwrap();
    fs::write(directory.join("manifest.yaml"), "id: png\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: PNG测试}\nlogo: button.png\nbuttons:\n  - {id: good, name: {en: 图标按钮}, icon: button.png}\n  - {id: bad, name: {en: 坏图标}, icon: broken.png}\n  - {id: absent, name: {en: 缺失图标}, icon: missing.png}\n").unwrap();
    let registry = Registry::load(&root).unwrap();
    assert_eq!(registry.manifests().len(), 1);
    assert_eq!(registry.button_targets().len(), 3);
    assert!(registry.entries()[0].is_registered());
    assert_eq!(registry.entries()[0].diagnostics, registry.diagnostics());
    let logo = registry.logo(&registry.entries()[0]).unwrap();
    assert_eq!((logo.width, logo.height), (80, 40));
    assert_eq!(logo.rgba[3], 128);
    // PNG 解码后的预乘像素必须还原，避免半透明图标在 UI 中二次变暗。
    assert!(logo.rgba[0] >= 238);
    assert!(
        registry
            .button_icon(&registry.button_targets()[0])
            .is_some()
    );
    assert!(
        registry
            .button_icon(&registry.button_targets()[1])
            .is_none()
    );
    assert!(
        registry
            .button_icon(&registry.button_targets()[2])
            .is_none()
    );
    assert_eq!(registry.diagnostics().len(), 2);
    assert!(
        registry
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.level == DiagnosticLevel::Warning
                && diagnostic.plugin.as_deref() == Some("019b6bae-8fc4-49c9-aef2-2e392d022e7e"))
    );
    // 即使声明未通过注册，列表仍能访问已读出的信息和 logo。
    fs::write(directory.join("manifest.yaml"), "id: png\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 未通过声明}\nlogo: button.png\nbuttons: [{id: duplicate, name: {en: A}}, {id: duplicate, name: {en: B}}]\n").unwrap();
    let rejected = Registry::load(&root).unwrap();
    assert!(rejected.manifests().is_empty());
    assert_eq!(rejected.entries().len(), 1);
    assert!(!rejected.entries()[0].is_registered());
    #[cfg(padnorm_desktop)]
    assert_eq!(rejected.entries()[0].name(Language::ZhHans), "未通过声明");
    assert!(rejected.logo(&rejected.entries()[0]).is_some());
    assert_eq!(
        rejected.entries()[0].diagnostics[0].level,
        DiagnosticLevel::Error
    );
    // 列表含失败目录时，logo 仍按所属目录读取，不依赖有效注册项的序号。
    fs::create_dir(root.join("offline/a-broken")).unwrap();
    fs::write(
            directory.join("manifest.yaml"),
            "id: png\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: PNG测试}\nlogo: button.png\n",
        )
        .unwrap();
    let mixed = Registry::load(&root).unwrap();
    assert_eq!(mixed.entries().len(), 2);
    assert_eq!(mixed.manifests().len(), 1);
    assert!(!mixed.entries()[0].is_registered());
    assert!(mixed.logo(&mixed.entries()[0]).is_none());
    assert!(mixed.entries()[1].is_registered());
    assert_eq!(mixed.logo(&mixed.entries()[1]).unwrap().width, 80);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn mappings_preserve_unavailable_plugin_controls_when_reading_and_saving() {
    use crate::mapping::Target;
    use crate::settings::profile::Profile;
    let unknown = "{plugin: {plugin: __missing_plugin__, id: button}}";
    let target: Target = serde_saphyr::from_str(unknown).unwrap();
    let Target::Plugin { plugin } = &target else {
        panic!("应保留插件引用")
    };
    let identity = Arc::downgrade(&plugin.0);
    assert!(plugin.plugin(&Registry::default()).is_none());
    assert_eq!(plugin.key().plugin, "__missing_plugin__");
    assert_eq!(serde_saphyr::from_str::<Target>(unknown).unwrap(), target);
    let stick: StickTarget =
        serde_saphyr::from_str("{plugin: __missing_plugin__, id: axis}").unwrap();
    let trigger: TriggerTarget =
        serde_saphyr::from_str("{plugin: __missing_plugin__, id: trigger}").unwrap();
    assert!(stick.plugin(&Registry::default()).is_none());
    assert!(trigger.plugin(&Registry::default()).is_none());
    for device in crate::mapping::gamepad::device::models::DEVICES {
        let yaml = Profile::for_device(device).to_yaml().unwrap();
        let yaml = yaml
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n");
        let target = "gamepad: south";
        let unknown = yaml.replacen(
            target,
            "plugin: {plugin: __missing_plugin__, id: button}",
            1,
        );
        assert_ne!(unknown, yaml);
        let mut profile = Profile::parse_for_device(&unknown, device).unwrap();
        for layer in &mut profile.layers {
            layer
                .edit_axis(crate::mapping::gamepad::Axis::LeftStick)
                .stick_mut()
                .plugin = Some(stick.clone());
            layer
                .edit_axis(crate::mapping::gamepad::Axis::LeftTrigger)
                .trigger_mut()
                .plugin = Some(trigger.clone());
        }
        let saved = profile.to_yaml().unwrap();
        assert!(saved.contains("__missing_plugin__"));
        assert_eq!(Profile::parse_for_device(&saved, device).unwrap(), profile);
        assert!(registry().unwrap().resolve_button(plugin.key()).is_none());
    }
    drop(target);
    assert!(identity.upgrade().is_none());
    assert!(serde_saphyr::from_str::<Target>("{plugin: {plugin: '', id: button}}").is_err());
}

#[test]
fn declarations_join_all_device_catalogs_without_becoming_physical_capabilities() {
    let mut registry = Registry::default();
    registry.register(manifest()).unwrap();
    let controls: Vec<_> = registry
        .controls()
        .map(|(id, item)| (id, item.name.get("en", "en")))
        .collect();
    let key = |id: &str| ControlId {
        plugin: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
        id: id.into(),
    };
    assert_eq!(
        controls,
        [
            (Control::Stick(key("a")), "摇杆A"),
            (Control::Button(Button::Plugin(key("d"))), "按键D"),
            (Control::Trigger(key("g")), "扳机G"),
        ]
    );
    for device in crate::mapping::gamepad::device::models::DEVICES {
        let items = registry.controls_for_device(device.id).unwrap();
        assert_eq!(
            items.len(),
            device.input_capabilities().buttons().count() + 2 + controls.len()
        );
        assert_eq!(items.iter().collect::<BTreeSet<_>>().len(), items.len());
        assert_eq!(
            &items[items.len() - 3..],
            controls
                .iter()
                .map(|(id, _)| id.clone())
                .collect::<Vec<_>>()
        );
    }
    assert!(registry.controls_for_device("missing").is_err());
}

#[test]
fn invalid_declarations_do_not_partially_register_and_plugin_guids_isolate_controls() {
    let mut registry = Registry::default();
    registry.register(manifest()).unwrap();
    assert!(registry.register(manifest()).is_err());
    let mut duplicate_guid = manifest();
    duplicate_guid.id = "renamed".into();
    duplicate_guid.guid.make_ascii_uppercase();
    assert!(
        diagnostic_text(&Text::from(registry.register(duplicate_guid).unwrap_err()))
            .contains("GUID 重复")
    );
    let mut duplicate = manifest();
    duplicate.id = "duplicate".into();
    duplicate.guid = "00000000-0000-4000-8000-000000000001".into();
    duplicate.buttons[0].id = duplicate.sticks[0].id.clone();
    assert!(
        diagnostic_text(&Text::from(registry.register(duplicate).unwrap_err()))
            .contains("控件 ID 重复")
    );
    for invalid_id in ["", " example", "example "] {
        let mut invalid = manifest();
        invalid.id = invalid_id.into();
        assert!(registry.register(invalid).is_err());
    }
    let mut duplicate_theme = manifest();
    duplicate_theme.guid = "00000000-0000-4000-8000-000000000001".into();
    let theme = padnorm_plugin_api::ThemeDeclaration {
        id: "violet".into(),
        name: padnorm_plugin_api::LocalizedText([("en".into(), "Violet".into())].into()),
    };
    duplicate_theme.themes = vec![theme.clone(), theme];
    assert!(registry.register(duplicate_theme).is_err());
    assert_eq!(registry.manifests().len(), 1);
    assert_eq!(registry.themes().count(), 0);
    for invalid_guid in [
        "",
        "not-a-guid",
        "019b6bae8fc449c9aef22e392d022e7e",
        "019b6bae-8fc4-49c9-aef2-2e392d022e7g",
        " 019b6bae-8fc4-49c9-aef2-2e392d022e7e",
    ] {
        let mut invalid = manifest();
        invalid.id = "invalid".into();
        invalid.guid = invalid_guid.into();
        assert!(registry.register(invalid).is_err());
    }
    let mut invalid = manifest();
    invalid.id = "invalid".into();
    invalid.buttons[0].name.0.insert("en".into(), "  ".into());
    assert!(registry.register(invalid).is_err());
    for path in [
        "../config.yaml",
        "/config.yaml",
        "C:/config.yaml",
        "settings/../config.yaml",
        "settings\\config.yaml",
        "manifest.yaml",
        "main.lua",
    ] {
        let mut invalid = manifest();
        invalid.config = Some(path.into());
        assert!(registry.register(invalid).is_err(), "{path}");
    }
    for fields in [
        "[{id: n, name: {en: 数值}, type: slider, min: 1, max: 0, step: 1, value: 0}]",
        "[{id: n, name: {en: 数值}, type: slider, min: 0, max: 1, step: 0, value: 0}]",
        "[{id: n, name: {en: 数值}, type: slider, min: 0, max: 1, step: 1, value: 2}]",
        "[{id: a, name: {en: 开关}, type: toggle, value: true}, {id: a, name: {en: 重复}, type: toggle, value: false}]",
        "[{id: a, name: {en: 按钮}, type: button, value: {axis: left_stick}}]",
        "[{id: a, name: {en: 按钮}, type: button, value: {button: {plugin: {plugin: abc, id: a}}}}]",
    ] {
        let configuration = serde_saphyr::from_str(&format!("fields: {fields}")).unwrap();
        assert!(
            validate_configuration(&configuration, "en").is_err(),
            "{fields}"
        );
    }
    assert_eq!(registry.manifests().len(), 1);
    assert_eq!(registry.controls().count(), 3);
    let mut other = manifest();
    other.guid = "00000000-0000-4000-8000-000000000001".into();
    registry.register(other).unwrap();
    let items: BTreeSet<_> = registry.controls().map(|(id, _)| id).collect();
    assert_eq!(items.len(), 6);
    let mut same_id = manifest();
    same_id.guid = "AAAAAAAA-0000-4000-8000-000000000002".into();
    registry.register(same_id).unwrap();
    assert_eq!(registry.manifests().len(), 3);
    assert_eq!(
        registry.manifests()[2].guid,
        "aaaaaaaa-0000-4000-8000-000000000002"
    );
    let items: BTreeSet<_> = registry.controls().map(|(id, _)| id).collect();
    assert_eq!(items.len(), 9);
    for (index, target) in registry.button_targets().iter().enumerate() {
        assert_eq!(target.plugin(&registry), Some(index));
        assert_eq!(target.key().plugin, registry.manifests()[index].guid);
    }
    let uppercase: ButtonTarget =
        serde_saphyr::from_str("{plugin: AAAAAAAA-0000-4000-8000-000000000002, id: d}").unwrap();
    assert_eq!(uppercase, registry.button_targets()[2]);
    assert!(serde_saphyr::from_str::<Manifest>("id: p\nname: {en: 插件}\n").is_err());
    assert!(
        serde_saphyr::from_str::<Manifest>(
            "id: p\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 插件}\nbutton: []"
        )
        .is_err()
    );
}
