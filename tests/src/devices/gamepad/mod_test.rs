#[test]
fn interface_instance_keeps_bluetooth_service_guid_and_usb_identity() {
    for (source, suffix) in [
        (
            "HID#VID_054C&PID_0DF2&MI_03#7&1234&0&0000",
            "#{4d1e55b2-f16f-11cf-88cb-001111000030}",
        ),
        (
            "HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002054c_PID&0df2#8&1234&1&0000",
            "#{4d1e55b2-f16f-11cf-88cb-001111000030}",
        ),
        (
            "USB#VID_045e&PID_028e#7&1234&0&2",
            "#{ec87f1e3-c13b-4100-b5f7-8b84d54260cb}",
        ),
    ] {
        let path = format!(r"\\?\{source}{suffix}");
        assert_eq!(
            super::interface_instance(&path).unwrap(),
            source.replace('#', "\\").to_ascii_uppercase()
        );
    }
    assert!(super::interface_instance(r"\\?\HID").is_err());
    assert!(super::interface_instance(r"HID#VID_054C&PID_0DF2#{guid}").is_err());
}

#[test]
fn usbip_server_allocates_its_port_and_reports_occupied_addresses() {
    use std::net::{TcpListener, TcpStream};

    let library_path = std::path::Path::new(env!("PADNORM_RUNTIME_DIR")).join("libVIIPER_raw.dll");
    let mut server = super::UsbIpServer::load(&library_path).unwrap();
    // 只验证 TCP 绑定和释放，不创建 USB 总线或设备。
    server.bind(0).unwrap();
    let port = server.port;
    let connected = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).is_ok();
    drop(server);
    assert_ne!(port, 0);
    assert!(connected);
    assert!(TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).is_ok());

    let occupied = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut server = super::UsbIpServer::load(&library_path).unwrap();
    assert!(server.bind(occupied.local_addr().unwrap().port()).is_err());
    assert_eq!(server.handle, 0);
}
