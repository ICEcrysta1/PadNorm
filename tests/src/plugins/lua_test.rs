use super::*;

#[test]
fn external_jit_modules_ffi_async_and_reset() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    tokio::task::LocalSet::new().block_on(&runtime, async {
            let directory = std::env::temp_dir().join(format!("padnorm-lua-test-{}-中文目录", std::process::id()));
            fs::create_dir_all(&directory).unwrap();
            fs::write(directory.join("helper.lua"), "return { value = 7 }").unwrap();
            fs::write(directory.join("main.lua"), r#"
                assert(jit.status())
                local function hot() local v = 0; for i = 1, 10000 do v = v + i end; return v end
                assert(hot() == 50005000)
                assert(require('jit.util').traceinfo(1) ~= nil)
                local ffi = require('ffi')
                assert(ffi.sizeof('int32_t') == 4)
                local helper = require('helper')
                local ready = false
                local current_host, current_language
                return {
                    init = function(manifest, host)
                        assert(manifest.id == 'test')
                        assert(manifest.guid == '019b6bae-8fc4-49c9-aef2-2e392d022e7e')
                        assert(host.language == 'fr')
                        current_host, current_language = host, host.language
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
            let (sender, mut updates) = mpsc::channel(1);
            let mut session = Session::load(&directory, sender).unwrap();
            let manifest = Manifest { id: "test".into(), guid: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(), name: padnorm_plugin_api::LocalizedText([("en".into(), "测试".into())].into()), default_language: None, version: String::new(), author: String::new(), license: String::new(), description: Default::default(), files: Vec::new(), logo: None, config: None, buttons: vec![], sticks: vec![], triggers: vec![], themes: vec![] };
            session.init(&manifest, &Default::default(), crate::settings::Language::Fr).await.unwrap();
            let input = PluginInput::default();
            assert_eq!(session.process(&input, 0).unwrap().sticks["aim"].position[0], 0.0);
            tokio::time::timeout(Duration::from_secs(1), updates.recv()).await.unwrap().unwrap();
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
            let (sender, _) = mpsc::channel(1);
            let session = Session::load(&directory, sender).unwrap();
            assert_eq!(session.lua.load("return require('helper').value").eval::<u32>().unwrap(), 9);
            session.init(&manifest, &Default::default(), crate::settings::Language::Fr).await.unwrap();
            session.language_changed(crate::settings::Language::De).await.unwrap();
            assert_eq!(session.host.get::<String>("language").unwrap(), "de");
            let mut input = PluginInput::default();
            input.frame.controls.sticks.insert("aim".into(), Default::default());
            let config: StickConfig = serde_saphyr::from_str(
                "curve: custom\ncurve_parameters:\n  points: [[20, 0], [50, 40]]\nsensitivity: 1.5\n",
            ).unwrap();
            input.stick_curves.insert("aim".into(), config);
            let curve = |input: &PluginInput| {
                session.input_table(input).unwrap()
                    .get::<Table>("controls").unwrap()
                    .get::<Table>("sticks").unwrap()
                    .get::<Table>("aim").unwrap()
                    .get::<Function>("curve").unwrap()
            };
            let original = curve(&input);
            assert_eq!(original.call::<f64>(0.2).unwrap(), 0.0);
            assert!((original.call::<f64>(0.5).unwrap() - 0.6).abs() < 1e-12);
            input.stick_curves.get_mut("aim").unwrap().sensitivity = 2.0;
            assert!((curve(&input).call::<f64>(0.5).unwrap() - 0.8).abs() < 1e-12);
            assert!((original.call::<f64>(0.5).unwrap() - 0.6).abs() < 1e-12);
            fs::remove_dir_all(directory).unwrap();
        });
}
