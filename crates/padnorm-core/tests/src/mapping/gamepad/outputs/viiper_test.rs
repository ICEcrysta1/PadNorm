#[test]
fn viiper_opens_every_output_offline_and_reports_occupied_ports() {
    use padnorm_viiper::test_support;

    unsafe { test_support::assert_listener_lifecycle(test_support::built_library()) }.unwrap();
}
