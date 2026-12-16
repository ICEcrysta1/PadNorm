#![expect(clippy::disallowed_macros, reason = "测试输出截图、性能或失败诊断")]
#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::process::Stdio;

use padnorm_i18n::render_in;
use padnorm_message::Language;
use padnorm_platform::process::background;
use padnorm_platform::process::test_support::ProcessExit;
use padnorm_plugin_api::ActiveBinding;
use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::ConfigControl;
use padnorm_plugin_api::ConfigField;
use padnorm_plugin_api::ConfigForm;
use padnorm_plugin_api::ConfigScope;
use padnorm_plugin_api::ControlDeclaration;
use padnorm_plugin_api::InputFrame;
use padnorm_plugin_api::Manifest;
use padnorm_plugin_api::StickContribution;
use padnorm_plugin_api::StickInput;

use super::*;
use crate::integrations::output::Event;
use crate::integrations::output::Output;

impl From<InputFrame> for PluginInput {
    fn from(frame: InputFrame) -> Self {
        Self {
            frame,
            ..Self::default()
        }
    }
}

impl Runtime {
    pub(crate) const REPORT_IDLE_INTERVAL: Duration = Duration::from_millis(100);

    fn input(&mut self, frames: Vec<InputFrame>) -> bool {
        self.submit_input(frames.into_iter().map(PluginInput::from).collect(), true)
    }
}

fn diagnostic_text(text: &Text) -> std::borrow::Cow<'_, str> {
    render_in(Language::ZhHans, text)
}

