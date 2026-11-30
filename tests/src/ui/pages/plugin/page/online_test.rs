use super::newer;

#[test]
fn updates_compare_numeric_versions_without_offering_downgrades() {
    assert!(newer("0.10.0", "0.9.0"));
    assert!(!newer("0.9.0", "0.10.0"));
    assert!(!newer("0.1", "0.1.0"));
    assert!(!newer("0.1.0", "0.1.0"));
    assert!(!newer("preview", "0.1.0"));
}
