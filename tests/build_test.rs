#![cfg(any(windows, unix))]

include!("../crates/padnorm-viiper/upstream/preparation.rs");

#[test]
#[expect(clippy::disallowed_methods, reason = "构造目录链接拦截夹具")]
fn viiper_staging_rejects_a_linked_destination() {
    use padnorm_platform::filesystem::test_support;

    let root = env::temp_dir().join(format!("padnorm-build-stage-{}", std::process::id()));
    let outside = root.join("outside");
    let link = root.join("linked");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&outside).unwrap();
    let source = root.join("runtime.bin");
    let target = outside.join("runtime.bin");
    fs::write(&source, b"new").unwrap();
    fs::write(&target, b"outside").unwrap();
    test_support::create_directory_link(&outside, &link).unwrap();

    assert!(stage(&source, &link.join("runtime.bin")).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"outside");

    test_support::remove_directory_link(&link).unwrap();
    fs::remove_file(target).unwrap();
    fs::remove_dir(outside).unwrap();
    fs::remove_file(source).unwrap();
    fs::remove_dir(root).unwrap();
}
