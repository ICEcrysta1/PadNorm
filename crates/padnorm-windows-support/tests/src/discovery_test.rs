#[test]
fn interface_instance_keeps_bluetooth_service_guid_and_usb_identity() {
    for (source, suffix, xinput) in [
        (
            "HID#VID_054C&PID_0DF2&MI_03#7&1234&0&0000",
            "#{4d1e55b2-f16f-11cf-88cb-001111000030}",
            false,
        ),
        (
            "HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002054c_PID&0df2#8&1234&1&0000",
            "#{4d1e55b2-f16f-11cf-88cb-001111000030}",
            false,
        ),
        (
            "HID#VID_2DC8&PID_6006#6&293e9e9e&1&0000",
            "#{4d1e55b2-f16f-11cf-88cb-001111000030}",
            false,
        ),
        (
            "USB#VID_045e&PID_028e#7&1234&0&2",
            "#{ec87f1e3-c13b-4100-b5f7-8b84d54260cb}",
            true,
        ),
    ] {
        let path = format!(r"\\?\{source}{suffix}");
        assert_eq!(
            super::interface_instance(&path).unwrap(),
            source.replace('#', "\\").to_ascii_uppercase()
        );
        assert_eq!(super::uses_xinput_slot(&path), xinput);
    }
    assert!(super::interface_instance(r"\\?\HID").is_err());
    assert!(super::interface_instance(r"HID#VID_054C&PID_0DF2#{guid}").is_err());
}

#[test]
fn xusb_slot_uses_the_driver_player_number() {
    for slot in 0..4 {
        assert_eq!(super::xusb_slot_from_led([3, 1, 6 + slot]), Some(slot));
    }
    for response in [[3, 1, 0], [3, 1, 5], [3, 1, 10], [2, 1, 7]] {
        assert_eq!(super::xusb_slot_from_led(response), None);
    }
}

#[test]
fn usbip_port_matches_only_the_requested_local_service_and_bus() {
    let mut record = [0; super::IMPORT_SIZE];
    record[..4].copy_from_slice(&7_i32.to_le_bytes());
    record[8..11].copy_from_slice(b"2-1");
    record[40..45].copy_from_slice(b"43210");
    record[72..81].copy_from_slice(b"localhost");
    assert_eq!(super::imported_port(&record, "43210", "2-1"), Some(7));
    assert_eq!(super::imported_port(&record, "4321", "2-1"), None);
    assert_eq!(super::imported_port(&record, "43210", "1-1"), None);
    record[72..81].copy_from_slice(b"elsewhere");
    assert_eq!(super::imported_port(&record, "43210", "2-1"), None);
}

#[test]
fn virtual_usbip_host_is_identified_by_driver_service() {
    use super::is_virtual_ancestor;

    let service = |name: &[u8; 11]| {
        Ok(std::array::from_fn(|index| {
            if index % 2 == 0 { name[index / 2] } else { 0 }
        }))
    };

    assert!(is_virtual_ancestor(r"ROOT\USB\0002", || {
        service(b"USBIP2_UDE\0")
    }));
    assert!(!is_virtual_ancestor(r"ROOT\USB\0002", || {
        service(b"OtherHost\0\0")
    }));
    assert!(!is_virtual_ancestor(r"PCI\VEN_8086&DEV_7A60\0", || {
        panic!("实体 PCI 主控不查询 USBip 服务")
    }));
}

#[test]
fn bluetooth_services_never_select_the_usb_adapter() {
    for id in [
        r"BTHENUM\{00001124-0000-1000-8000-00805F9B34FB}",
        r"BTHLEDEVICE\{00001812-0000-1000-8000-00805F9B34FB}",
    ] {
        assert!(super::bluetooth_node(id));
    }
    assert!(!super::bluetooth_node(r"USB\VID_045E&PID_028E"));
}
