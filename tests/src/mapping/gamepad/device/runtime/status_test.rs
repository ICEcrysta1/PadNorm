use super::*;
use crate::mapping::gamepad::device::models::DEVICES;
use std::io;

#[test]
fn plugin_warning_history_stays_bounded_without_evicting_errors() {
    use padnorm_plugin_api::{Diagnostic, DiagnosticLevel};

    let mut status = Status::default();
    let error = Diagnostic {
        plugin: Some("first".into()),
        level: DiagnosticLevel::Error,
        message: "插件初始化失败".into(),
    };
    assert!(status.record_plugin_diagnostics([error.clone()]));
    for batch in 0..100 {
        let warnings = (batch * 100..(batch + 1) * 100).map(|index| Diagnostic {
            plugin: Some("first".into()),
            level: DiagnosticLevel::Warning,
            message: format!("警告计数 {index}"),
        });
        assert!(status.record_plugin_diagnostics(warnings));
        assert_eq!(status.plugin_diagnostics.len(), 65);
        assert_eq!(status.plugin_diagnostics[0], error);
    }
    assert_eq!(status.plugin_diagnostics[1].message, "警告计数 9936");
    assert_eq!(
        status.plugin_diagnostics.last().unwrap().message,
        "警告计数 9999"
    );
    // 当前历史中的重复消息不触发整份状态克隆和 UI 更新。
    assert!(!status.record_plugin_diagnostics(status.plugin_diagnostics.clone()));
    assert!(!status.record_plugin_diagnostics([]));
    let later_error = Diagnostic {
        plugin: Some("second".into()),
        level: DiagnosticLevel::Error,
        message: "另一个插件运行失败".into(),
    };
    assert!(status.record_plugin_diagnostics([
        later_error.clone(),
        Diagnostic {
            plugin: Some("first".into()),
            level: DiagnosticLevel::Warning,
            message: "新的警告".into(),
        }
    ]));
    assert_eq!(status.plugin_diagnostics.len(), 66);
    assert!(status.plugin_diagnostics.contains(&error));
    assert!(status.plugin_diagnostics.contains(&later_error));
    assert_eq!(status.plugin_diagnostics[1].message, "警告计数 9937");
    let warning = status.plugin_diagnostics.last().unwrap().clone();
    let other_source = Diagnostic {
        plugin: Some("second".into()),
        ..warning.clone()
    };
    assert!(status.record_plugin_diagnostics([other_source.clone()]));
    assert!(status.plugin_diagnostics.contains(&warning));
    assert!(status.plugin_diagnostics.contains(&other_source));
    assert_eq!(status.plugin_diagnostics.len(), 66);
}

#[test]
fn inventory_tracks_instances_and_keeps_only_the_active_hidden_device() {
    let first = DeviceStatus {
        id: "physical-one".into(),
        arrival: 1,
        model: DEVICES[0],
        transport: Transport::Bluetooth,
        phase: Phase::Active,
        metrics: None,
    };
    let second = DeviceStatus {
        id: "physical-two".into(),
        transport: Transport::Usb,
        phase: Phase::Released,
        ..first.clone()
    };
    let mut status = Status {
        devices: vec![first.clone(), second],
        ..Status::default()
    };
    let mut attempts = BTreeMap::new();
    assert!(status.refresh(
        Err(io::Error::other("枚举失败")),
        Some(&first.id),
        &mut attempts
    ));
    assert_eq!(status.devices.len(), 2);
    assert!(!status.refresh(
        Err(io::Error::other("枚举失败")),
        Some(&first.id),
        &mut attempts
    ));
    assert!(status.refresh(Ok(Vec::new()), Some(&first.id), &mut attempts));
    assert!(status.discovery_error.is_none());
    assert_eq!(status.devices, vec![first]);
    assert!(status.refresh(Ok(Vec::new()), None, &mut attempts));
    assert!(status.devices.is_empty());
}

#[test]
fn takeover_reenumeration_keeps_attempt_until_a_later_physical_connection() {
    let failed = DeviceStatus {
        id: "usb-controller".into(),
        arrival: 10,
        model: DEVICES[0],
        transport: Transport::Usb,
        phase: Phase::Failed("虚拟设备初始化失败".into()),
        metrics: None,
    };
    let mut status = Status {
        devices: vec![failed.clone()],
        ..Status::default()
    };
    // 接管在时间30结束，内部USB重枚举在时间20到达；旧快照可能更晚才进入设备线程。
    let mut attempts = BTreeMap::from([(failed.id.clone(), 30)]);
    let detected = |arrival| discovery::DeviceInstance {
        id: failed.id.clone(),
        arrival,
        model: failed.model,
        transport: failed.transport,
    };
    for arrival in [20, 10, 30] {
        status.refresh(Ok(vec![detected(arrival)]), None, &mut attempts);
        assert!(attempts.contains_key(&failed.id));
        assert_eq!(status.devices[0].phase, failed.phase);
    }
    status.refresh(Ok(Vec::new()), None, &mut attempts);
    assert!(attempts.contains_key(&failed.id));
    assert!(status.devices.is_empty());
    status.refresh(Err(io::Error::other("枚举失败")), None, &mut attempts);
    assert!(attempts.contains_key(&failed.id));
    status.refresh(Ok(vec![detected(40)]), None, &mut attempts);
    assert!(!attempts.contains_key(&failed.id));
    assert_eq!(status.devices[0].phase, Phase::Released);
}
