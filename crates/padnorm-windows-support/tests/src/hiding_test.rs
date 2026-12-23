use super::*;

#[test]
fn only_non_bluetooth_xinput_takes_the_slot_before_reopening_input() {
    use Connection::Wired;
    use Connection::Wireless;

    let xusb = r"\\?\USB#fixture#{ec87f1e3-c13b-4100-b5f7-8b84d54260cb}";
    let bluetooth = r"\\?\HID#fixture#{ec87f1e3-c13b-4100-b5f7-8b84d54260cb}";
    let hid = r"\\?\HID#fixture#{guid}";
    for (id, is_bluetooth, connection, expected) in [
        (xusb, false, None, Transport::Xusb),
        (xusb, false, Some(Wired), Transport::Xusb),
        (xusb, false, Some(Wireless), Transport::Xusb),
        (bluetooth, true, Some(Wireless), Transport::Wireless),
        (bluetooth, true, Some(Wired), Transport::Wireless),
        (hid, false, Some(Wired), Transport::Usb),
        (hid, false, Some(Wireless), Transport::Wireless),
    ] {
        let transport = Transport::from_interface(id, is_bluetooth, connection);
        assert_eq!(transport, expected);
        assert_eq!(transport.output_first(OutputKind::Xbox360), id == xusb);
        assert!(!transport.output_first(OutputKind::DualSense));
    }
}

#[test]
fn suspend_events_are_independent_of_a_timed_out_task() -> io::Result<()> {
    for role in ["SuspendUsb.ready", "SuspendUsb.resume"] {
        let (old_name, parent) = Handle::task_event(role)?;
        let child = Handle::open_event(&old_name, SYNCHRONIZATION_SYNCHRONIZE)?;
        parent.signal()?;
        drop(parent);
        assert!(Handle::create_event(&old_name)?.is_none());
        let (name, current) = Handle::task_event(role)?;
        assert_ne!(name, old_name);
        assert!(!current.signaled()?);
        assert!(child.signaled()?);
        Handle::open_event(&name, EVENT_MODIFY_STATE)?.signal()?;
        assert!(current.signaled()?);
    }
    Ok(())
}

#[test]
fn interrupted_guardian_leaves_restore_pending_until_success() -> io::Result<()> {
    let (name, parent) = Handle::task_event("HidHide.armed")?;
    let guardian = Handle::open_event(&name, SYNCHRONIZATION_SYNCHRONIZE | EVENT_MODIFY_STATE)?;
    restore_armed(&parent, || panic!("未改动驱动时不应恢复"))?;
    parent.signal()?;
    assert!(restore_armed(&guardian, || Err(io::ErrorKind::Interrupted.into())).is_err());
    drop(guardian);
    assert!(parent.signaled()?);
    restore_armed(&parent, || Ok(()))?;
    assert!(!parent.signaled()?);
    restore_armed(&parent, || panic!("恢复完成后不能重复清理"))?;
    Ok(())
}