#[test]
fn theme_callbacks_run_without_input_sessions_and_require_a_declared_theme() {
    let (mut registry, directory) = fixture(
        "theme-only",
        r#"
            local started, duration = false, 150
            return { theme = function(id, host)
                assert(id == 'violet')
                assert(host.config.dark == true)
                assert(host.request_update == nil and host.warn == nil)
                if not started then
                    started = true
                    host.spawn(function()
                        host.sleep(10)
                        duration = 270
                        host.request_theme_update()
                        host.request_theme_update()
                    end)
                end
                if host.language == 'en' then
                    return { blue = 0x919bcc }
                end
                if host.language == 'fr' then
                    return { radii = { select_option = 3 } }
                end
                if host.language == 'de' then
                    return { motion = { popup_easing = 'invalid' } }
                end
                assert(host.language == 'ja')
                if duration == 270 then
                    return { blue = 0x112233, radii = { control = 9 },
                             motion = { toggle_duration_ms = duration } }
                end
                return { background = 0x14151b, blue = 0x919bcc, active_thumb = 0x123456,
                         font_family = 'Arial',
                         motion = { toggle_duration_ms = duration, popup_easing = 'ease_in_out',
                                    controller_flow_period_ms = 0 },
                         controller_glow = 0x626eab, controller_flow = 0xb8a6f0,
                         controller_inner_glow = 0x2f81f7,
                         warning_text = 0xf2cf8a, danger_text = 0xf2a4aa,
                         radii = { control = 0, panel = 11.5,
                                   segment_option = 4.5, select_option = 2 } }
            end }
        "#,
    );
    let manifest = Arc::make_mut(&mut registry.manifests[0]);
    manifest.buttons.clear();
    manifest.sticks.clear();
    manifest.triggers.clear();
    let script = PluginCapabilities::of(manifest);
    assert!(script.is_empty() && script.needs_session());
    manifest.themes.push(padnorm_plugin_api::ThemeDeclaration {
        id: "violet".into(),
        name: padnorm_plugin_api::LocalizedText([("en".into(), "Violet".into())].into()),
    });
    let selection = crate::plugins::PluginItemRef {
        plugin: manifest.guid.clone(),
        id: "violet".into(),
    };
    registry.configurations.insert(
        selection.plugin.clone(),
        ConfigForm {
            fields: vec![ConfigField {
                id: "dark".into(),
                name: Default::default(),
                description: Default::default(),
                scope: ConfigScope::Global,
                control: ConfigControl::Toggle { value: true },
            }],
        },
    );
    assert_eq!(registry.themes().count(), 1);
    assert!(!PluginCapabilities::of(&registry.manifests[0]).needs_session());
    let runtime = Runtime::new(&registry, Wake::new().unwrap());
    assert!(runtime.workers.iter().all(Option::is_none));
    let session = start_theme(&registry, &selection, Language::Ja).unwrap();
    let appearance = session.evaluate(None).unwrap();
    assert!(session.matches(&registry.clone(), &selection));
    let mut replaced = registry.clone();
    replaced.configurations.clear();
    assert!(!session.matches(&replaced, &selection));
    let mut replaced = registry.clone();
    replaced.manifests[0] = Arc::new((*registry.manifests[0]).clone());
    assert!(!session.matches(&replaced, &selection));
    assert_eq!(appearance.font_family.as_deref(), Some("Arial"));
    assert_eq!(appearance.motion.toggle_duration_ms, Some(150));
    assert_eq!(appearance.motion.controller_flow_period_ms, Some(0));
    assert_eq!(
        appearance.motion.popup_easing,
        Some(padnorm_plugin_api::Easing::EaseInOut)
    );
    assert_eq!(appearance.background, Some(0x14151b));
    assert_eq!(appearance.blue, Some(0x919bcc));
    assert_eq!(appearance.controller_glow, Some(0x626eab));
    assert_eq!(appearance.controller_flow, Some(0xb8a6f0));
    assert_eq!(appearance.controller_inner_glow, Some(0x2f81f7));
    assert_eq!(appearance.controller_fill, None);
    assert_eq!(appearance.active_thumb, Some(0x123456));
    assert_eq!(appearance.warning, None);
    assert_eq!(appearance.warning_text, Some(0xf2cf8a));
    assert_eq!(appearance.danger, None);
    assert_eq!(appearance.danger_text, Some(0xf2a4aa));
    assert_eq!(appearance.success_foreground, None);
    assert_eq!(appearance.mapping_icon_foreground, None);
    assert_eq!(appearance.controller_foreground, None);
    assert_eq!(
        appearance.radii,
        padnorm_plugin_api::ThemeRadii {
            control: Some(0.0),
            panel: Some(11.5),
            segment_option: Some(4.5),
            select_option: Some(2.0),
            ..Default::default()
        }
    );
    let mut updates = session.updates();
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            tokio::time::timeout(TIMEOUT, updates.changed())
                .await
                .unwrap()
                .unwrap();
        });
    let updated = session.refresh(Language::Ja).unwrap();
    assert_eq!(updated.blue, Some(0x112233));
    assert_eq!(updated.radii.control, Some(9.0));
    assert_eq!(updated.motion.toggle_duration_ms, Some(270));
    assert_eq!(updated.motion.popup_easing, None);
    assert_eq!(updated.font_family, None);
    assert!(!updates.has_changed().unwrap());
    assert!(session.refresh(Language::De).is_err());
    let defaults = session.refresh(Language::En).unwrap();
    assert_eq!(defaults.active_thumb, None);
    assert_eq!(defaults.radii, padnorm_plugin_api::ThemeRadii::default());
    let dropdown = session.refresh(Language::Fr).unwrap();
    assert_eq!(dropdown.radii.segment_option, None);
    assert_eq!(dropdown.radii.select_option, Some(3.0));
    stop_themes(&directory).unwrap();
    assert!(session.refresh(Language::Ja).is_err());
    registry.preferences.insert(
        selection.plugin.clone(),
        crate::plugins::preferences::Preference {
            enabled: false,
            ..Default::default()
        },
    );
    assert_eq!(registry.themes().count(), 0);
    assert!(start_theme(&registry, &selection, Language::Ja).is_err());
    registry
        .preferences
        .get_mut(&selection.plugin)
        .unwrap()
        .enabled = true;
    assert_eq!(registry.themes().count(), 1);
    let missing = crate::plugins::PluginItemRef {
        id: "missing".into(),
        ..selection.clone()
    };
    assert!(start_theme(&registry, &missing, Language::Ja).is_err());
    // 非有限值必须在写入 JSON 前拒绝，否则会被当作未提供的字段。
    for invalid in [
        "unknown=1",
        "radii={control=-1}",
        "radii={control=0 / 0}",
        "radii={control=math.huge}",
        "radii={control=1e100}",
        "motion={toggle_duration_ms=-1}",
        "motion={toggle_duration_ms=1.5}",
        "motion={toggle_duration_ms=4294967296}",
        "motion={unknown=1}",
    ] {
        std::fs::write(
            directory.join("main.lua"),
            format!("return {{theme=function() return {{{invalid}}} end}}"),
        )
        .unwrap();
        let session = start_theme(&registry, &selection, Language::Ja).unwrap();
        assert!(session.evaluate(None).is_err(), "{invalid}");
    }
    stop_themes(&directory).unwrap();
    drop(runtime);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn language_changes_reach_idle_plugin_without_restarting() {
    // 独立进程修改显示语言，避免影响并行测试中的全局文案。
    const ISOLATED: &str = "PADNORM_TEST_LANGUAGE_UPDATES";
    if std::env::var_os(ISOLATED).is_none() {
        let mut command = Command::new(std::env::current_exe().unwrap());
        let status = background(&mut command)
            .args([
                "--exact",
                "plugins::runtime::tests::language_changes_reach_idle_plugin_without_restarting",
                "--nocapture",
            ])
            .env(ISOLATED, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    crate::settings::set_language(crate::settings::Language::Fr);
    let (mut registry, directory) = fixture(
        "language-updates",
        r#"
            local context
            return {
                init = function(_, host)
                    assert(host.language == 'fr')
                    context = host
                    host.warn('initial:' .. host.language)
                    host.spawn(function()
                        while host.language ~= 'de' do host.sleep(1) end
                        host.warn('task:de')
                    end)
                end,
                language_changed = function(language, host)
                    assert(host == context and host.language == language)
                    host.sleep(1)
                    host.warn('changed:' .. language)
                end,
                reset = function() error('unexpected reset') end,
                process = function() error('unexpected input') end,
                shutdown = function() end,
            }
        "#,
    );
    Arc::make_mut(&mut registry.manifests[0]).name =
        serde_saphyr::from_str("{zh-hans: 默认名称, en: English name, fr: Nom français}").unwrap();
    Arc::make_mut(&mut registry.manifests[0]).default_language = Some("zh-hans".into());
    Arc::make_mut(&mut registry.manifests[0]).buttons[0].name =
        serde_saphyr::from_str("{zh-hans: 默认按钮, fr: Bouton français}").unwrap();
    Arc::make_mut(&mut registry.manifests[0]).sticks[0]
        .name
        .0
        .insert("zh-hans".into(), "默认摇杆".into());
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    wait(&mut runtime, |runtime| {
        runtime
            .diagnostics
            .iter()
            .any(|item| render_in(Language::Fr, &item.message).ends_with("initial:fr"))
    });
    assert!(
        runtime
            .diagnostics
            .iter()
            .any(|item| render_in(Language::Fr, &item.message) == "Nom français : initial:fr")
    );
    let worker = runtime.workers[0].as_ref().unwrap().thread.thread().id();
    crate::settings::set_language(crate::settings::Language::De);
    wait(&mut runtime, |runtime| {
        ["changed:de", "task:de"].iter().all(|message| {
            runtime
                .diagnostics
                .iter()
                .any(|item| render_in(Language::De, &item.message).ends_with(message))
        })
    });
    assert!(
        runtime
            .diagnostics
            .iter()
            .any(|item| render_in(Language::De, &item.message) == "默认名称: changed:de")
    );
    assert_eq!(
        registry.manifests[0]
            .name
            .get(Language::De.code(), "zh-hans"),
        "默认名称"
    );
    crate::settings::set_language(crate::settings::Language::Ko);
    wait(&mut runtime, |runtime| {
        runtime
            .diagnostics
            .iter()
            .any(|item| render_in(Language::Ko, &item.message) == "默认名称: changed:ko")
    });
    assert_eq!(
        registry.manifests[0].buttons[0]
            .name
            .get(Language::Ko.code(), "zh-hans"),
        "默认按钮"
    );
    assert!(
        runtime
            .diagnostics
            .iter()
            .any(|item| { render_in(Language::Ko, &item.message) == "默认名称: initial:fr" })
    );
    crate::settings::set_language(crate::settings::Language::En);
    wait(&mut runtime, |runtime| {
        runtime
            .diagnostics
            .iter()
            .any(|item| render_in(Language::En, &item.message).ends_with("changed:en"))
    });
    assert_eq!(
        runtime.workers[0].as_ref().unwrap().thread.thread().id(),
        worker
    );
    assert!(
        runtime
            .diagnostics
            .iter()
            .all(|item| item.level == DiagnosticLevel::Warning)
    );
    // 切换后的工作进程必须使用宿主语言产生自身诊断。
    runtime.workers[0]
        .as_ref()
        .unwrap()
        .channel
        .requests
        .try_send(Request::Start(
            registry.manifests[0].clone(),
            Default::default(),
            crate::settings::Language::En,
        ))
        .unwrap();
    wait(&mut runtime, |runtime| runtime.workers[0].is_none());
    assert!(runtime.diagnostics.iter().any(|item| {
        render_in(Language::En, &item.message).ends_with(
            render_in(
                Language::En,
                &padnorm_message::message::err_plugin_duplicate_start(),
            )
            .as_ref(),
        )
    }));
    drop(runtime);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reconfiguration_reuses_healthy_workers_and_revokes_disabled_outputs() {
    let script = "local n=0; return {init=function() end,reset=function() n=n+1 end,shutdown=function() end,process=function() return {buttons={action={pressed=true,value=255}},sticks={aim={position={n,0}}}} end}";
    let (mut registry, first) = fixture("managed-first", script);
    let (mut second_registry, second) = fixture("managed-second", script);
    Arc::make_mut(&mut second_registry.manifests[0]).id = registry.manifests[0].id.clone();
    Arc::make_mut(&mut second_registry.manifests[0]).guid =
        "00000000-0000-4000-8000-000000000001".into();
    registry
        .register_at((*second_registry.manifests[0]).clone(), &second)
        .unwrap();
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    runtime.input(vec![InputFrame::default(); 2]);
    wait(&mut runtime, |runtime| {
        runtime
            .outputs()
            .iter()
            .all(|output| output.buttons.contains_key("action"))
    });
    let survivor = runtime.workers[1].as_ref().unwrap().thread.thread().id();
    assert_eq!(runtime.phases().len(), 2);
    assert_eq!(
        runtime
            .take_started()
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>(),
        registry
            .manifests
            .iter()
            .map(|item| item.guid.clone())
            .collect()
    );
    let original_generation = runtime.workers[1].as_ref().unwrap().context;
    registry
        .preferences
        .entry("019b6bae-8fc4-49c9-aef2-2e392d022e7e".into())
        .or_default()
        .enabled = false;
    runtime.configure(&registry);
    assert!(runtime.poll(Some(Runtime::REPORT_IDLE_INTERVAL)));
    assert_eq!(runtime.outputs()[0], OutputFrame::default());
    assert_eq!(
        runtime.workers[1].as_ref().unwrap().thread.thread().id(),
        survivor
    );
    assert!(runtime.needs_input());
    runtime.input(vec![InputFrame::default(); 2]);
    wait(&mut runtime, |runtime| {
        runtime.workers[1].as_ref().unwrap().pending.is_empty()
    });
    assert!(!runtime.needs_input());
    assert_eq!(
        runtime.workers[1].as_ref().unwrap().context,
        original_generation
    );
    assert_eq!(runtime.outputs()[1].sticks["aim"].position[0], 1.0);
    registry
        .preferences
        .entry("019b6bae-8fc4-49c9-aef2-2e392d022e7e".into())
        .or_default()
        .enabled = true;
    runtime.configure(&registry);
    assert!(runtime.workers[0].is_some());
    assert_eq!(
        runtime.workers[1].as_ref().unwrap().thread.thread().id(),
        survivor
    );
    runtime.input(vec![InputFrame::default(); 2]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0].buttons.contains_key("action")
    });
    // 仅更新时间不推进代次、不重启，已就绪状态保持。
    let generation = runtime.workers[1].as_ref().unwrap().context;
    registry
        .preferences
        .entry("00000000-0000-4000-8000-000000000001".into())
        .or_default()
        .last_used = 1;
    runtime.configure(&registry);
    assert_eq!(runtime.workers[1].as_ref().unwrap().context, generation);
    // 全局配置值变化只重新 Init，所属插件工作进程和线程保持不变。
    let previous = runtime.workers[0].as_ref().unwrap().thread.thread().id();
    registry.configurations.insert(
        registry.manifests[0].guid.clone(),
        serde_saphyr::from_str(
            "fields: [{id: enabled, name: {en: 启用}, type: toggle, value: true}]\n",
        )
        .unwrap(),
    );
    runtime.configure(&registry);
    assert_eq!(
        runtime.workers[0].as_ref().unwrap().thread.thread().id(),
        previous
    );
    runtime.input(vec![InputFrame::default(); 2]);
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().is_some_and(Worker::ready)
    });
    assert_eq!(
        runtime.workers[1].as_ref().unwrap().thread.thread().id(),
        survivor
    );
    let waiting = runtime.stop_directory(&first);
    assert!(runtime.take_detached().eq([0]));
    assert!(!waiting.is_empty());
    assert_eq!(runtime.outputs()[0], OutputFrame::default());
    assert_eq!(
        runtime.workers[1].as_ref().unwrap().thread.thread().id(),
        survivor
    );
    for worker in waiting {
        worker.join().unwrap();
    }
    std::fs::write(first.join("main.lua"), "return {init=function() error('same-id failure') end,reset=function() end,process=function() return {} end,shutdown=function() end}").unwrap();
    Arc::make_mut(&mut registry.manifests[0])
        .name
        .0
        .insert("en".into(), "初始化失败的同ID插件".into());
    runtime.configure(&registry);
    wait(&mut runtime, |runtime| runtime.workers[0].is_none());
    assert_eq!(
        runtime.workers[1].as_ref().unwrap().thread.thread().id(),
        survivor
    );
    assert!(matches!(
        runtime.phases()[&registry.manifests[0].guid],
        PluginPhase::Failed
    ));
    assert_eq!(
        runtime.phases()[&registry.manifests[1].guid],
        PluginPhase::Running
    );
    assert!(runtime.diagnostics.iter().any(|item| {
        item.plugin.as_ref() == Some(&registry.manifests[0].guid)
            && item.level == DiagnosticLevel::Error
            && diagnostic_text(&item.message).contains("same-id failure")
    }));
    runtime.configure(&registry);
    assert!(runtime.workers[0].is_none());
    // 同目录重装仅修正脚本，清单内容和 GUID 完全一致，也必须撤销原实例的失败状态。
    std::fs::write(first.join("main.lua"), script).unwrap();
    let previous = registry.clone();
    registry.manifests[0] = Arc::new((*registry.manifests[0]).clone());
    assert!(!registry.retains_session(&previous, &registry.manifests[0].guid));
    assert!(registry.retains_session(&previous, &registry.manifests[1].guid));
    runtime.configure(&registry);
    assert!(runtime.diagnostics.is_empty());
    runtime.input(vec![InputFrame::default(); 2]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0].buttons.contains_key("action")
    });
    assert_eq!(
        runtime.workers[1].as_ref().unwrap().thread.thread().id(),
        survivor
    );
    drop(runtime);
    std::fs::remove_dir_all(first).unwrap();
    std::fs::remove_dir_all(second).unwrap();
}

