//! 可信外置 LuaJIT 会话；VM 和 Lua 值只在工作进程的 LocalSet 所在线程使用。

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use mlua::Function;
use mlua::Lua;
use mlua::LuaSerdeExt;
use mlua::LuaString;
use mlua::Table;
use padnorm_message::message;
use padnorm_platform::filesystem::lua_path_bytes;
use padnorm_plugin_api::Manifest;
use padnorm_plugin_api::OutputFrame;
use padnorm_plugin_api::ResetReason;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::PluginInput;
use crate::files::io::checked_target;
use crate::files::io::read_bytes;
use crate::integrations::output::Output;
use crate::mapping::gamepad::AxisConfig;

type CurveStates = BTreeMap<String, Rc<RefCell<Option<Arc<AxisConfig>>>>>;

pub(super) enum Notification {
    Warning(String),
    UpdateRequested,
}

pub(super) struct Session {
    lua: Lua,
    host: Table,
    entry: Table,
    curves: CurveStates,
    tasks: Rc<RefCell<Vec<JoinHandle<()>>>>,
    errors: mpsc::Receiver<mlua::Error>,
    warnings: mpsc::Receiver<String>,
    updates: mpsc::Receiver<()>,
}

impl Session {
    pub(super) fn load(directory: &Path, output: &Output) -> mlua::Result<Self> {
        // 用户明确采用可信本地插件：开放标准库、FFI 和 C 模块，不宣称安全沙箱。
        let lua = unsafe { Lua::unsafe_new() };
        #[cfg(test)]
        tests::install_worker_fixtures(&lua)?;
        let package: Table = lua.globals().get("package")?;
        let scripts = [
            directory.join("?.lua"),
            directory.join("?").join("init.lua"),
        ];
        let library = directory.join(format!("?.{}", std::env::consts::DLL_EXTENSION));
        for (field, templates) in [
            ("path", scripts.as_slice()),
            ("cpath", std::slice::from_ref(&library)),
        ] {
            let mut search = Vec::new();
            for template in templates {
                search.extend_from_slice(&lua_path_bytes(template).map_err(mlua::Error::external)?);
                search.push(b';');
            }
            search.extend_from_slice(&package.get::<LuaString>(field)?.as_bytes());
            package.set(field, lua.create_string(search)?)?;
        }
        // 保留 Lua 的 tostring 与制表符分隔，文本经宿主显示出口投递。
        let output = output.clone();
        let diagnostic = lua.create_function(move |_, text: LuaString| {
            output.diagnostic(padnorm_message::Text::Raw(text.to_string_lossy()));
            Ok(())
        })?;
        let print = lua
            .load(
                r"
                    local write = ...
                    return function(...)
                        local args = {}
                        for i = 1, select('#', ...) do
                            args[i] = tostring(select(i, ...))
                        end
                        write(table.concat(args, '\t'))
                    end
                    ",
            )
            .call::<Function>(diagnostic)?;
        lua.globals().set("print", print)?;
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
        let root = lua_path_bytes(directory).map_err(mlua::Error::external)?;
        host.set("directory", lua.create_string(root)?)?;
        host.set(
            "spawn",
            lua.create_function(move |_, function: Function| {
                let errors = errors.clone();
                let mut tasks = spawned.borrow_mut();
                tasks.retain(|task| !task.is_finished());
                tasks.push(tokio::task::spawn_local(async move {
                    if let Err(error) = function.call_async::<()>(()).await {
                        let _ = errors.send(error).await;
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
        let (updates, requested) = mpsc::channel(1);
        host.set(
            "request_update",
            lua.create_function(move |_, ()| {
                // 多个重算请求可合为一次；实体按下/释放消息不会走此通道。
                let _ = updates.try_send(());
                Ok(())
            })?,
        )?;
        let path = checked_target(Some(directory), Path::new("main.lua"))
            .map_err(mlua::Error::external)?;
        let source = read_bytes(&path).map_err(mlua::Error::external)?;
        let entry: Table = lua
            .load(&source)
            .set_name(path.to_string_lossy())
            .set_mode(mlua::chunk::ChunkMode::Text)
            .eval()?;
        Ok(Self {
            entry,
            lua,
            host,
            curves: BTreeMap::new(),
            tasks,
            errors: failures,
            warnings: notices,
            updates: requested,
        })
    }

    pub(super) async fn init(
        &mut self,
        manifest: &Manifest,
        configuration: &padnorm_plugin_api::Configuration,
        language: crate::settings::Language,
    ) -> mlua::Result<()> {
        // 配置变化复用同一 Lua VM；旧任务必须先停止，init 负责重建缓存。
        self.cancel().await;
        // 输入处理会话仍要求完整生命周期；纯主题回调可独立加载。
        for name in ["init", "process", "reset", "shutdown"] {
            self.entry.get::<Function>(name)?;
        }
        self.configure(configuration, language)?;
        if self.curves.is_empty() {
            self.curves = self.build_curves(manifest)?;
        }
        self.entry
            .get::<Function>("init")?
            .call_async::<()>((self.lua.to_value(manifest)?, self.host.clone()))
            .await?;
        let _ = self.updates.try_recv();
        Ok(())
    }

    fn configure(
        &self,
        configuration: &padnorm_plugin_api::Configuration,
        language: crate::settings::Language,
    ) -> mlua::Result<()> {
        self.set_language(language)?;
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

    fn build_curves(&self, manifest: &Manifest) -> mlua::Result<CurveStates> {
        let table = self.lua.create_table()?;
        let mut curves = BTreeMap::new();
        for item in manifest.sticks.iter().chain(&manifest.triggers) {
            let state = Rc::new(RefCell::new(None));
            let curve = Rc::clone(&state);
            let function = self.lua.create_function(move |_, strength: f64| {
                if !strength.is_finite() {
                    return Err(mlua::Error::external(message::err_plugin_curve_argument()));
                }
                let state = curve.borrow();
                let Some(curve) = state.as_deref() else {
                    return Err(mlua::Error::external(
                        message::err_plugin_curve_unavailable(),
                    ));
                };
                let strength = strength.clamp(0.0, 1.0);
                Ok(match curve {
                    AxisConfig::Stick(config) => config.response_at(strength),
                    AxisConfig::Trigger(config) => config.response_at(strength),
                })
            })?;
            table.set(item.id.as_str(), function)?;
            curves.insert(item.id.clone(), state);
        }
        self.host.set("curves", table)?;
        Ok(curves)
    }

    fn apply_curves(&self, input: &PluginInput) {
        for (id, state) in &self.curves {
            *state.borrow_mut() = input.curves.get(id).cloned();
        }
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

    pub(super) fn set_language(&self, language: crate::settings::Language) -> mlua::Result<()> {
        self.host.set("language", language.code())
    }

    pub(super) async fn language_changed(
        &self,
        language: crate::settings::Language,
    ) -> mlua::Result<()> {
        self.set_language(language)?;
        if let Some(callback) = self.entry.get::<Option<Function>>("language_changed")? {
            callback
                .call_async::<()>((language.code(), self.host.clone()))
                .await?;
        }
        Ok(())
    }

    pub(super) async fn reset(
        &mut self,
        baseline: &PluginInput,
        reason: ResetReason,
    ) -> mlua::Result<()> {
        self.cancel().await;
        self.apply_curves(baseline);
        self.entry
            .get::<Function>("reset")?
            .call_async((
                self.input_table(baseline)?,
                self.host.clone(),
                self.lua.to_value(&reason)?,
            ))
            .await
    }

    pub(super) fn process(
        &mut self,
        input: &PluginInput,
        now_ms: u64,
    ) -> mlua::Result<OutputFrame> {
        // 这次执行已覆盖尚未转发的重算通知。
        let _ = self.updates.try_recv();
        self.apply_curves(input);
        let value = self
            .entry
            .get::<Function>("process")?
            .call((self.input_table(input)?, now_ms))?;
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

    fn input_table(&self, input: &PluginInput) -> mlua::Result<Table> {
        let frame: Table = self.lua.unpack(self.lua.to_value(&input.frame)?)?;
        let controls: Table = frame.raw_get("controls")?;
        let groups = [
            controls.raw_get::<Table>("buttons")?,
            controls.raw_get::<Table>("sticks")?,
            controls.raw_get::<Table>("triggers")?,
        ];
        let Some(bindings) = frame.raw_get::<Option<Table>>("binding_config")? else {
            return Ok(frame);
        };
        frame.raw_remove("binding_config")?;
        // 局部参数每帧取当前有效绑定；切层只改变这里的内容。
        for entry in bindings.pairs::<LuaString, Table>() {
            let (id, binding) = entry?;
            for group in &groups {
                if let Some(control) = group.raw_get::<Option<Table>>(id.clone())? {
                    control.raw_set("config", binding.raw_get::<Table>("values")?)?;
                    control.raw_set("binding_source", binding.raw_get::<LuaString>("source")?)?;
                    break;
                }
            }
        }
        Ok(frame)
    }

    pub(super) async fn notification(&mut self) -> mlua::Result<Notification> {
        tokio::select! {
            error = self.errors.recv() => match error {
                Some(error) => Err(error),
                None => std::future::pending().await,
            },
            warning = self.warnings.recv() => match warning {
                Some(message) => Ok(Notification::Warning(message)),
                None => std::future::pending().await,
            },
            Some(()) = self.updates.recv() => Ok(Notification::UpdateRequested),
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
#[path = "../../tests/src/plugins/lua_test.rs"]
mod tests;
