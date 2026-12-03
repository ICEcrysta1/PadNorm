//! 核心与桌面前端共用的测试夹具。

use std::io;
use std::path::Path;
use std::sync::mpsc;

use crate::files::catalog;
use crate::integrations::output::Event;
use crate::integrations::output::Output;
use crate::mapping::gamepad::models::DeviceDefinition;
use crate::settings::Settings;

pub fn capture_output() -> (Output, mpsc::Receiver<Event>) {
    let (sender, receiver) = mpsc::channel();
    let output = Output::new(move |event| {
        let _ = sender.send(event);
    });
    (output, receiver)
}

pub fn load_settings_at(path: &Path) -> io::Result<Settings> {
    Settings::load_at(path)
}

pub fn read_existing_settings_at(path: &Path) -> io::Result<Settings> {
    Settings::read_existing_at(path)
}

pub fn parse_settings(content: &str) -> io::Result<Settings> {
    Settings::parse(content)
}

pub fn update_settings_at(
    path: &Path,
    update: impl FnOnce(&mut Settings) -> io::Result<()>,
) -> io::Result<Settings> {
    Settings::update_at(path, update)
}

pub fn load_active_profile(
    directory: &Path,
    settings: &Settings,
    device: &'static DeviceDefinition,
) -> io::Result<()> {
    catalog::load_active(directory, settings, device).map(|_| ())
}

pub fn layer_for_device(device: &DeviceDefinition) -> crate::settings::profile::Layer {
    crate::settings::profile::Layer::for_device(device)
}

pub fn remember_device(settings: &mut Settings, id: &str, name: &str) {
    settings
        .controller_state
        .mapped
        .insert(id.into(), Vec::new());
    settings
        .controller_state
        .device_names
        .insert(id.into(), name.into());
}

pub fn set_plugin_enabled(registry: &mut crate::plugins::Registry, guid: &str, enabled: bool) {
    registry.preferences.entry(guid.into()).or_default().enabled = enabled;
}

pub fn reload_plugins(
    registry: &crate::plugins::Registry,
    directory: &Path,
) -> io::Result<crate::plugins::Registry> {
    registry.reload(directory)
}

#[cfg(padnorm_desktop)]
pub fn publish_plugins(registry: crate::plugins::Registry, output: &Output) -> io::Result<()> {
    crate::plugins::publish(registry, output)
}

#[cfg(padnorm_desktop)]
pub fn shutdown(
    wake: padnorm_platform::wait::Wake,
    finished: tokio::sync::watch::Receiver<()>,
) -> crate::app::Shutdown {
    crate::app::Shutdown {
        stop: Default::default(),
        wake,
        finished,
    }
}

#[cfg(all(padnorm_desktop, not(test)))]
static WORKER_ENTRY: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// 前端单测需用自身的 libtest 入口接收真实插件工作进程的参数。
#[cfg(all(padnorm_desktop, not(test)))]
pub fn configure_plugin_worker_entry(name: &'static str) {
    assert_eq!(*WORKER_ENTRY.get_or_init(|| name), name);
}

#[cfg(all(padnorm_desktop, not(test)))]
pub(crate) fn plugin_worker_entry() -> Option<&'static str> {
    WORKER_ENTRY.get().copied()
}

#[cfg(all(padnorm_desktop, test))]
pub(crate) fn plugin_worker_entry() -> Option<&'static str> {
    Some("plugins::runtime::tests::worker_entry")
}

#[cfg(padnorm_desktop)]
pub fn run_plugin_worker(output: &Output) -> io::Result<()> {
    if let (Some(directory), Some(endpoint)) = (
        std::env::var_os("PADNORM_TEST_PLUGIN_DIRECTORY"),
        std::env::var_os("PADNORM_TEST_PLUGIN_ENDPOINT"),
    ) {
        crate::plugins::run_test_worker(Path::new(&directory), &endpoint, output)?;
    }
    Ok(())
}
