#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

include!("../build.rs");

use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

#[cfg(windows)]
use viiper_preparation::viiper_state_current;

fn sync_runtime(source: &Path, destination: &Path) -> io::Result<()> {
    let mut files = BTreeMap::new();
    collect_files(source, source, &mut files)?;
    sync_files(
        &files,
        destination,
        &destination.with_extension("inputs"),
        false,
    )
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
    fs::create_dir(root.join("source/licenses")).unwrap();
    fs::write(root.join("source/licenses/text.txt"), b"license").unwrap();
    fs::create_dir(output.join("config")).unwrap();
    fs::write(output.join("config/settings.yaml"), b"user").unwrap();
    fs::write(output.join(MANIFEST), "old.dll\nmissing.dll\npadnorm.exe\n").unwrap();
    sync_runtime(&root.join("source"), &output).unwrap();
    assert_eq!(fs::read(output.join("current.dll")).unwrap(), b"new");
    assert_eq!(
        fs::read(output.join("licenses/text.txt")).unwrap(),
        b"license"
    );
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
    // 等长覆盖仍需按内容修复，丢失的资源也应由源文件恢复。
    let library = output.join("current.dll");
    fs::write(&library, b"bad").unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&library)
        .unwrap()
        .set_modified(modified + std::time::Duration::from_secs(1))
        .unwrap();
    sync_runtime(&root.join("source"), &output).unwrap();
    assert_eq!(fs::read(&library).unwrap(), b"new");
    fs::remove_file(&library).unwrap();
    sync_runtime(&root.join("source"), &output).unwrap();
    assert_eq!(fs::read(&library).unwrap(), b"new");
    cleanup(&root);
}

#[test]
fn native_preparation_reuses_outputs_and_recovers_stale_or_missing_files() {
    let root = fixture();
    let input = root.join("source/current.dll");
    let output = root.join("output/current.dll");
    let stamp = root.join("prepare.inputs");
    let prepare = || fs::copy(&input, &output).map(drop);
    prepare_cached(&stamp, &[&input], &[&output], prepare).unwrap();
    prepare_cached(&stamp, &[&input], &[&output], || panic!("已有产物无需重建")).unwrap();
    fs::write(&input, b"updated").unwrap();
    prepare_cached(&stamp, &[&input], &[&output], prepare).unwrap();
    assert_eq!(fs::read(&output).unwrap(), b"updated");
    fs::remove_file(&output).unwrap();
    prepare_cached(&stamp, &[&input], &[&output], prepare).unwrap();
    assert_eq!(fs::read(&output).unwrap(), b"updated");
    cleanup(&root);
}

#[cfg(windows)]
#[test]
fn viiper_reuses_only_complete_state_for_current_inputs_and_output_directory() {
    use std::os::windows::fs::MetadataExt;

    let root = fixture();
    let script = root.join("source/current.dll");
    let compiler = root.join("source/compiler.exe");
    let output = root.join("output");
    let library = output.join("current.dll");
    let stamp = output.join("build.sha256");
    fs::write(&compiler, b"compiler").unwrap();
    fs::copy(&script, &library).unwrap();
    let mut state = format!("sha256\n{}\n", output.display());
    for path in [&script, &compiler, &library] {
        let metadata = fs::metadata(path).unwrap();
        writeln!(
            state,
            "{}\t{}:{}:{}",
            path.display(),
            metadata.len(),
            metadata.last_write_time(),
            metadata.creation_time()
        )
        .unwrap();
    }
    fs::write(&stamp, &state).unwrap();
    assert!(!viiper_state_current(&stamp, &script, &compiler).unwrap());
    state.push_str("end\n");
    fs::write(&stamp, &state).unwrap();
    assert!(viiper_state_current(&stamp, &script, &compiler).unwrap());
    assert!(!viiper_state_current(&stamp, &script, &root.join("source/other.exe")).unwrap());
    let other_stamp = root.join("outside/build.sha256");
    fs::write(&other_stamp, &state).unwrap();
    assert!(!viiper_state_current(&other_stamp, &script, &compiler).unwrap());
    fs::remove_file(library).unwrap();
    assert!(!viiper_state_current(&stamp, &script, &compiler).unwrap());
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
        "nested/./file.dll",
        "nested//file.dll",
        "nested\\file.dll",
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
    // 即使缓存的第一个输出缺失，也必须检查后续输出，才允许调用准备脚本。
    let cache_error = prepare_cached(
        &root.join("prepare.inputs"),
        &[&root.join("source/current.dll")],
        &[&output.join("missing.dll"), &linked.join("keep.dll")],
        || panic!("包含目录联接的路径必须在准备产物前拒绝"),
    )
    .unwrap_err();
    assert_eq!(cache_error.kind(), io::ErrorKind::InvalidData);
    #[cfg(windows)]
    {
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"])
            .arg(concat!(
                "$ErrorActionPreference = 'Stop'; . $env:PADNORM_TEST_PATH_RULES; ",
                "Assert-RuntimePath $env:PADNORM_TEST_PATH_MISSING; ",
                "try { Assert-RuntimePath $env:PADNORM_TEST_PATH_OUTPUT -Tree } ",
                "catch { if ($_.Exception.Message.Contains($env:PADNORM_TEST_PATH_LINK)) { exit 0 }; throw }; ",
                "exit 1"
            ))
            .env(
                "PADNORM_TEST_PATH_RULES",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/runtime_paths.ps1"),
            )
            .env("PADNORM_TEST_PATH_MISSING", output.join("missing/file.dll"))
            .env("PADNORM_TEST_PATH_OUTPUT", &output)
            .env("PADNORM_TEST_PATH_LINK", &linked)
            .output()
            .unwrap();
        assert!(status.status.success(), "{status:?}");
    }
    assert_eq!(fs::read(root.join("outside/keep.dll")).unwrap(), b"keep");
    #[cfg(windows)]
    fs::remove_dir(linked).unwrap();
    #[cfg(unix)]
    fs::remove_file(linked).unwrap();
    cleanup(&root);
}
