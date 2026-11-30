#[test]
fn usbip_server_allocates_its_port_and_reports_occupied_addresses() {
    use std::net::TcpListener;
    use std::net::TcpStream;

    use padnorm_viiper::UsbIpServer;

    let library = padnorm_platform::virtual_usb::viiper_library().unwrap();
    let library_path =
        std::path::Path::new(env!("PADNORM_RUNTIME_DIR")).join(library.file_name().unwrap());
    // 使用当前构建部署的 VIIPER，只验证 TCP 绑定和释放。
    let server = unsafe { UsbIpServer::listen(&library_path, 0) }.unwrap();
    let port = server.local_port();
    let connected = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).is_ok();
    drop(server);
    assert_ne!(port, 0);
    assert!(connected);
    assert!(TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).is_ok());

    let occupied = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let result =
        unsafe { UsbIpServer::listen(&library_path, occupied.local_addr().unwrap().port()) };
    let error = result.err().unwrap();
    assert!(matches!(
        error
            .get_ref()
            .and_then(|error| error.downcast_ref::<padnorm_viiper::Error>()),
        Some(padnorm_viiper::Error::UsbIpStart(_))
    ));
}
