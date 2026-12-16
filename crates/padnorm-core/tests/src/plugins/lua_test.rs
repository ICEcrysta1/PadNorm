#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或模拟阻塞回调"
)]

use std::fs;

use super::*;
use crate::integrations::output::Event;

/// 模拟同步阻塞调用和记录插件工作进程身份。
pub(super) fn install_worker_fixtures(lua: &Lua) -> mlua::Result<()> {
    let globals = lua.globals();
    globals.set("padnorm_test_pid", std::process::id())?;
    globals.set(
        "padnorm_test_block",
        lua.create_function(|_, milliseconds: u64| {
            std::thread::sleep(Duration::from_millis(milliseconds));
            Ok(())
        })?,
    )
}

#[test]
fn lua_print_uses_the_session_output() {
    let directory = std::env::temp_dir().join(format!("padnorm-lua-print-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("main.lua"), "print('plugin', 42); return {}").unwrap();
    let (output, events) = Output::capture();
    Session::load(&directory, &output, "request_update").unwrap();
    let Event::Diagnostic { language, text } = events.try_recv().unwrap() else {
        panic!("Lua print 应向当前会话出口发送诊断");
    };
    assert_eq!(language, None);
    assert_eq!(text, padnorm_message::Text::Raw("plugin\t42".into()));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn touchpad_contact_is_optional_in_transported_lua_input() {
    use padnorm_plugin_api::TouchpadContact;
    use padnorm_plugin_api::TouchpadState;

    let directory =
        std::env::temp_dir().join(format!("padnorm-lua-touchpad-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let entry = directory.join("main.lua");
    fs::write(
        &entry,
        r#"
            return { process = function(input)
                local pad = input.raw.touchpads[1]
                if not pad then
                    assert(input.raw.gyro == nil and input.raw.accel == nil)
                    return {}
                end
                local point = pad.contacts[2]
                assert(pad.contacts[1] == nil and pad.fingers == 2 and pad.pressed == false)
                assert(point.id == 7 and point.pressure == 0.5)
                local other = input.raw.touchpads[2]
                assert(other.fingers == 1 and other.contacts[1] == nil and other.pressed == nil)
                assert(input.raw.gyro[2] == -2 and input.raw.accel[3] == 3)
                return { sticks = { probe = { position = { point.x, point.y } } } }
            end }
        "#,
    )
    .unwrap();
    let mut session = Session::load(&directory, &Output::discard(), "request_update").unwrap();
    for point in [
        Some(TouchpadContact {
            id: 7,
            pressure: 0.5,
            x: 0.25,
            y: 0.75,
        }),
        None,
    ] {
        let mut input = PluginInput::default();
        if point.is_some() {
            let raw = std::sync::Arc::make_mut(&mut input.frame.raw);
            raw.touchpads = [
                Some(TouchpadState {
                    fingers: 2,
                    pressed: Some(false),
                    contacts: [None, point],
                }),
                Some(TouchpadState {
                    fingers: 1,
                    pressed: None,
                    contacts: [None; 2],
                }),
            ];
            raw.gyro = Some([0.0, -2.0, 0.0]);
            raw.accel = Some([0.0, 0.0, 3.0]);
        }
        let input = serde_json::from_slice(&serde_json::to_vec(&input).unwrap()).unwrap();
        let output = session.process(&input, 0).unwrap();
        assert_eq!(
            output.sticks.get("probe").map(|stick| stick.position),
            point.map(|point| [f64::from(point.x), f64::from(point.y)]),
        );
    }
    fs::remove_file(entry).unwrap();
    fs::remove_dir(directory).unwrap();
}

#[test]
fn curve_function_is_stable_and_follows_effective_config() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    tokio::task::LocalSet::new().block_on(&runtime, async {
        let directory =
            std::env::temp_dir().join(format!("padnorm-layer-curve-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("main.lua"),
            "return {init=function() end,reset=function() end,process=function() return {} end,shutdown=function() end}",
        )
        .unwrap();
        let mut session = Session::load(&directory, &Output::discard(), "request_update").unwrap();
        let manifest: Manifest = serde_saphyr::from_str(
            "id: test\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: Test}\nsticks: [{id: aim, name: {en: Aim}}]",
        )
        .unwrap();
        session
            .init(
                &manifest,
                &Default::default(),
                crate::settings::Language::En,
            )
            .await
            .unwrap();
        let curve: Function = session
            .host
            .get::<Table>("curves")
            .unwrap()
            .get("aim")
            .unwrap();
        let deadzone = crate::mapping::StickConfig {
            inner_deadzone: 50.0,
            ..Default::default()
        };
        let mut input = PluginInput::default();
        input.curves.insert("aim".into(), AxisConfig::Stick(deadzone).into());
        session.process(&input, 0).unwrap();
        assert_eq!(curve.call::<f64>(0.25).unwrap(), 0.0);
        input
            .curves
            .insert("aim".into(), AxisConfig::Stick(Default::default()).into());
        session.process(&input, 0).unwrap();
        assert!(
            (curve.call::<f64>(0.25).unwrap() - 0.25).abs() < 1e-12,
            "同一曲线函数应使用最新有效曲线"
        );
        fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn external_jit_modules_ffi_async_and_reset() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    tokio::task::LocalSet::new().block_on(&runtime, async {
            let directory = std::env::temp_dir().join(format!("padnorm-lua-test-{}-中文目录", std::process::id()));
            let nested_module = directory.join("nested").join("module");
            fs::create_dir_all(&nested_module).unwrap();
            fs::write(directory.join("helper.lua"), "return { value = 7 }").unwrap();
            fs::write(nested_module.join("init.lua"), "return 'nested module'").unwrap();
            let native_name = format!("native_probe.{}", std::env::consts::DLL_EXTENSION);
            // 探测原生模块的搜索路径，无需加载动态库。
            fs::write(directory.join(&native_name), b"").unwrap();
            fs::write(directory.join("main.lua"), r#"
                assert(jit.status())
                local function hot() local v = 0; for i = 1, 10000 do v = v + i end; return v end
                assert(hot() == 50005000)
                assert(require('jit.util').traceinfo(1) ~= nil)
                local ffi = require('ffi')
                assert(ffi.sizeof('int32_t') == 4)
                local helper = require('helper')
                assert(require('nested.module') == 'nested module')
                assert(package.searchpath('native_probe', package.cpath))
                local ready = false
                local current_host, current_language
                return {
                    init = function(manifest, host)
                        assert(manifest.id == 'test')
                        assert(manifest.guid == '019b6bae-8fc4-49c9-aef2-2e392d022e7e')
                        assert(host.language == 'fr')
                        current_host, current_language = host, host.language
                        local path = host.directory .. '/中文读写.txt'
                        local file = assert(io.open(path, 'wb'))
                        assert(file:write('中文内容'))
                        assert(file:close())
                        file = assert(io.open(path, 'rb'))
                        assert(file:read('*a') == '中文内容')
                        assert(file:close())
                        host.spawn(function() host.sleep(10); ready = true; host.request_update() end)
                    end,
                    language_changed = function(language, host)
                        assert(host == current_host and host.language == language)
                        current_language = language
                    end,
                    process = function(input, now)
                        assert(current_host.language == current_language)
                        return { sticks = { aim = { position = { ready and helper.value / 10 or 0, 0.123456789012345 } }, nonfinite = {position = {0/0, math.huge}} }, triggers = {nonfinite = {delta = 0/0}} }
                    end,
                    reset = function() ready = false end,
                    shutdown = function() end,
                }
            "#).unwrap();
            let mut session = Session::load(&directory, &Output::discard(), "request_update").unwrap();
            let manifest: Manifest = serde_saphyr::from_str(
                "id: test\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 测试}\nsticks: [{id: aim, name: {en: Aim}}]",
            ).unwrap();
            session.init(&manifest, &Default::default(), crate::settings::Language::Fr).await.unwrap();
            assert_eq!(fs::read_to_string(directory.join("中文读写.txt")).unwrap(), "中文内容");
            let input = PluginInput::default();
            assert_eq!(session.process(&input, 0).unwrap().sticks["aim"].position[0], 0.0);
            assert!(matches!(
                tokio::time::timeout(Duration::from_secs(1), session.notification()).await.unwrap().unwrap(),
                Notification::UpdateRequested
            ));
            assert_eq!(session.process(&input, 10).unwrap().sticks["aim"].position, [0.7, 0.123456789012345]);
            let output = session.process(&input, 10).unwrap();
            assert_eq!(output.sticks["nonfinite"].position, [0.0, 0.0]);
            assert_eq!(output.triggers["nonfinite"].delta, 0.0);
            session.reset(&input, ResetReason::Session).await.unwrap();
            assert_eq!(session.process(&input, 20).unwrap().sticks["aim"].position[0], 0.0);
            for (language, expected) in [
                (crate::settings::Language::ZhHans, "zh-hans"),
                (crate::settings::Language::ZhHant, "zh-hant"),
                (crate::settings::Language::En, "en"),
                (crate::settings::Language::Ja, "ja"),
                (crate::settings::Language::Ko, "ko"),
                (crate::settings::Language::Fr, "fr"),
                (crate::settings::Language::De, "de"),
            ] {
                session.language_changed(language).await.unwrap();
                assert_eq!(session.host.get::<String>("language").unwrap(), expected);
                assert_eq!(session.process(&input, 20).unwrap().sticks["aim"].position[0], 0.0);
            }
            session.shutdown().await.unwrap();
            drop(session);
            // 同一路径脚本修改后创建新会话即生效，不涉及重新编译宿主。
            fs::write(directory.join("helper.lua"), "return { value = 9 }").unwrap();
            fs::write(directory.join("main.lua"), "return {init=function() end, reset=function() end, process=function() return {} end, shutdown=function() end}").unwrap();
            let mut session = Session::load(&directory, &Output::discard(), "request_update").unwrap();
            assert_eq!(session.lua.load("return require('helper').value").eval::<u32>().unwrap(), 9);
            session.init(&manifest, &Default::default(), crate::settings::Language::Fr).await.unwrap();
            session.language_changed(crate::settings::Language::De).await.unwrap();
            assert_eq!(session.host.get::<String>("language").unwrap(), "de");
            let mut input = PluginInput::default();
            input.frame.controls.sticks.insert("aim".into(), Default::default());
            let config: crate::mapping::StickConfig = serde_saphyr::from_str(
                "curve: custom\ncurve_parameters:\n  points: [[20, 0], [50, 40]]\nsensitivity: 1.5\n",
            ).unwrap();
            input
                .curves
                .insert("aim".into(), AxisConfig::Stick(config.clone()).into());
            let curve: Function = session
                .host
                .get::<Table>("curves")
                .unwrap()
                .get("aim")
                .unwrap();
            session.process(&input, 0).unwrap();
            assert_eq!(curve.call::<f64>(0.2).unwrap(), 0.0);
            assert!((curve.call::<f64>(0.5).unwrap() - 0.6).abs() < 1e-12);
            let mut config = config;
            config.sensitivity = 2.0;
            input
                .curves
                .insert("aim".into(), AxisConfig::Stick(config).into());
            session.process(&input, 0).unwrap();
            assert!((curve.call::<f64>(0.5).unwrap() - 0.8).abs() < 1e-12);
            fs::remove_dir_all(directory).unwrap();
        });
}
