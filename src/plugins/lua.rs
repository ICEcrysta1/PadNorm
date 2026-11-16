//! 可信外置 LuaJIT 会话；VM 和 Lua 值只在工作进程的 LocalSet 所在线程使用。

use std::{cell::RefCell, fs, path::Path, rc::Rc, time::Duration};

use mlua::{Function, Lua, LuaSerdeExt, Table};
use padnorm_plugin_api::{InputFrame, Manifest, OutputFrame, ResetReason};
use tokio::{sync::mpsc, task::JoinHandle};

pub(super) struct Session {
    lua: Lua,
    host: Table,
    entry: Table,
    tasks: Rc<RefCell<Vec<JoinHandle<()>>>>,
    errors: mpsc::Receiver<String>,
    warnings: mpsc::Receiver<String>,
}

impl Session {
    pub(super) fn load(directory: &Path, updates: mpsc::Sender<()>) -> mlua::Result<Self> {
        // 用户明确采用可信本地插件：开放标准库、FFI 和 C 模块，不宣称安全沙箱。
        let lua = unsafe { Lua::unsafe_new() };
        let package: Table = lua.globals().get("package")?;
        let root = directory.to_string_lossy().replace('\\', "/");
        package.set(
            "path",
            format!(
                "{root}/?.lua;{root}/?/init.lua;{}",
                package.get::<String>("path")?
            ),
        )?;
        package.set(
            "cpath",
            format!("{root}/?.dll;{}", package.get::<String>("cpath")?),
        )?;
        // print 使用诊断通道；协议不与插件的标准输出共用。
        lua.load("print = function(...) local t = {}; for i = 1, select('#', ...) do t[i] = tostring(select(i, ...)) end; io.stderr:write(table.concat(t, '\\t'), '\\n') end").exec()?;
        let tasks = Rc::new(RefCell::new(Vec::<JoinHandle<()>>::new()));
        let spawned = Rc::clone(&tasks);
        let (errors, failures) = mpsc::channel(64);
        let host = lua.create_table()?;
        let (warnings, notices) = mpsc::channel(64);
        host.set(
            "warn",
            lua.create_function(move |_, message: String| {
                let _ = warnings.try_send(message);
                Ok(())
            })?,
        )?;
        host.set(
            "error",
            lua.create_function(|_, message: String| -> mlua::Result<()> {
                Err(mlua::Error::external(message))
            })?,
        )?;
        host.set("directory", root)?;
        host.set(
            "spawn",
            lua.create_function(move |_, function: Function| {
                let errors = errors.clone();
                let mut tasks = spawned.borrow_mut();
                tasks.retain(|task| !task.is_finished());
                tasks.push(tokio::task::spawn_local(async move {
                    if let Err(error) = function.call_async::<()>(()).await {
                        let _ = errors.send(error.to_string()).await;
                    }
                }));
                Ok(())
            })?,
        )?;
        host.set(
            "sleep",
            lua.create_async_function(|_, milliseconds: u64| async move {
                tokio::time::sleep(Duration::from_millis(milliseconds)).await;
                Ok(())
            })?,
        )?;
        host.set(
            "request_update",
            lua.create_function(move |_, ()| {
                // 多个重算请求可合为一次；实体按下/释放消息不会走此通道。
                let _ = updates.try_send(());
                Ok(())
            })?,
        )?;
        let path = directory.join("main.lua");
        let source = fs::read(&path).map_err(mlua::Error::external)?;
        let entry: Table = lua
            .load(&source)
            .set_name(path.to_string_lossy())
            .set_mode(mlua::chunk::ChunkMode::Text)
            .eval()?;
        Ok(Self {
            entry,
            lua,
            host,
            tasks,
            errors: failures,
            warnings: notices,
        })
    }

    pub(super) async fn init(
        &self,
        manifest: &Manifest,
        configuration: &padnorm_plugin_api::Configuration,
        language: crate::settings::Language,
    ) -> mlua::Result<()> {
        // 输入处理会话仍要求完整生命周期；纯主题回调可独立加载。
        for name in ["init", "process", "reset", "shutdown"] {
            self.entry.get::<Function>(name)?;
        }
        self.configure(configuration, language)?;
        self.entry
            .get::<Function>("init")?
            .call_async((self.lua.to_value(manifest)?, self.host.clone()))
            .await
    }