#[test]
fn static_config_changes_reinit_in_place_and_unchanged_snapshot_stays() {
    let script = r#"
        local n = 0
        return {
            init = function() n = n + 1 end,
            reset = function() end,
            process = function() return { sticks = { aim = { position = { n, 0 } } } } end,
            shutdown = function() end,
        }
    "#;
    let (mut registry, directory) = fixture("static-reinit", script);
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    runtime.input(vec![InputFrame::default()]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .sticks
            .get("aim")
            .is_some_and(|stick| stick.position[0] == 1.0)
    });
    let thread = runtime.workers[0].as_ref().unwrap().thread.thread().id();
    registry.configurations.insert(
        registry.manifests[0].guid.clone(),
        ConfigForm {
            fields: vec![ConfigField {
                id: "enabled".into(),
                name: Default::default(),
                description: Default::default(),
                scope: ConfigScope::Global,
                control: ConfigControl::Toggle { value: true },
            }],
        },
    );
    runtime.configure(&registry);
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().is_some_and(Worker::ready)
    });
    runtime.input(vec![InputFrame::default()]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .sticks
            .get("aim")
            .is_some_and(|stick| stick.position[0] == 2.0)
    });
    assert_eq!(
        runtime.workers[0].as_ref().unwrap().thread.thread().id(),
        thread
    );
    runtime.configure(&registry);
    runtime.input(vec![InputFrame::default()]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .sticks
            .get("aim")
            .is_some_and(|stick| stick.position[0] == 2.0)
    });
    for _ in 0..8 {
        runtime.poll(None);
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(runtime.outputs()[0].sticks["aim"].position[0], 2.0);
    drop(runtime);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn continuous_input_accepts_slow_plugin_results() {
    let script = r#"
        local n = 0
        return {
            init = function() end,
            reset = function() end,
            process = function()
                padnorm_test_block(3)
                n = n + 1
                return { sticks = { aim = { position = { n, 0 } } } }
            end,
            shutdown = function() end,
        }
    "#;
    let (registry, directory) = fixture("slow-stream", script);
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().is_some_and(Worker::ready)
    });
    let mut seen = false;
    for _ in 0..120 {
        runtime.input(vec![InputFrame::default()]);
        runtime.poll(Some(Runtime::REPORT_IDLE_INTERVAL));
        seen |= runtime.outputs()[0].sticks.contains_key("aim");
        thread::sleep(Duration::from_millis(1));
    }
    assert!(seen, "持续输入期间必须收到慢插件的结果");
    assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
    drop(runtime);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reinit_one_plugin_does_not_reset_another() {
    let script = r#"
        local init, reset = 0, 0
        return {
            init = function(_, host) init = init + 1; host.warn('init-call') end,
            reset = function(_, host) reset = reset + 1; host.warn('reset-call') end,
            process = function() return { sticks = { aim = { position = { init * 10 + reset, 0 } } } } end,
            shutdown = function() end,
        }
    "#;
    let (mut registry, first) = fixture("isolate-first", script);
    let (second_registry, second) = fixture("isolate-second", script);
    let mut manifest = (*second_registry.manifests[0]).clone();
    manifest.id = "isolate-second".into();
    manifest.guid = "00000000-0000-4000-8000-000000000002".into();
    registry.register_at(manifest, &second).unwrap();
    let frames = |first: &str, second: &str| {
        let mut frames = vec![PluginInput::default(); 2];
        for (frame, source) in frames.iter_mut().zip([first, second]) {
            frame.sources.insert("aim".into(), source.into());
        }
        frames
    };
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    runtime.submit_input(frames("left_stick", "left_stick"), true);
    wait(&mut runtime, |runtime| {
        runtime.outputs().iter().all(|output| {
            output
                .sticks
                .get("aim")
                .is_some_and(|stick| stick.position[0] == 11.0)
        })
    });
    let inits = runtime
        .diagnostics
        .iter()
        .filter(|item| diagnostic_text(&item.message).contains("init-call"))
        .count();
    let resets = runtime
        .diagnostics
        .iter()
        .filter(|item| diagnostic_text(&item.message).contains("reset-call"))
        .count();
    registry.configurations.insert(
        registry.manifests[0].guid.clone(),
        ConfigForm {
            fields: vec![ConfigField {
                id: "enabled".into(),
                name: Default::default(),
                description: Default::default(),
                scope: ConfigScope::Global,
                control: ConfigControl::Toggle { value: true },
            }],
        },
    );
    runtime.configure(&registry);
    wait(&mut runtime, |runtime| {
        runtime
            .diagnostics
            .iter()
            .filter(|item| diagnostic_text(&item.message).contains("init-call"))
            .count()
            > inits
    });
    assert_eq!(
        runtime
            .diagnostics
            .iter()
            .filter(|item| diagnostic_text(&item.message).contains("reset-call"))
            .count(),
        resets,
        "重新 Init 本身不得触发 Reset"
    );
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().is_some_and(Worker::ready)
    });
    runtime.submit_input(frames("left_stick", "left_stick"), true);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .sticks
            .get("aim")
            .is_some_and(|stick| stick.position[0] == 22.0)
            && runtime.outputs()[1]
                .sticks
                .get("aim")
                .is_some_and(|stick| stick.position[0] == 11.0)
    });
    assert_eq!(runtime.outputs()[1].sticks["aim"].position[0], 11.0);
    assert_eq!(
        runtime
            .diagnostics
            .iter()
            .filter(|item| diagnostic_text(&item.message).contains("reset-call"))
            .count(),
        resets + 1,
        "首次实际输入只应建立一次会话基线"
    );
    runtime.submit_input(frames("right_stick", "left_stick"), true);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .sticks
            .get("aim")
            .is_some_and(|stick| stick.position[0] == 23.0)
            && runtime.outputs()[1]
                .sticks
                .get("aim")
                .is_some_and(|stick| stick.position[0] == 11.0)
    });
    assert_eq!(
        runtime
            .diagnostics
            .iter()
            .filter(|item| diagnostic_text(&item.message).contains("reset-call"))
            .count(),
        resets + 2,
        "仅来源变化的插件应被 Reset"
    );
    drop(runtime);
    std::fs::remove_dir_all(first).unwrap();
    std::fs::remove_dir_all(second).unwrap();
}

