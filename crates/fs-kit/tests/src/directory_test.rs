#![allow(clippy::disallowed_methods, reason = "直接构造和核对中断时的磁盘状态")]

use super::*;

#[test]
fn recovers_both_sides_of_the_directory_switch() {
    let base = std::env::temp_dir().join(format!("fs-kit-switch-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let root = base.join("items");
    let target = root.join("自定义名称");
    let work = workspace(&root).unwrap();
    recover_directories(&root).unwrap();
    assert!(!work.exists());
    let stage = |path: &Path| fs::write(path.join("data"), "new");
    assert!(matches!(
        replace_directory(&target, stage, || Ok(())).unwrap(),
        ((), DirectoryRecovery::Clean)
    ));
    fs::write(target.join("data"), "old").unwrap();

    // 旧目录已移走，新目录还在暂存区。
    let pending = work.join("pending");
    fs::create_dir(&pending).unwrap();
    fs::create_dir(work.join("new")).unwrap();
    fs::rename(&target, pending.join("自定义名称")).unwrap();
    recover_directories(&root).unwrap();
    assert_eq!(fs::read(target.join("data")).unwrap(), b"old");
    assert!(!work.join("new").exists());

    // 校验期间另一进程不能把进行中的替换当作上次异常退出。
    let failure = replace_directory(&target, stage, || {
        assert!(recover_directories(&root).is_err());
        assert_eq!(fs::read(target.join("data"))?, b"new");
        Err::<(), _>(io::Error::other("校验未通过"))
    });
    assert_eq!(failure.unwrap_err().to_string(), "校验未通过");
    assert_eq!(fs::read(target.join("data")).unwrap(), b"old");
    // 校验失败后，新目录无法移回已被占用的暂存路径。
    let failure = replace_directory(&target, stage, || {
        fs::create_dir(work.join("new"))?;
        Err::<(), _>(io::Error::other("校验未通过"))
    })
    .unwrap_err();
    assert!(matches!(
        failure.get_ref().and_then(|error| error.downcast_ref::<FileError>()),
        Some(FileError::DirectoryRollback { operation, rollback })
            if operation.to_string() == "校验未通过" && rollback.kind() == io::ErrorKind::AlreadyExists
    ));
    assert_eq!(fs::read(target.join("data")).unwrap(), b"new");
    fs::remove_dir(work.join("new")).unwrap();
    recover_directories(&root).unwrap();
    assert_eq!(fs::read(target.join("data")).unwrap(), b"old");

    // 让标记在提交后无法删除，同时验证校验结果和清理状态。
    let result = replace_directory(&target, stage, || {
        fs::write(target.join(MARKER).join("busy"), "")?;
        Ok(42)
    });
    assert!(matches!(
        result.unwrap(),
        (42, DirectoryRecovery::CleanupPending(_))
    ));
    let committed = work.join("committed");
    let busy = committed.join("busy");
    assert!(matches!(
        recover_directories(&root).unwrap(),
        DirectoryRecovery::CleanupPending(_)
    ));
    assert!(committed.exists());
    assert_eq!(fs::read(target.join("data")).unwrap(), b"new");
    assert!(replace_directory(&target, |_| panic!("清理失败时不能开始暂存"), || Ok(())).is_err());
    fs::remove_file(busy).unwrap();
    assert!(matches!(
        recover_directories(&root).unwrap(),
        DirectoryRecovery::Clean
    ));
    assert_eq!(fs::read(target.join("data")).unwrap(), b"new");
    assert!(!committed.exists());
    // 外部目录没有暂存标记，不能因一份孤立记录而被移除。
    fs::create_dir_all(pending.join("自定义名称")).unwrap();
    assert!(recover_directories(&root).is_err());
    assert_eq!(fs::read(target.join("data")).unwrap(), b"new");
    assert!(pending.join("自定义名称").is_dir());
    fs::remove_dir_all(base).unwrap();
}
