#[test]
fn usbip_server_allocates_its_port_and_reports_occupied_addresses() {
    let library = padnorm_platform::virtual_usb::viiper_library().unwrap();
    let library_path =
        std::path::Path::new(env!("PADNORM_RUNTIME_DIR")).join(library.file_name().unwrap());
    // 测试入口使用本次构建部署的库。
    unsafe { padnorm_viiper::test_support::assert_listener_lifecycle(&library_path) }.unwrap();
}
