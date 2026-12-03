//! GUI 测试使用公开入口准备配置与收集事件。

use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use padnorm_core::files::catalog::Snapshot;
use padnorm_core::integrations::output::Event;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::settings::profile::Layer;

pub(super) fn default_snapshot(directory: &Path, device: &'static DeviceDefinition) -> Snapshot {
    let path = directory.join(device.id).join("default.yaml");
    files::read_or_create_text(&path, || Ok("layers: [{}, {}, {}, {}]\n".into())).unwrap();
    Snapshot::read(directory, device).unwrap()
}

pub(super) fn default_layer(device: &'static DeviceDefinition) -> Layer {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let directory = std::env::temp_dir().join(format!(
        "padnorm-ui-layer-{}-{timestamp}-{sequence}",
        std::process::id(),
    ));
    let [layer, ..] = default_snapshot(&directory, device).profile.layers;
    std::fs::remove_dir_all(directory).unwrap();
    layer
}

pub(super) fn capture_output() -> (Output, mpsc::Receiver<Event>) {
    let (sender, receiver) = mpsc::channel();
    let output = Output::new(move |event| {
        let _ = sender.send(event);
    });
    (output, receiver)
}
