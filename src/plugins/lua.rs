//! 可信外置 LuaJIT 会话；VM 和 Lua 值只在工作进程的 LocalSet 所在线程使用。

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fs,
    path::Path,
    rc::Rc,
    time::Duration,
};

use mlua::{Function, Lua, LuaSerdeExt, LuaString, Table};
use padnorm_plugin_api::{Manifest, OutputFrame, ResetReason};
use tokio::{sync::mpsc, task::JoinHandle};

use super::{AxisCurve, PluginInit, PluginInput};

pub(super) struct Session {
    lua: Lua,
    host: Table,
    entry: Table,
    curves: BTreeMap<String, Function>,
    current_layer: Rc<Cell<usize>>,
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
            curves: BTreeMap::new(),
            current_layer: Rc::new(Cell::new(0)),
            tasks,
            errors: failures,
            warnings: notices,
        })
    }

    pub(super) async fn init(
        &mut self,
        manifest: &Manifest,
        init: &PluginInit,
        language: crate::settings::Language,
    ) -> mlua::Result<()> {
        // 配置变化复用同一 Lua VM；旧任务必须先停止，init 负责重建缓存。
        self.cancel().await;
        // 输入处理会话仍要求完整生命周期；纯主题回调可独立加载。
        for name in ["init", "process", "reset", "shutdown"] {
            self.entry.get::<Function>(name)?;
        }
        self.configure(&init.configuration, language)?;
        self.curves = self.build_curves(&init.curves)?;
        let curves = self.lua.create_table()?;
        for (id, curve) in &self.curves {
            curves.set(id.as_str(), curve.clone())?;
        }
        self.host.set("curves", curves)?;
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

    fn build_curves(
        &self,
        configs: &BTreeMap<String, [Option<AxisCurve>; 4]>,
    ) -> mlua::Result<BTreeMap<String, Function>> {
        let mut curves = BTreeMap::new();
        for (id, layers) in configs {
            let layers = layers.clone();
            let current = Rc::clone(&self.current_layer);
            let curve = self.lua.create_function(move |_, strength: f64| {
                if !strength.is_finite() {
                    return Err(mlua::Error::external(
                        "curve(strength) requires a finite number",
                    ));
                }
                // init 阶段可能尚无当前层输入；未绑定时回退到最早可用曲线。
                let Some(curve) = layers
                    .get(current.get())
                    .and_then(Option::as_ref)
                    .or_else(|| layers.iter().flatten().next())
                else {
                    return Err(mlua::Error::external("curve unavailable"));
                };
                let strength = strength.clamp(0.0, 1.0);
                Ok(match curve {
                    AxisCurve::Stick(config) => config.response_at(strength),
                    AxisCurve::Trigger(config) => config.response_at(strength),
                })
            })?;
            curves.insert(id.clone(), curve);
        }
        Ok(curves)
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
        self.host.set("language", self.lua.to_value(&language)?)
    }

    pub(super) async fn language_changed(
        &self,
        language: crate::settings::Language,
    ) -> mlua::Result<()> {
        self.set_language(language)?;
        if let Some(callback) = self.entry.get::<Option<Function>>("language_changed")? {
            callback
                .call_async::<()>((self.lua.to_value(&language)?, self.host.clone()))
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
        self.current_layer.set(baseline.layer as usize);
        self.entry
            .get::<Function>("reset")?
            .call_async((
                self.input_table(baseline)?,
                self.host.clone(),
                self.lua.to_value(&reason)?,
            ))
            .await
    }

    pub(super) fn process(&self, input: &PluginInput, now_ms: u64) -> mlua::Result<OutputFrame> {
        self.current_layer.set(input.layer as usize);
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
        // 曲线函数在 Init 时按层缓存；函数内部跟随当前层，不向插件暴露层号。
        for group in &groups {
            for (id, curve) in &self.curves {
                if let Some(control) = group.raw_get::<Option<Table>>(id.as_str())? {
                    control.raw_set("curve", curve.clone())?;
                }
            }
        }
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
#[path = "../../tests/src/plugins/lua_test.rs"]
mod tests;
