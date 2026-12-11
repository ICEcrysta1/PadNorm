use super::*;
use crate::mapping::gamepad::discovery::Connection;

#[test]
fn reenumeration_retries_only_after_a_new_physical_arrival() {
    let device = DeviceInfo {
        id: "xusb-controller".into(),
        arrival: 10,
        model: crate::mapping::gamepad::device::models::DEVICES[2],
        connection: Connection::Wired,
        capabilities: Default::default(),
        can_takeover: true,
        name: "Xbox 360".into(),
    };
    let failed = DeviceStatus {
        info: device.clone(),
        battery: Battery::Unknown,
        phase: Phase::Failed(padnorm_message::message::err_device_xbox_capacity()),
        metrics: None,
    };
    let detected = |arrival| DeviceInfo {
        arrival,
        ..device.clone()
    };
    let (output, received) = Output::capture();
    let mut status = Status::new(output);
    status.devices.push(failed.clone());
    let mut attempts = BTreeMap::from([(device.id.clone(), 30)]);

    status.refresh(Ok(&[detected(20)]), None, &mut attempts, |_| {
        Battery::Percent(40)
    });
    assert_eq!(status.devices[0].phase, failed.phase);
    assert_eq!(status.devices[0].battery, Battery::Percent(40));
    assert!(matches!(
        received.try_recv().unwrap(),
        Event::Device(DeviceUpdate::Inventory(devices)) if devices == status.devices
    ));
    let metrics = Some(Metrics {
        frequency_hz: Some(120),
        mapping_time: None,
    });
    status.set_session(&device.id, Phase::Active, metrics);
    status.set_session(&device.id, Phase::Active, metrics);
    assert!(matches!(
        received.try_recv().unwrap(),
        Event::Device(DeviceUpdate::Session {
            id,
            phase: Phase::Active,
            metrics: current,
        }) if id == device.id && current == metrics
    ));
    status.set_battery(&device.id, Battery::NoBattery);
    status.set_battery(&device.id, Battery::NoBattery);
    assert!(matches!(
        received.try_recv().unwrap(),
        Event::Device(DeviceUpdate::Battery {
            id,
            battery: Battery::NoBattery,
        }) if id == device.id
    ));
    assert_eq!(status.devices[0].phase, Phase::Active);
    assert_eq!(status.devices[0].metrics, metrics);
    assert!(received.try_recv().is_err());
    status.refresh(Ok(&[]), None, &mut attempts, |_| Battery::Unknown);
    assert!(status.devices.is_empty());
    assert!(attempts.contains_key(&device.id));
    status.refresh(Ok(&[detected(40)]), None, &mut attempts, |_| {
        Battery::Percent(70)
    });
    assert!(!attempts.contains_key(&device.id));
    assert_eq!(status.devices[0].phase, Phase::Released);
    assert_eq!(status.devices[0].battery, Battery::Percent(70));
}

#[test]
fn battery_survives_takeover_reenumeration_but_not_a_new_connection() {
    let (output, received) = Output::capture();
    let mut status = Status::new(output);
    let mut device = DeviceInfo {
        id: "physical-controller".into(),
        arrival: 10,
        can_takeover: true,
        name: "Controller".into(),
        model: crate::mapping::gamepad::device::models::DEVICES[2],
        connection: Connection::Wired,
        capabilities: Default::default(),
    };
    let mut attempts = BTreeMap::from([(device.id.clone(), 30)]);
    status.refresh(
        Ok(std::slice::from_ref(&device)),
        None,
        &mut attempts,
        |_| Battery::Percent(40),
    );

    device.arrival = 20;
    status.refresh(
        Ok(std::slice::from_ref(&device)),
        Some(&device.id),
        &mut attempts,
        |_| Battery::Unknown,
    );
    assert_eq!(status.devices[0].battery, Battery::Percent(40));
    let _ = received.try_iter().count();
    status.set_battery(&device.id, Battery::Unknown);
    assert!(received.try_recv().is_err());
    status.set_battery(&device.id, Battery::NoBattery);
    assert_eq!(status.devices[0].battery, Battery::NoBattery);

    device.arrival = 40;
    status.refresh(Ok(&[device]), None, &mut attempts, |_| Battery::Unknown);
    assert_eq!(status.devices[0].battery, Battery::Unknown);
}

#[test]
fn discovery_error_updates_when_its_text_changes() {
    let (output, received) = Output::capture();
    let mut status = Status::new(output);
    let mut attempts = BTreeMap::new();
    for (message, expected) in [
        ("盘点设备第一次失败", 1),
        ("盘点设备第一次失败", 0),
        ("盘点设备第二次失败", 1),
    ] {
        status.refresh(
            Err(std::io::Error::other(message)),
            None,
            &mut attempts,
            |_| Battery::Unknown,
        );
        let events: Vec<_> = received.try_iter().collect();
        assert_eq!(events.len(), expected);
        assert!(events.iter().all(|event| matches!(
            event,
            Event::Notification(notification)
                if notification.category == Category::Device
                    && notification.message == Text::from(message)
        )));
    }
    assert_eq!(
        status.discovery_error,
        Some(Text::from("盘点设备第二次失败"))
    );
    status.refresh(Ok(&[]), None, &mut attempts, |_| Battery::Unknown);
    assert!(status.discovery_error.is_none());
    assert!(received.try_recv().is_err());
}
