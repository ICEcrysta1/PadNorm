#[test]
fn usbip_server_allocates_its_port_and_reports_occupied_addresses() {
    use std::net::TcpListener;
    use std::net::TcpStream;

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
