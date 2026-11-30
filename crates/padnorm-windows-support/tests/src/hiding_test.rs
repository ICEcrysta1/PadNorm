use super::*;

#[test]
fn preparation_keeps_wireless_input_and_attaches_xbox_output_first() {
    for (xbox, wireless, expected, reopens) in [
        (true, false, PreparationMode::OutputFirst, true),
        (true, true, PreparationMode::OutputFirst, true),
        (false, false, PreparationMode::Reconnect, true),
        (false, true, PreparationMode::KeepConnection, false),
    ] {
        let preparation =
            Preparation::for_device(r"\\?\HID#fixture#{guid}", xbox, wireless).unwrap();
        assert_eq!(preparation.mode, expected);
        assert_eq!(preparation.reopens_input(), reopens);
    }
}

#[test]
fn lease_restoration_keeps_retained_and_external_entries() {
    let before = Snapshot {
        whitelist: Vec::new(),
        blacklist: Vec::new(),
        active: false,
        inverse: false,
    };
    let plan = GuardianPlan {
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