#[test]
fn lease_restoration_keeps_retained_and_external_entries() {
    let before = Snapshot {
        whitelist: Vec::new(),
        blacklist: Vec::new(),
        active: false,
        inverse: false,
    };
    let mut plan = GuardianPlan {
        parent_pid: std::process::id(),
        stop_event: String::new(),
        armed_event: String::new(),
        refresh_event: String::new(),
        refreshed_event: String::new(),
        device_instance_id: "lease-device".into(),
        instance_ids: vec!["lease-device".into()],
        executable: "application".into(),
        before: before.clone(),
    };
    let current = Snapshot {
        whitelist: vec![plan.executable.clone()],
        blacklist: plan.instance_ids.clone(),
        active: true,
        inverse: false,
    };
    assert!(current.confirms(&plan.executable, &plan.instance_ids));
    for invalid in [
        Snapshot {
            active: false,
            ..current.clone()
        },
        Snapshot {
            inverse: true,
            ..current.clone()
        },
        Snapshot {
            whitelist: vec![],
            ..current.clone()
        },
        Snapshot {
            blacklist: vec![],
            ..current.clone()
        },
    ] {
        assert!(!invalid.confirms(&plan.executable, &plan.instance_ids));
    }
    assert!(!current.confirms(&plan.executable, &[]));
    let mut owned = OwnedEntries::default();
    assert!(
        plan.reconcile(Persistence::Read, plan.instance_ids.clone(), &mut owned)
            .is_empty()
    );
    let retained = plan.reconcile(Persistence::Save, plan.instance_ids.clone(), &mut owned);
    assert_eq!(retained, plan.instance_ids);
    assert_eq!(owned.hidden_devices, plan.instance_ids);
    assert_eq!(
        owned.allowed_clients,
        std::slice::from_ref(&plan.executable)
    );
    assert!(owned.owns_activation);
    assert_eq!(
        plan.reconcile(Persistence::Read, plan.instance_ids.clone(), &mut owned),
        retained
    );
    assert_eq!(
        restored_snapshot(&plan, current.clone(), &plan.instance_ids),
        current
    );
    // 持久状态读取失败时仍用原快照归还本租约的条目。
    assert_eq!(restored_snapshot(&plan, current.clone(), &[]), before);
    let mut changed = current;
    changed.blacklist.push("other-device".into());
    changed.whitelist.push("other-application".into());
    let restored = restored_snapshot(&plan, changed, &[]);
    assert_eq!(restored.blacklist, ["other-device"]);
    assert_eq!(restored.whitelist, ["other-application"]);
    assert!(restored.active);

    let hidden = r"HID\ALREADY-HIDDEN".to_owned();
    let new_hid = r"HID\NEW-INSTANCE".to_owned();
    let mut instances = plan.instance_ids.clone();
    instances.push(hidden.clone());
    plan.before.blacklist = vec![hidden.clone()];
    plan.before.active = true;
    assert!(plan.track_isolation(&instances));
    instances.push(new_hid);
    let initial = serde_saphyr::to_string(&plan).unwrap();
    let update = serde_saphyr::to_string(&instances).unwrap();
    let messages = format!("{initial}\0{update}\0{update}");
    let mut input = messages.as_bytes();
    let mut guardian: GuardianPlan = read_guardian_message(&mut input).unwrap();
    let batch: Vec<String> = read_guardian_message(&mut input).unwrap();
    merge_instances(&mut guardian.instance_ids, &batch);
    assert!(read_guardian_message::<Vec<String>>(&mut input).is_err());
    // 仅刷新名单无法收回已打开的新句柄。登记新实例供重新启动和最终释放使用。
    assert!(!plan.track_isolation(&instances));
    assert_eq!(plan.instance_ids, instances);
    assert_eq!(guardian.instance_ids, plan.instance_ids);
    let mut active = plan.before.clone();
    active.blacklist = instances;
    assert_eq!(restored_snapshot(&plan, active, &[]).blacklist, [hidden]);
}

#[test]
#[ignore = "需要本机HidHide；仅登记不存在的测试实例，并自动撤销"]
fn persistent_hiding_retains_offline_devices_and_restores_owned_entries() {
    use std::cell::RefCell;

    let _reservation = Handle::reserve().unwrap();
    let before = Driver::open().unwrap().snapshot().unwrap();
    #[derive(Default)]
    struct Cleanup(RefCell<OwnedEntries>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let state = self.0.get_mut();
            let _ = sync_persistent(&[], state.clone(), |entries| {
                state.clone_from(entries);
                Ok(())
            });
        }
    }
    let state = Cleanup::default();
    let sync = |desired: &[String]| {
        let current = state.0.borrow().clone();
        sync_persistent(desired, current, |entries| {
            state.0.borrow_mut().clone_from(entries);
            Ok(())
        })
        .unwrap()
    };
    let instances = vec![
        r"HID\VID_0000&PID_0000\PADNORM-PERSISTENCE-TEST".to_owned(),
        r"BTHENUM\PADNORM-PERSISTENCE-TEST".to_owned(),
    ];
    let applied = sync(&instances);
    assert_eq!(applied.hidden_devices, instances);
    let cloaked = Driver::open().unwrap().snapshot().unwrap();
    assert!(cloaked.active);
    assert!(instances.iter().all(|id| contains(&cloaked.blacklist, id)));
    assert_eq!(sync(&instances), applied);
    assert!(sync(&[]).hidden_devices.is_empty());
    assert_eq!(Driver::open().unwrap().snapshot().unwrap(), before);
}
