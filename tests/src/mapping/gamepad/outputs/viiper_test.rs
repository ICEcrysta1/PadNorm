#[test]
fn usbip_server_allocates_its_port_and_reports_occupied_addresses() {
    use padnorm_viiper::test_support;

    unsafe { test_support::assert_listener_lifecycle(test_support::built_library()) }.unwrap();
}
