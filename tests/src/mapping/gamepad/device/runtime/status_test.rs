use super::*;
use crate::mapping::gamepad::discovery::Connection;

#[test]
fn reenumeration_retries_only_after_a_new_physical_arrival() {
    let device = DeviceInfo {
        id: "xusb-controller".into(),
        arrival: 10,
        model: Some(crate::mapping::gamepad::device::models::DEVICES[2]),
        connection: Connection::Wired,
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

    status.refresh(Ok(vec![detected(20)]), None, &mut attempts);
    assert_eq!(status.devices[0].phase, failed.phase);
    status.refresh(Ok(Vec::new()), None, &mut attempts);
    assert!(status.devices.is_empty());
    assert!(attempts.contains_key(&device.id));
    status.refresh(Ok(vec![detected(40)]), None, &mut attempts);
    assert!(!attempts.contains_key(&device.id));
    assert_eq!(status.devices[0].phase, Phase::Released);
}
