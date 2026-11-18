include!("../build.rs");

use std::sync::atomic::{AtomicUsize, Ordering};

fn sync_runtime(source: &Path, destination: &Path) -> io::Result<()> {
    let mut files = BTreeMap::new();
    collect_files(source, source, &mut files)?;
    sync_files(&files, destination, false)
}

fn fixture() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = env::temp_dir().join(format!(
        "padnorm-runtime-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    for directory in ["source", "output", "outside"] {
        fs::create_dir(root.join(directory)).unwrap();
    }
    fs::write(root.join("source/current.dll"), b"new").unwrap();
    root
}

fn cleanup(root: &Path) {
    assert!(
        root.canonicalize()
            .unwrap()
            .starts_with(env::temp_dir().canonicalize().unwrap())
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn replaces_resources_and_only_removes_manifest_entries() {
    let root = fixture();
    let output = root.join("output");
    fs::write(output.join("current.dll"), b"old").unwrap();
    fs::write(output.join("old.dll"), b"old").unwrap();
    fs::write(output.join("user.dll"), b"user").unwrap();
    fs::write(output.join("padnorm.exe"), b"program").unwrap();
    fs::create_dir(output.join("config")).unwrap();
    fs::write(output.join("config/settings.yaml"), b"user").unwrap();
    fs::write(output.join(MANIFEST), "old.dll\nmissing.dll\npadnorm.exe\n").unwrap();
    sync_runtime(&root.join("source"), &output).unwrap();
    assert_eq!(fs::read(output.join("current.dll")).unwrap(), b"new");
    assert!(!output.join("old.dll").exists());
    assert_eq!(fs::read(output.join("user.dll")).unwrap(), b"user");
    assert_eq!(fs::read(output.join("padnorm.exe")).unwrap(), b"program");
    assert_eq!(
        fs::read(output.join("config/settings.yaml")).unwrap(),
        b"user"
    );
    let modified = fs::metadata(output.join("current.dll"))
        .unwrap()
        .modified()
        .unwrap();
    sync_runtime(&root.join("source"), &output).unwrap();
    assert_eq!(
        fs::metadata(output.join("current.dll"))
            .unwrap()
            .modified()
            .unwrap(),
        modified
    );
    cleanup(&root);
}

#[test]
fn rejects_escaping_manifest_before_changing_any_files() {
    let root = fixture();
    let output = root.join("output");
    fs::write(root.join("outside/keep.dll"), b"keep").unwrap();
    for invalid in [
        "../outside/keep.dll",
        "C:/outside.dll",
        "config/settings.yaml",
        "file.dll:stream",
    ] {
        fs::write(output.join(MANIFEST), invalid).unwrap();
        assert!(sync_runtime(&root.join("source"), &output).is_err());
        assert!(!output.join("current.dll").exists());
        assert_eq!(fs::read(root.join("outside/keep.dll")).unwrap(), b"keep");
    }
    cleanup(&root);
}

#[test]
fn rejects_linked_parent_without_removing_outside_file() {
    let root = fixture();
    let output = root.join("output");
    let linked = output.join("linked");
    fs::write(root.join("outside/keep.dll"), b"keep").unwrap();
    #[cfg(windows)]
    assert!(
        Command::new("cmd.exe")
            .args(["/C", "mklink", "/J"])
            .arg(&linked)
            .arg(root.join("outside"))
            .output()
            .unwrap()
            .status
            .success()
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("outside"), &linked).unwrap();
    fs::write(output.join(MANIFEST), "linked/keep.dll\n").unwrap();
    assert!(sync_runtime(&root.join("source"), &output).is_err());
    assert_eq!(fs::read(root.join("outside/keep.dll")).unwrap(), b"keep");
    #[cfg(windows)]
    fs::remove_dir(linked).unwrap();
    #[cfg(unix)]
    fs::remove_file(linked).unwrap();
    cleanup(&root);
}