    fn configure(
        &self,
        configuration: &padnorm_plugin_api::Configuration,
        language: crate::settings::Language,
    ) -> mlua::Result<()> {
        self.host.set("language", self.lua.to_value(&language)?)?;
        let values = self.lua.create_table()?;
        for field in &configuration.fields {
            use padnorm_plugin_api::ConfigControl;
            let value = match &field.control {
                ConfigControl::Toggle { value } => self.lua.to_value(value)?,
                ConfigControl::Slider { value, .. } => self.lua.to_value(value)?,
                ConfigControl::Button { value } => self.lua.to_value(value)?,
            };
            values.set(field.id.as_str(), value)?;
        }
        self.host.set("config", values)?;
        Ok(())
    }

    pub(super) async fn theme(
        &self,
        id: &str,
        configuration: &padnorm_plugin_api::Configuration,
        language: crate::settings::Language,
    ) -> mlua::Result<padnorm_plugin_api::ThemeColors> {
        self.configure(configuration, language)?;
        let value = self
            .entry
            .get::<Function>("theme")?
            .call_async((id, self.host.clone()))
            .await?;
        self.lua.from_value(value)
    }

    pub(super) async fn language_changed(
        &self,
        language: crate::settings::Language,
    ) -> mlua::Result<()> {
        let language = self.lua.to_value(&language)?;
        self.host.set("language", language.clone())?;
        if let Some(callback) = self.entry.get::<Option<Function>>("language_changed")? {
            callback
                .call_async::<()>((language, self.host.clone()))
                .await?;
        }
        Ok(())
    }

    pub(super) async fn reset(
        &mut self,
        baseline: &InputFrame,
        reason: ResetReason,
    ) -> mlua::Result<()> {
        self.cancel().await;
        self.entry
            .get::<Function>("reset")?
            .call_async((
                self.lua.to_value(baseline)?,
                self.host.clone(),
                self.lua.to_value(&reason)?,
            ))
            .await
    }

    pub(super) fn process(&self, input: &InputFrame, now_ms: u64) -> mlua::Result<OutputFrame> {
        let value = self
            .entry
            .get::<Function>("process")?
            .call((self.lua.to_value(input)?, now_ms))?;
        let mut output: OutputFrame = self.lua.from_value(value)?;
        // JSON 不表示 NaN/无穷值；在唯一的 Lua 返回值转换处归零，范围仍由轴编码处理。
        for stick in output.sticks.values_mut() {
            for axis in &mut stick.position {
                if !axis.is_finite() {
                    *axis = 0.0;
                }
            }
        }
        for trigger in output.triggers.values_mut() {
            if !trigger.delta.is_finite() {
                trigger.delta = 0.0;
            }
        }
        Ok(output)
    }

    pub(super) async fn diagnostic(&mut self) -> mlua::Result<String> {
        tokio::select! {
            error = self.errors.recv() => match error {
                Some(error) => Err(mlua::Error::external(error)),
                None => std::future::pending().await,
            },
            warning = self.warnings.recv() => match warning {
                Some(message) => Ok(message),
                None => std::future::pending().await,
            },
        }
    }

    async fn cancel(&mut self) {
        let tasks = self.tasks.take();
        for task in &tasks {
            task.abort();
        }
        for task in tasks {
            let _ = task.await;
        }
        while self.errors.try_recv().is_ok() {}
    }

    pub(super) async fn shutdown(&mut self) -> mlua::Result<()> {
        self.cancel().await;
        self.entry.get::<Function>("shutdown")?.call_async(()).await
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        for task in self.tasks.take() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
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
            let manifest = Manifest { id: "test".into(), guid: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(), name: padnorm_plugin_api::LocalizedText([("en".into(), "测试".into())].into()), default_language: None, version: String::new(), author: String::new(), description: Default::default(), files: Vec::new(), logo: None, config: None, buttons: vec![], sticks: vec![], triggers: vec![], themes: vec![] };
            session.init(&manifest, &Default::default(), crate::settings::Language::Fr).await.unwrap();
            let input = InputFrame::default();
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
            fs::remove_dir_all(directory).unwrap();
        });
    }
}