#[test]
fn curve_changes_update_without_reinit_or_reset() {
    let script = r#"
        local curve
        return {
            init = function(_, host) curve = host.curves.aim; host.warn('init-call') end,
            reset = function(input, host)
                assert(next(input.bindings) == nil)
                host.warn('reset-call')
            end,
            process = function(input)
                assert(next(input.bindings) == nil)
                return { sticks = { aim = { position = { curve(0.25), 0 } } } }
            end,
            shutdown = function() end,
        }
    "#;
    let (registry, directory) = fixture("curve-update", script);
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    let mut input = PluginInput::default();
    input
        .frame
        .controls
        .sticks
        .insert("aim".into(), Default::default());
    let deadzone = crate::mapping::StickConfig {
        inner_deadzone: 50.0,
        ..Default::default()
    };
    input.curves.insert(
        "aim".into(),
        crate::mapping::gamepad::AxisConfig::Stick(deadzone).into(),
    );
    runtime.submit_input(vec![input.clone()], true);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .sticks
            .get("aim")
            .is_some_and(|stick| stick.position[0] == 0.0)
    });
    let inits = runtime
        .diagnostics
        .iter()
        .filter(|item| diagnostic_text(&item.message).contains("init-call"))
        .count();
    let resets = runtime
        .diagnostics
        .iter()
        .filter(|item| diagnostic_text(&item.message).contains("reset-call"))
        .count();
    input.curves.insert(
        "aim".into(),
        crate::mapping::gamepad::AxisConfig::Stick(Default::default()).into(),
    );
    runtime.submit_input(vec![input], true);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .sticks
            .get("aim")
            .is_some_and(|stick| stick.position[0] == 0.25)
    });
    assert_eq!(
        runtime
            .diagnostics
            .iter()
            .filter(|item| diagnostic_text(&item.message).contains("init-call"))
            .count(),
        inits
    );
    assert_eq!(
        runtime
            .diagnostics
            .iter()
            .filter(|item| diagnostic_text(&item.message).contains("reset-call"))
            .count(),
        resets
    );
    drop(runtime);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn invalidating_axes_clears_cached_contributions_without_reset() {
    let script = r#"
        return {
            init = function() end,
            reset = function(_, host) host.warn('reset-call') end,
            process = function() return { sticks = { aim = { position = { 0.5, 0 } } } } end,
            shutdown = function() end,
        }
    "#;
    let (registry, directory) = fixture("invalidate-axes", script);
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    runtime.input(vec![InputFrame::default()]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .sticks
            .get("aim")
            .is_some_and(|stick| stick.position[0] == 0.5)
    });
    let thread = runtime.workers[0].as_ref().unwrap().thread.thread().id();
    let last_sent = runtime.workers[0].as_ref().unwrap().last_sent;
    let context = runtime.workers[0].as_ref().unwrap().context;
    let resets = runtime
        .diagnostics
        .iter()
        .filter(|item| diagnostic_text(&item.message).contains("reset-call"))
        .count();
    runtime.invalidate_outputs(&std::collections::BTreeSet::from([0]));
    assert_eq!(runtime.workers[0].as_ref().unwrap().last_sent, last_sent);
    assert_ne!(runtime.workers[0].as_ref().unwrap().context, context);
    assert!(runtime.outputs()[0].sticks.is_empty());
    runtime.input(vec![InputFrame::default()]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .sticks
            .get("aim")
            .is_some_and(|stick| stick.position[0] == 0.5)
    });
    assert_eq!(
        runtime.workers[0].as_ref().unwrap().thread.thread().id(),
        thread
    );
    assert_eq!(
        runtime
            .diagnostics
            .iter()
            .filter(|item| diagnostic_text(&item.message).contains("reset-call"))
            .count(),
        resets
    );
    assert!(
        runtime
            .diagnostics
            .iter()
            .all(|item| diagnostic_text(&item.message).contains("reset-call"))
    );
    drop(runtime);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn sdk_example_scales_the_bound_stick_with_declared_defaults() {
    use std::path::Path;

    use crate::plugins::manifest::read_configuration;
    use crate::settings::profile::Layer;

    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/plugins/example");
    let manifest: Manifest =
        serde_saphyr::from_str(&fs_kit::read_text(&directory.join("manifest.yaml")).unwrap())
            .unwrap();
    let mut registry = Registry::default();
    registry.register_at(manifest, &directory).unwrap();
    let manifest = &registry.manifests()[0];
    for file in ["main.lua", manifest.config_file.as_deref().unwrap()] {
        assert!(
            manifest.files.iter().any(|name| name == file),
            "清单缺少 {file}"
        );
    }
    for file in &manifest.files {
        assert!(directory.join(file).is_file(), "SDK 缺少 {file}");
    }
    let configuration = read_configuration(&directory, manifest).unwrap();
    registry
        .configurations
        .insert(manifest.guid.clone(), configuration);

    let target = registry.stick_targets()[0].key();
    let mut input = InputFrame::default();
    input.controls.sticks.insert(
        target.id.clone(),
        StickInput {
            position: [0.5, -1.0],
        },
    );
    input.bindings.insert(
        target.id.clone(),
        Arc::new(ActiveBinding {
            source: "left_stick".into(),
            config: Layer::default().binding_values("left_stick", target, &registry),
        }),
    );
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    runtime.input(vec![input]);
    wait(&mut runtime, |runtime| {
        !runtime.outputs()[0].sticks.is_empty()
    });
    assert_eq!(
        runtime.outputs()[0].sticks[&target.id],
        StickContribution {
            position: [0.25, -0.5],
            mix: padnorm_plugin_api::StickMix::Replace,
        }
    );
}

