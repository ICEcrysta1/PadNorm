//! GUI 测试使用公开入口准备配置与收集事件。

use std::path::Path;
use std::sync::mpsc;

use padnorm_core::files::catalog::Snapshot;
use padnorm_core::integrations::output::Event;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::settings::profile::Profile;

pub(super) fn default_snapshot(directory: &Path, device: &'static DeviceDefinition) -> Snapshot {
    let path = directory.join(device.id).join("default.yaml");
    fs_kit::read_or_create_text(&path, || Profile::default().to_yaml()).unwrap();
    Snapshot::read(directory, device).unwrap()
}

pub(super) fn capture_output() -> (Output, mpsc::Receiver<Event>) {
    let (sender, receiver) = mpsc::channel();
    let output = Output::new(move |event| {
        let _ = sender.send(event);
    });
    (output, receiver)
}
