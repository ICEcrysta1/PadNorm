use super::*;
use crate::mapping::gamepad::discovery::Connection;

#[test]
fn reenumeration_retries_only_after_a_new_physical_arrival() {
    let device = DeviceInfo {
        id: "xusb-controller".into(),
        arrival: 10,
        model: Some(crate::mapping::gamepad::device::models::DEVICES[2]),
        connection: Connection::Wired,
        capabilities: Default::default(),
        can_takeover: true,
        name: "Xbox 360".into(),
    };
    let failed = DeviceStatus {
        info: device.clone(),
        phase: Phase::Failed("虚拟设备初始化失败".into()),
        metrics: None,
    };
    let detected = |arrival| DeviceInfo {
        arrival,
        ..device.clone()
    };
    let mut status = Status {
        devices: vec![failed.clone()],
        ..Status::default()
    };
    let mut attempts = BTreeMap::from([(device.id.clone(), 30)]);

    status.refresh(Ok(&[detected(20)]), None, &mut attempts);
    assert_eq!(status.devices[0].phase, failed.phase);
    status.refresh(Ok(&[]), None, &mut attempts);
    assert!(status.devices.is_empty());
    assert!(attempts.contains_key(&device.id));
    status.refresh(Ok(&[detected(40)]), None, &mut attempts);
    assert!(!attempts.contains_key(&device.id));
    assert_eq!(status.devices[0].phase, Phase::Released);
}

#[test]
fn discovery_error_updates_when_its_text_changes() {
    let mut status = Status::default();
    let mut attempts = BTreeMap::new();
    assert!(status.refresh(
        Err(std::io::Error::other("第一次失败")),
        None,
        &mut attempts
    ));
    assert!(!status.refresh(
        Err(std::io::Error::other("第一次失败")),
        None,
        &mut attempts
    ));
    assert!(status.refresh(
        Err(std::io::Error::other("第二次失败")),
        None,
        &mut attempts
    ));
    assert_eq!(status.discovery_error.as_deref(), Some("第二次失败"));
    assert!(status.refresh(Ok(&[]), None, &mut attempts));
    assert!(status.discovery_error.is_none());
}