#[test]
fn process_receives_binding_source_config_and_curve() {
    let script = r#"
        local curve
        return {
            init = function(manifest, host)
                assert(type(host.config) == "table")
                curve = host.curves.aim
            end,
            reset = function(baseline, host, reason) end,
            process = function(input, now)
                assert(type(input.bindings.aim.config) == "table")
                assert(input.bindings.aim.source == "left_stick")
                assert(math.abs(curve(0.5) - 0.5) < 1e-12)
                return { sticks = { aim = { position = { 0, 0 } } } }
            end,
            shutdown = function() end,
        }
    "#;
    let (registry, directory) = fixture("binding-fields", script);
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    let mut input = PluginInput::default();
    input
        .frame
        .controls
        .sticks
        .insert("aim".into(), Default::default());
    input.frame.bindings.insert(
        "aim".into(),
        Arc::new(ActiveBinding {
            source: "left_stick".into(),
            config: Default::default(),
        }),
    );
    input.curves.insert(
        "aim".into(),
        crate::mapping::gamepad::AxisConfig::Stick(crate::mapping::StickConfig::default()).into(),
    );
    runtime.submit_input(vec![input], true);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0].sticks.contains_key("aim")
    });
    assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
    drop(runtime);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn duplicate_source_keeps_running_owner_but_cold_start_rejects_both() {
    let script = "return {init=function() end,reset=function() end,shutdown=function() end,process=function() return {buttons={action={pressed=true,value=255}}} end}";
    for (original_source, new_source) in [("offline", "online"), ("online", "offline")] {
        let (fixture, root) = fixture("duplicate-source", script);
        let library = root.join("plugins");
        let original = library.join(original_source).join("original");
        std::fs::create_dir_all(&original).unwrap();
        let manifest = serde_saphyr::to_string(&fixture.manifests[0]).unwrap();
        std::fs::write(original.join("manifest.yaml"), &manifest).unwrap();
        std::fs::copy(root.join("main.lua"), original.join("main.lua")).unwrap();
        let mut registry = Registry::load(&library).unwrap();
        let phases = Default::default();
        let entry = &registry.entries()[0];
        let guid = entry.manifest.as_ref().unwrap().guid.clone();
        assert_eq!(
            registry.plugin_phase(entry, &phases),
            Some(PluginPhase::WaitingForGamepad)
        );
        registry
            .preferences
            .entry(guid.clone())
            .or_default()
            .enabled = false;
        assert_eq!(
            registry.plugin_phase(&registry.entries()[0], &phases),
            Some(PluginPhase::Disabled)
        );
        registry.preferences.remove(&guid);
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        runtime.input(vec![InputFrame::default()]);
        wait(&mut runtime, |runtime| {
            runtime.outputs()[0].buttons.contains_key("action")
        });
        let owner = runtime.workers[0].as_ref().unwrap().thread.thread().id();
        let duplicate = library.join(new_source).join("new");
        std::fs::create_dir_all(&duplicate).unwrap();
        std::fs::write(duplicate.join("manifest.yaml"), &manifest).unwrap();
        std::fs::copy(root.join("main.lua"), duplicate.join("main.lua")).unwrap();
        let refreshed = registry.reload(&library, None).unwrap();
        assert_eq!(refreshed.manifests().len(), 1);
        assert_eq!(refreshed.directories[0], original);
        assert!(
            !refreshed
                .entries()
                .iter()
                .find(|entry| entry.directory == duplicate)
                .unwrap()
                .is_registered()
        );
        runtime.configure(&refreshed);
        for entry in refreshed.entries() {
            assert_eq!(
                refreshed.plugin_phase(entry, runtime.phases()),
                (entry.directory == original).then_some(PluginPhase::Running)
            );
        }
        assert_eq!(
            runtime.workers[0].as_ref().unwrap().thread.thread().id(),
            owner
        );
        assert!(runtime.outputs()[0].buttons["action"].pressed);
        let cold_start = Registry::load(&library).unwrap();
        assert!(cold_start.manifests().is_empty());
        assert!(
            cold_start
                .entries()
                .iter()
                .all(|entry| !entry.is_registered())
        );
        assert!(
            Runtime::new(&cold_start, Wake::new().unwrap())
                .workers
                .is_empty()
        );
        drop(runtime);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn reconfiguration_carries_outputs_to_shifted_plugin_indices() {
    let script = "return {init=function() end,reset=function() end,shutdown=function() end,process=function() return {buttons={action={pressed=true,value=255}}} end}";
    let (registry, directory) = fixture("shift-outputs", script);
    let (mut inserted, inserted_directory) = fixture("shift-inserted", script);
    Arc::make_mut(&mut inserted.manifests[0]).guid = "00000000-0000-4000-8000-000000000001".into();
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    runtime.input(vec![InputFrame::default()]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0].buttons.contains_key("action")
    });
    let survivor = runtime.workers[0].as_ref().unwrap().thread.thread().id();
    // 新插件排在前面，使既有插件索引后移；输出必须随 GUID 迁移而不是留在旧索引。
    let mut next = Registry::default();
    next.register_at((*inserted.manifests[0]).clone(), &inserted_directory)
        .unwrap();
    next.register_at((*registry.manifests[0]).clone(), &directory)
        .unwrap();
    next.manifests[1] = registry.manifests[0].clone();
    runtime.configure(&next);
    assert_eq!(runtime.outputs()[0], OutputFrame::default());
    assert!(runtime.outputs()[1].buttons["action"].pressed);
    assert_eq!(
        runtime.workers[1].as_ref().unwrap().thread.thread().id(),
        survivor
    );
    wait(&mut runtime, |runtime| {
        runtime
            .outputs()
            .iter()
            .all(|output| output.buttons.contains_key("action"))
    });
    drop(runtime);
    std::fs::remove_dir_all(directory).unwrap();
    std::fs::remove_dir_all(inserted_directory).unwrap();
}

pub(super) fn configure_worker(
    command: &mut Command,
    directory: &std::path::Path,
    endpoint: &std::ffi::OsStr,
) {
    command
        .args([
            "--exact",
            "plugins::runtime::tests::worker_entry",
            "--nocapture",
        ])
        .env("PADNORM_TEST_PLUGIN_DIRECTORY", directory)
        .env("PADNORM_TEST_PLUGIN_ENDPOINT", endpoint);
}

#[test]
fn worker_entry() {
    let (Some(directory), Some(endpoint)) = (
        std::env::var_os("PADNORM_TEST_PLUGIN_DIRECTORY"),
        std::env::var_os("PADNORM_TEST_PLUGIN_ENDPOINT"),
    ) else {
        return;
    };
    let output = Output::new(|event| {
        if let Event::Diagnostic { language, text } = event {
            padnorm_platform::notification::diagnostic(render_in(
                language.unwrap_or(Language::ZhHans),
                &text,
            ));
        }
    });
    crate::plugins::worker::run(std::path::Path::new(&directory), &endpoint, &output).unwrap();
}

