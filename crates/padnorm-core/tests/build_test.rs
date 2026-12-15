#![cfg(any(windows, unix))]

use std::env;
use std::fs;
use std::path::Path;

use fs_kit::PathError;
use fs_kit::copy_if_changed;
use padnorm_platform::filesystem::test_support;

#[test]
#[expect(clippy::disallowed_methods, reason = "构造目录链接拦截夹具")]
fn staging_rejects_a_linked_destination() {
    let root = env::temp_dir().join(format!("padnorm-build-stage-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let outside = root.join("outside");
    let link = root.join("linked");
    let relative = Path::new("runtime.bin");
    let source = root.join(relative);
    let target = outside.join(relative);
    fs::write(&source, b"outside").unwrap();
    copy_if_changed(&source, &outside, relative).unwrap();
    fs::write(&source, b"new").unwrap();
    test_support::create_directory_link(&outside, &link).unwrap();

    let error = copy_if_changed(&source, &link, relative).unwrap_err();
    assert!(matches!(error.downcast::<PathError>(), Ok(PathError::Link(path)) if path == link));
    assert_eq!(fs::read(&target).unwrap(), b"outside");

    test_support::remove_directory_link(&link).unwrap();
    fs::remove_file(target).unwrap();
    fs::remove_dir(outside).unwrap();
    fs::remove_file(source).unwrap();
    fs::remove_dir(root).unwrap();
}