#[test]
fn plugin_reads_active_bindings_in_process_and_reset() {
    use padnorm_plugin_api::Button;
    use padnorm_plugin_api::ConfigValue;
    let (mut registry, directory) = fixture(
        "binding-config-shape",
        r#"
        local activation
        local function verify(input)
            assert(input.raw.buttons.south.config == nil)
            assert(input.controls.buttons.action.config == nil)
            local action = input.bindings.action
            local aim = input.bindings.aim
            local trigger = input.bindings.trigger
            assert(action.config.enabled == true and action.source == 'button_south')
            assert(aim.source == 'right_stick' and aim.config.unbound == nil)
            assert(input.raw.buttons[activation.button].pressed)
            assert(input.raw.buttons[aim.config.activation.button].value == 255)
            if input.controls.triggers.trigger.pressed then
                assert(trigger.config.strength == 50 and trigger.source == 'left_trigger')
            else
                assert(trigger == nil)
            end
        end
        return {
            init = function(manifest, host)
                assert(manifest.config_file == 'config.yaml' and manifest.files == nil)
                assert(host.config.enabled == true and host.config.gain == nil)
                assert(host.config.threshold == 25.5)
                assert(type(host.config.selected) == 'table' and host.config.selected.button == 'south')
                activation = host.config.activation
                assert(host.config.unbound == nil)
            end,
            reset = verify,
            process = function(input)
                verify(input)
                local y = input.controls.sticks.aim.position[2]
                local value = input.controls.triggers.trigger.value
                local trigger = input.bindings.trigger
                return {
                    buttons = { action = input.controls.buttons.action },
                    sticks = { aim = { position = { input.bindings.aim.config.gain / 100, y } } },
                    triggers = trigger and {
                        trigger = { pressed = true, value = value,
                            delta = value * (trigger.config.strength / 100 - 1) },
                    } or {},
                }
            end,
            shutdown = function() end,
        }
    "#,
    );
    Arc::make_mut(&mut registry.manifests[0]).config_file = Some("config.yaml".into());
    registry.configurations.insert(
        registry.manifests[0].guid.clone(),
        serde_saphyr::from_str(
            r#"
fields:
  - {id: enabled, name: {en: Enabled}, type: toggle, value: true}
  - {id: threshold, name: {en: Threshold}, type: slider, min: 0, max: 100, step: 1, value: 25.5}
  - {id: selected, name: {en: Selected}, type: button, value: {button: south}}
  - {id: activation, name: {en: Activation}, type: button, value: {button: touchpad_first_whole_touch}}
  - {id: unbound, name: {en: Unbound}, type: button, value: null}
"#,
        )
        .unwrap(),
    );

    let mut input = InputFrame::default();
    let pressed = ButtonState {
        pressed: true,
        value: 200,
    };
    let raw = Arc::make_mut(&mut input.raw);
    raw.buttons.insert(Button::South, ButtonState::default());
    for button in [
        Button::TouchpadFirstWholeTouch,
        Button::TouchpadSecondRightPress,
    ] {
        raw.buttons.insert(
            button,
            ButtonState {
                pressed: true,
                value: 255,
            },
        );
    }
    input.controls.buttons.insert("action".into(), pressed);
    input.controls.sticks.insert(
        "aim".into(),
        StickInput {
            position: [0.3, 0.2],
        },
    );
    input.controls.triggers.insert("trigger".into(), pressed);
    input.bindings.extend([
        (
            "action".into(),
            Arc::new(ActiveBinding {
                source: "button_south".into(),
                config: [("enabled".into(), ConfigValue::Toggle(true))].into(),
            }),
        ),
        (
            "aim".into(),
            Arc::new(ActiveBinding {
                source: "right_stick".into(),
                config: [
                    ("gain".into(), ConfigValue::Slider(50.0)),
                    ("unbound".into(), ConfigValue::Button(None)),
                    (
                        "activation".into(),
                        serde_saphyr::from_str("{button: touchpad_second_right_press}").unwrap(),
                    ),
                ]
                .into(),
            }),
        ),
        (
            "trigger".into(),
            Arc::new(ActiveBinding {
                source: "left_trigger".into(),
                config: [("strength".into(), ConfigValue::Slider(50.0))].into(),
            }),
        ),
    ]);

    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    runtime.input(vec![input.clone()]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0].triggers.contains_key("trigger")
    });
    let output = &runtime.outputs()[0];
    assert_eq!(output.buttons["action"], pressed);
    assert_eq!(output.sticks["aim"].position, [0.5, 0.2]);
    assert_eq!(output.triggers["trigger"].delta, -100.0);

    input
        .controls
        .triggers
        .insert("trigger".into(), ButtonState::default());
    input.bindings.remove("trigger");
    Arc::make_mut(input.bindings.get_mut("aim").unwrap())
        .config
        .insert("gain".into(), ConfigValue::Slider(75.0));
    runtime.input(vec![input]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .sticks
            .get("aim")
            .is_some_and(|stick| stick.position[0] == 0.75)
    });
    assert!(runtime.outputs()[0].triggers.is_empty());
    assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
    drop(runtime);
    std::fs::remove_file(directory.join("main.lua")).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn worker_owner_entry() {
    let Some(directory) = std::env::var_os("PADNORM_TEST_WORKER_OWNER_DIRECTORY") else {
        return;
    };
    let directory = std::path::PathBuf::from(directory);
    let mut registry = Registry::default();
    registry
        .register_at(
            serde_saphyr::from_str(
                &std::fs::read_to_string(directory.join("manifest.yaml")).unwrap(),
            )
            .unwrap(),
            &directory,
        )
        .unwrap();
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    runtime.input(vec![InputFrame::default()]);
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().is_some_and(Worker::ready)
    });
    std::fs::write(directory.join("owner-ready"), "ready").unwrap();
    loop {
        runtime.poll(Some(Runtime::REPORT_IDLE_INTERVAL));
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn parent_termination_reaps_worker() {
    let (registry, directory) = fixture(
        "worker-owner",
        r#"
            return {
                init = function(_, host)
                    local file = assert(io.open(host.directory .. '/worker-pid', 'w'))
                    file:write(tostring(padnorm_test_pid)); file:close()
                end,
                reset = function() end,
                process = function() return {} end,
                shutdown = function() end,
            }
        "#,
    );
    std::fs::write(
        directory.join("manifest.yaml"),
        serde_saphyr::to_string(&registry.manifests[0]).unwrap(),
    )
    .unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    let owner = background(&mut command)
        .args([
            "--exact",
            "plugins::runtime::tests::worker_owner_entry",
            "--nocapture",
        ])
        .env("PADNORM_TEST_WORKER_OWNER_DIRECTORY", &directory)
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    struct Owner(std::process::Child);
    impl Drop for Owner {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut owner = Owner(owner);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !directory.join("owner-ready").exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(directory.join("owner-ready").exists());
    let pid = std::fs::read_to_string(directory.join("worker-pid"))
        .unwrap()
        .parse::<u32>()
        .unwrap();
    let worker = ProcessExit::observe(pid).unwrap();
    assert!(!worker.wait(Duration::ZERO).unwrap());
    owner.0.kill().unwrap();
    owner.0.wait().unwrap();
    assert!(worker.wait(Duration::from_secs(1)).unwrap());
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn background_native_hang_and_script_errors_revoke_cached_outputs() {
    let (registry, directory) = fixture(
        "native-hang",
        r#"
            return {
                init = function(_, host)
                    local f = assert(io.open(host.directory .. '/pid', 'w'))
                    f:write(tostring(padnorm_test_pid)); f:close()
                end,
                reset = function(_, host) host.spawn(function() host.sleep(20); padnorm_test_block(10000) end) end,
                process = function() return { buttons = { action = { pressed = true, value = 255 } } } end,
                shutdown = function() end,
            }
        "#,
    );
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    runtime.input(vec![InputFrame::default()]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .buttons
            .get("action")
            .is_some_and(|button| button.pressed)
    });
    let pid = std::fs::read_to_string(directory.join("pid"))
        .unwrap()
        .parse::<u32>()
        .unwrap();
    let process = ProcessExit::observe(pid).unwrap();
    wait(&mut runtime, |runtime| runtime.workers[0].is_none());
    assert!(process.wait(Duration::from_secs(1)).unwrap());
    assert!(runtime.take_detached().eq([0]));
    assert!(runtime.take_detached().next().is_none());
    runtime.configure(&registry);
    assert!(runtime.take_detached().eq([0]));
    assert_eq!(runtime.outputs()[0], OutputFrame::default());
    assert!(
        runtime
            .diagnostics
            .iter()
            .any(|error| diagnostic_text(&error.message).contains("执行超时"))
    );
    drop(runtime);
    thread::sleep(Duration::from_millis(250));
    for script in [
        "return {init=function() error('init failure') end, reset=function() end, process=function() return {} end, shutdown=function() end}",
        "return {init=function() end, reset=function() end, process=function() return {sticks={aim={position='invalid'}}} end, shutdown=function() end}",
        "return {init=function() end, reset=function(_,h) h.spawn(function() h.sleep(10); error('task failure') end) end, process=function() return {} end, shutdown=function() end}",
    ] {
        std::fs::write(directory.join("main.lua"), script).unwrap();
        let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
        runtime.input(vec![InputFrame::default()]);
        wait(&mut runtime, |runtime| runtime.workers[0].is_none());
        assert!(!runtime.diagnostics.is_empty());
        assert_eq!(runtime.outputs()[0], OutputFrame::default());
        drop(runtime);
        thread::sleep(Duration::from_millis(250));
    }
    std::fs::remove_dir_all(directory).unwrap();
}

fn fixture(name: &str, script: &str) -> (Registry, std::path::PathBuf) {
    let directory =
        std::env::temp_dir().join(format!("padnorm-process-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("main.lua"), script).unwrap();
    let mut registry = Registry::default();
    registry
        .register_at(
            Manifest {
                id: name.into(),
                guid: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
                name: padnorm_plugin_api::LocalizedText([("en".into(), name.into())].into()),
                version: String::new(),
                author: String::new(),
                license: String::new(),
                description: Default::default(),
                default_language: None,
                files: Vec::new(),
                logo: None,
                config_file: None,
                buttons: vec![ControlDeclaration {
                    id: "action".into(),
                    name: padnorm_plugin_api::LocalizedText([("en".into(), "按钮".into())].into()),
                    icon: None,
                }],
                sticks: vec![ControlDeclaration {
                    id: "aim".into(),
                    name: padnorm_plugin_api::LocalizedText([("en".into(), "摇杆".into())].into()),
                    icon: None,
                }],
                triggers: vec![],
                themes: vec![],
            },
            &directory,
        )
        .unwrap();
    (registry, directory)
}

#[test]
fn slow_initialization_uses_latest_input_without_filling_queues() {
    let (registry, directory) = fixture(
        "slow-init",
        r#"
            local baseline, calls = 0, 0
            return {
                init = function(_, host)
                    local f = assert(io.open(host.directory .. '/loading', 'w'))
                    f:close()
                    padnorm_test_block(2500)
                end,
                reset = function(input, _, reason)
                    assert(reason == 'session')
                    baseline = input.controls.sticks.aim.position[1]
                end,
                process = function(input)
                    calls = calls + 1
                    return {
                        buttons = {action = input.controls.buttons.action},
                        sticks = {aim = {position = {baseline, calls}}},
                    }
                end,
                shutdown = function() end,
            }
            "#,
    );
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    wait(&mut runtime, |_| directory.join("loading").exists());
    for index in 0..2048 {
        let mut input = InputFrame::default();
        input.controls.buttons.insert(
            "action".into(),
            ButtonState {
                pressed: index % 2 == 0,
                value: if index % 2 == 0 { 255 } else { 0 },
            },
        );
        input.controls.sticks.insert(
            "aim".into(),
            StickInput {
                position: [index as f64 / 2048.0, 0.0],
            },
        );
        if index == 1024 {
            runtime.invalidate_outputs(&[0].into());
        }
        runtime.input(vec![input]);
        runtime.poll(Some(Runtime::REPORT_IDLE_INTERVAL));
        assert!(runtime.workers[0].is_some(), "{:?}", runtime.diagnostics);
    }
    let worker = runtime.workers[0].as_ref().unwrap();
    assert!(!worker.ready());
    assert!(worker.pending.is_empty());
    assert!(worker.last_sent.is_none());
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0].sticks.contains_key("aim")
    });
    let output = &runtime.outputs()[0];
    assert_eq!(output.sticks["aim"].position, [2047.0 / 2048.0, 1.0]);
    assert!(!output.buttons["action"].pressed);
    assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
    drop(runtime);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn warnings_keep_plugin_output_and_initialization_errors_reject_it() {
    let (registry, directory) = fixture(
        "diagnostics",
        r#"
            return {
                init=function(_, host)
                    for i = 1, 512 do host.warn('init warning') end
                end,
                reset=function(_, host)
                    host.spawn(function() host.sleep(10); host.warn('async warning') end)
                end,
                process=function() return {sticks={aim={position={0.5, 0.0}}}} end,
                shutdown=function() end,
            }
        "#,
    );
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    runtime.input(vec![InputFrame::default()]);
    wait(&mut runtime, |runtime| {
        runtime.diagnostics.len() >= 2 && runtime.outputs()[0].sticks.contains_key("aim")
    });
    assert!(
        runtime
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.level == DiagnosticLevel::Warning
                && diagnostic.plugin.as_deref() == Some("019b6bae-8fc4-49c9-aef2-2e392d022e7e"))
    );
    assert_eq!(runtime.outputs()[0].sticks["aim"].position, [0.5, 0.0]);
    assert!(runtime.workers[0].is_some());
    drop(runtime);
    std::fs::write(directory.join("main.lua"), "return {init=function(_, host) host.error('init rejected') end, reset=function() end, process=function() return {} end, shutdown=function() end}").unwrap();
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    runtime.input(vec![InputFrame::default()]);
    wait(&mut runtime, |runtime| runtime.workers[0].is_none());
    assert!(
        runtime
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.level == DiagnosticLevel::Error
                && diagnostic.plugin.as_deref() == Some("019b6bae-8fc4-49c9-aef2-2e392d022e7e")
                && diagnostic_text(&diagnostic.message).contains("init rejected"))
    );
    assert_eq!(runtime.outputs()[0], OutputFrame::default());
    drop(runtime);
    std::fs::remove_dir_all(directory).unwrap();
}

fn wait(runtime: &mut Runtime, condition: impl Fn(&Runtime) -> bool) {
    wait_with_repeats(runtime, Some(Runtime::REPORT_IDLE_INTERVAL), condition);
}

fn wait_with_repeats(
    runtime: &mut Runtime,
    repeat_interval: Option<Duration>,
    condition: impl Fn(&Runtime) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        runtime.wake.clear();
        runtime.poll(repeat_interval);
        if condition(runtime) {
            return;
        }
        thread::sleep(Duration::from_millis(2));
    }
    panic!("插件测试等待超时：{:?}", runtime.diagnostics);
}

#[test]
fn event_input_advances_a_lua_pulse_with_an_unchanged_stick() {
    let (registry, directory) = fixture(
        "event-input-pulse",
        r#"
            local pulse = false
            return {
                init = function() end,
                reset = function() pulse = false end,
                process = function(input)
                    assert(input.controls.sticks.aim.position[1] == 0.125)
                    pulse = not pulse
                    return {sticks = {aim = {position = {pulse and 0.25 or 0, 0}}}}
                end,
                shutdown = function() end,
            }
        "#,
    );
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().unwrap().ready()
    });
    let mut frame = InputFrame::default();
    frame.controls.sticks.insert(
        "aim".into(),
        StickInput {
            position: [0.125, 0.0],
        },
    );
    runtime.input(vec![frame.clone()]);
    wait_with_repeats(&mut runtime, None, |runtime| {
        runtime.outputs()[0].sticks.contains_key("aim")
    });
    assert_eq!(runtime.outputs()[0].sticks["aim"].position, [0.25, 0.0]);
    let worker = runtime.workers[0].as_mut().unwrap();
    assert!(worker.pending.is_empty());
    worker.last_sent = Some(Instant::now() - Duration::from_millis(4));

    let generation = runtime.workers[0].as_ref().unwrap().context;
    runtime.poll(None);
    assert!(runtime.workers[0].as_ref().unwrap().pending.is_empty());
    runtime.poll(Some(Duration::from_millis(1)));
    assert_eq!(runtime.workers[0].as_ref().unwrap().pending.len(), 1);
    runtime.submit_input(vec![frame.into()], false);
    assert_eq!(runtime.workers[0].as_ref().unwrap().pending.len(), 1);
    wait_with_repeats(&mut runtime, None, |runtime| {
        runtime.outputs()[0].sticks["aim"].position == [0.0, 0.0]
    });
    assert_eq!(runtime.workers[0].as_ref().unwrap().context, generation);
    assert!(runtime.diagnostics.is_empty());
    for worker in runtime.stop() {
        worker.join().unwrap();
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn stalled_plugin_does_not_delay_another_plugins_idle_release() {
    let (mut registry, slow_directory) = fixture(
        "heartbeat-slow",
        r#"
            local release
            return {
                init = function(_, host) release = host.directory .. '/release' end,
                reset = function() end,
                process = function()
                    while true do
                        local file = io.open(release, 'r')
                        if file then file:close(); break end
                        padnorm_test_block(5)
                    end
                    return {}
                end,
                shutdown = function() end,
            }
        "#,
    );
    let (mut fast, fast_directory) = fixture(
        "heartbeat-fast",
        r#"
            local first
            return {
                init = function() end,
                reset = function() first = nil end,
                process = function(_, now_ms)
                    first = first or now_ms
                    local down = now_ms - first < 150
                    return {buttons = {action = {pressed = down, value = down and 255 or 0}}}
                end,
                shutdown = function() end,
            }
        "#,
    );
    Arc::make_mut(&mut fast.manifests[0]).guid = "00000000-0000-4000-8000-000000000001".into();
    Arc::make_mut(&mut fast.manifests[0]).id = registry.manifests[0].id.clone();
    registry
        .register_at((*fast.manifests[0]).clone(), &fast_directory)
        .unwrap();
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    wait(&mut runtime, |runtime| {
        runtime
            .workers
            .iter()
            .all(|worker| worker.as_ref().is_some_and(Worker::ready))
    });
    runtime.input(vec![InputFrame::default(); 2]);
    wait(&mut runtime, |runtime| {
        runtime.outputs()[1]
            .buttons
            .get("action")
            .is_some_and(|state| state.pressed)
    });
    let started = Instant::now();
    wait(&mut runtime, |runtime| {
        runtime.outputs()[1]
            .buttons
            .get("action")
            .is_some_and(|state| !state.pressed)
    });
    assert!(
        runtime.diagnostics.is_empty(),
        "正常插件应在慢插件仍阻塞时撤销输出：{:?}",
        runtime.diagnostics
    );
    assert!(
        runtime.workers[0]
            .as_ref()
            .is_some_and(|worker| !worker.pending.is_empty())
    );
    assert_eq!(runtime.outputs()[0], OutputFrame::default());
    eprintln!(
        "慢插件保持阻塞时，正常插件在 {:?} 后通过心跳释放",
        started.elapsed()
    );
    std::fs::write(slow_directory.join("release"), "release").unwrap();
    wait(&mut runtime, |runtime| {
        runtime.workers[0]
            .as_ref()
            .is_some_and(|worker| worker.pending.is_empty())
    });
    drop(runtime);
    std::fs::remove_dir_all(slow_directory).unwrap();
    std::fs::remove_dir_all(fast_directory).unwrap();
}

#[test]
fn input_edges_preserve_sticks_and_distinguish_session_resets() {
    use padnorm_plugin_api::Button;
    use padnorm_plugin_api::StickMix;
    let (mut registry, directory) = fixture(
        "reset-reasons",
        r#"
            local baseline, changes
            return {
                init = function() end,
                reset = function(input, host, reason)
                    if reason == 'session' then
                        baseline = input.controls.sticks.aim.position[1]
                        changes = 0
                    else
                        assert(reason == 'binding_source_changed')
                        changes = changes + 1
                    end
                end,
                process = function(input)
                    return { sticks = { aim = { position = {baseline, changes / 10}, mix = 'replace' } } }
                end,
                shutdown = function() end,
            }
        "#,
    );
    registry
        .preferences
        .entry("019b6bae-8fc4-49c9-aef2-2e392d022e7e".into())
        .or_default()
        .enabled = false;
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    let submit = |runtime: &mut Runtime, input: InputFrame, source: Option<&str>| {
        let mut sources = std::collections::BTreeMap::new();
        if let Some(source) = source {
            sources.insert("aim".into(), source.into());
        }
        runtime.submit_input(
            vec![PluginInput {
                sources,
                ..input.into()
            }],
            true,
        )
    };
    let mut input = InputFrame::default();
    input.controls.sticks.insert(
        "aim".into(),
        StickInput {
            position: [0.25, 0.0],
        },
    );
    input.bindings.insert(
        "aim".into(),
        Arc::new(ActiveBinding {
            source: "left_stick".into(),
            config: Default::default(),
        }),
    );
    Arc::make_mut(&mut input.raw)
        .buttons
        .insert(Button::South, ButtonState::default());
    input
        .controls
        .triggers
        .insert("trigger".into(), ButtonState::default());
    submit(&mut runtime, input.clone(), Some("left_stick"));
    // 运行中启用插件，首帧同时出现按键边沿，仍必须先建立会话基线。
    registry
        .preferences
        .get_mut("019b6bae-8fc4-49c9-aef2-2e392d022e7e")
        .unwrap()
        .enabled = true;
    runtime.configure(&registry);
    Arc::make_mut(&mut input.raw)
        .buttons
        .get_mut(&Button::South)
        .unwrap()
        .pressed = true;
    submit(&mut runtime, input.clone(), Some("left_stick"));
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0].sticks.contains_key("aim")
    });
    let first = runtime.outputs()[0].sticks["aim"];
    assert_eq!(first.mix, StickMix::Replace);
    assert_eq!(first.position, [0.25, 0.0]);

    // 局部配置条目在按住/松开时增删，不得被当作来源切换。
    let binding = input.bindings.remove("aim").unwrap();
    assert!(!submit(&mut runtime, input.clone(), Some("left_stick")));
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().unwrap().pending.is_empty()
    });
    assert_eq!(runtime.outputs()[0].sticks["aim"], first);
    input.bindings.insert("aim".into(), binding);
    assert!(!submit(&mut runtime, input.clone(), Some("left_stick")));
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().unwrap().pending.is_empty()
    });
    assert_eq!(runtime.outputs()[0].sticks["aim"], first);

    input.controls.sticks.get_mut("aim").unwrap().position[0] = 0.8;
    let generation = runtime.workers[0].as_ref().unwrap().context;
    assert!(!submit(&mut runtime, input.clone(), Some("left_stick")));
    assert_eq!(runtime.workers[0].as_ref().unwrap().context, generation);
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().unwrap().pending.is_empty()
    });
    assert_eq!(runtime.outputs()[0].sticks["aim"], first);
    Arc::make_mut(&mut input.raw)
        .buttons
        .get_mut(&Button::South)
        .unwrap()
        .pressed = false;
    assert!(!submit(&mut runtime, input.clone(), Some("left_stick")));
    assert_eq!(
        runtime.outputs()[0].sticks["aim"],
        first,
        "普通输入边沿不得撤销连续轴贡献或触发 Reset"
    );
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().unwrap().pending.is_empty()
    });
    assert_eq!(runtime.outputs()[0].sticks["aim"].position, [0.25, 0.0]);
    input.controls.triggers.get_mut("trigger").unwrap().pressed = true;
    assert!(!submit(&mut runtime, input.clone(), Some("left_stick")));
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().unwrap().pending.is_empty()
    });
    assert_eq!(runtime.outputs()[0].sticks["aim"].position, [0.25, 0.0]);
    assert!(submit(&mut runtime, input.clone(), Some("right_stick")));
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0].sticks["aim"].position == [0.25, 0.1]
    });

    // 取消绑定的一帧不擦除最后有效来源，重新绑定时仍应识别为交接。
    assert!(!submit(&mut runtime, input.clone(), None));
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().unwrap().pending.is_empty()
    });
    assert_eq!(runtime.outputs()[0].sticks["aim"].position, [0.25, 0.1]);
    assert!(submit(&mut runtime, input.clone(), Some("left_stick")));
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0].sticks["aim"].position == [0.25, 0.2]
    });

    drop(runtime);
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    assert_eq!(runtime.outputs()[0], OutputFrame::default());
    assert!(!submit(&mut runtime, input, Some("left_stick")));
    wait(&mut runtime, |runtime| {
        runtime.outputs()[0]
            .sticks
            .get("aim")
            .is_some_and(|stick| stick.position == [0.8, 0.0])
    });
    assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
    drop(runtime);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn process_async_reset_and_complete_frames() {
    let (registry, directory) = fixture(
        "async",
        r#"
            assert(jit.status())
            local ready = false
            return {
                init = function() end,
                reset = function(input, host)
                    ready = false
                    if input.controls.buttons.action.pressed then
                        host.spawn(function()
                            host.sleep(30)
                            ready = true
                            host.request_update()
                        end)
                    end
                end,
                process = function(input)
                    return { buttons = { action = { pressed = ready, value = ready and 255 or 0 } }, sticks = { aim = { position = { 0.123456789012345, -0.876543210987654 } } } }
                end,
                shutdown = function()
                    local f = assert(io.open(os.getenv('PADNORM_TEST_PLUGIN_DIRECTORY') .. '/shutdown', 'w'))
                    f:write('done'); f:close()
                end,
            }
        "#,
    );
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().is_some_and(Worker::ready)
    });
    let submit = |runtime: &mut Runtime, input: InputFrame, source: &str| {
        runtime.submit_input(
            vec![PluginInput {
                sources: std::collections::BTreeMap::from([("action".into(), source.into())]),
                ..input.into()
            }],
            true,
        )
    };
    let mut input = InputFrame::default();
    input.controls.buttons.insert(
        "action".into(),
        ButtonState {
            pressed: true,
            value: 255,
        },
    );
    submit(&mut runtime, input.clone(), "button_south");
    let generation = runtime.workers[0].as_ref().unwrap().context;
    input.controls.buttons.get_mut("action").unwrap().value = 100;
    assert!(!submit(&mut runtime, input.clone(), "button_south"));
    assert_eq!(
        runtime.workers[0].as_ref().unwrap().context,
        generation,
        "仅模拟行程变化不得取消任务"
    );
    wait_with_repeats(&mut runtime, None, |runtime| {
        runtime.outputs()[0]
            .buttons
            .get("action")
            .is_some_and(|state| state.pressed)
    });
    assert_eq!(
        runtime.outputs()[0].sticks["aim"],
        StickContribution {
            position: [0.123456789012345, -0.876543210987654],
            ..Default::default()
        }
    );
    input
        .controls
        .buttons
        .insert("action".into(), ButtonState::default());
    assert!(submit(&mut runtime, input.clone(), "button_east"));
    assert!(runtime.outputs()[0].buttons.is_empty());
    wait(&mut runtime, |runtime| {
        runtime.workers[0]
            .as_ref()
            .is_some_and(|worker| worker.pending.is_empty())
    });
    assert!(!runtime.outputs()[0].buttons["action"].pressed);
    // 按下后立即释放，旧定时任务不能再次恢复输出。
    input.controls.buttons.get_mut("action").unwrap().pressed = true;
    submit(&mut runtime, input.clone(), "button_east");
    input.controls.buttons.get_mut("action").unwrap().pressed = false;
    submit(&mut runtime, input, "button_east");
    wait(&mut runtime, |runtime| {
        runtime.workers[0]
            .as_ref()
            .is_some_and(|worker| worker.pending.is_empty())
    });
    thread::sleep(Duration::from_millis(60));
    runtime.poll(Some(Runtime::REPORT_IDLE_INTERVAL));
    assert!(!runtime.outputs()[0].buttons["action"].pressed);
    assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
    drop(runtime);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !directory.join("shutdown").exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        std::fs::read_to_string(directory.join("shutdown")).unwrap(),
        "done"
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn jit_infinite_loop_and_overload_revoke_without_blocking_host() {
    let (registry, directory) = fixture(
        "hang",
        "return { init=function() end, reset=function() end, process=function() local x=0; while true do x=x+1 end end, shutdown=function() end }",
    );
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().is_some_and(Worker::ready)
    });
    let started = Instant::now();
    runtime.input(vec![InputFrame::default()]);
    assert!(started.elapsed() < Duration::from_millis(100));
    wait(&mut runtime, |runtime| runtime.workers[0].is_none());
    assert!(
        runtime
            .diagnostics
            .iter()
            .any(|error| diagnostic_text(&error.message).contains("执行超时")),
        "{:?}",
        runtime.diagnostics
    );
    assert_eq!(runtime.outputs()[0], OutputFrame::default());
    drop(runtime);
    let mut runtime = Runtime::new(&registry, Wake::new().unwrap());
    wait(&mut runtime, |runtime| {
        runtime.workers[0].as_ref().is_some_and(Worker::ready)
    });
    for _ in 0..2048 {
        let recompute = runtime.input(vec![InputFrame::default()]);
        if runtime.workers[0].is_none() {
            assert!(recompute, "投递过载也必须通知设备撤销旧输出");
            break;
        }
    }
    assert!(runtime.workers[0].is_none());
    assert!(
        runtime
            .diagnostics
            .iter()
            .any(|error| diagnostic_text(&error.message).contains("过载"))
    );
    drop(runtime);
    thread::sleep(Duration::from_millis(250));
    std::fs::remove_dir_all(directory).unwrap();
}
