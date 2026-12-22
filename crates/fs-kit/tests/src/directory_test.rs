#![allow(clippy::disallowed_methods, reason = "直接构造和核对中断时的磁盘状态")]

use super::*;

#[test]
fn recovers_both_sides_of_the_directory_switch() {
    let base = std::env::temp_dir().join(format!("fs-kit-switch-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let root = base.join("items");
    let target = root.join("自定义名称");
    let work = workspace(&root).unwrap();
    let calls = std::cell::Cell::new(0);
    let on_remove = |path: &Path| {
        assert_eq!(path, target);
        calls.set(calls.get() + 1);
        if calls.get() == 1 {
            return Err(io::Error::other("清理关联记录失败"));
        }
        Ok(())
    };
    let recover = || recover_directories(&root, on_remove);
    recover().unwrap();
    assert!(!work.exists());
    let stage = |path: &Path| {
        fs::write(path.join("data"), "new")?;
        Ok(DirectoryChange::Replace)
    };
    assert!(matches!(
        change_directory(&target, stage, |previous| Ok(previous.is_none()), on_remove).unwrap(),
        (true, DirectoryRecovery::Clean)
    ));
    fs::write(target.join("data"), "old").unwrap();

    // 旧目录已移走，新目录还在暂存区。
    let pending = work.join("pending");
    fs::create_dir(&pending).unwrap();
    fs::create_dir(work.join("new")).unwrap();
    fs::rename(&target, pending.join("自定义名称")).unwrap();
    recover().unwrap();
    assert_eq!(fs::read(target.join("data")).unwrap(), b"old");
    assert!(!work.join("new").exists());

    // 校验期间另一进程不能把进行中的替换当作上次异常退出。
    let reject = |previous: Option<&Path>| {
        assert!(recover().is_err());
        assert_eq!(fs::read(previous.unwrap().join("data"))?, b"old");
        assert_eq!(fs::read(target.join("data"))?, b"new");
        Err::<(), _>(io::Error::other("校验未通过"))
    };
    let failure = change_directory(&target, stage, reject, on_remove);
    assert_eq!(failure.unwrap_err().to_string(), "校验未通过");
    assert_eq!(fs::read(target.join("data")).unwrap(), b"old");
    // 校验失败后，新目录无法移回已被占用的暂存路径。
    let block_rollback = |_: Option<&Path>| {
        fs::create_dir(work.join("new"))?;
        Err::<(), _>(io::Error::other("校验未通过"))
    };
    let failure = change_directory(&target, stage, block_rollback, on_remove).unwrap_err();
    assert!(matches!(
        failure.get_ref().and_then(|error| error.downcast_ref::<FileError>()),
        Some(FileError::DirectoryRollback { operation, rollback })
            if operation.to_string() == "校验未通过" && rollback.kind() == io::ErrorKind::AlreadyExists
    ));
    assert_eq!(fs::read(target.join("data")).unwrap(), b"new");
    fs::remove_dir(work.join("new")).unwrap();
    recover().unwrap();
    assert_eq!(fs::read(target.join("data")).unwrap(), b"old");

    // 让标记在提交后无法删除，同时验证校验结果和清理状态。
    let block_cleanup = |_: Option<&Path>| {
        fs::write(target.join(MARKER).join("busy"), "")?;
        Ok(42)
    };
    let result = change_directory(&target, stage, block_cleanup, on_remove);
    assert!(matches!(
        result.unwrap(),
        (42, DirectoryRecovery::CleanupPending(_))
    ));
    let committed = work.join("committed");
    let busy = committed.join("busy");
    assert!(matches!(
        recover().unwrap(),
        DirectoryRecovery::CleanupPending(_)
    ));
    assert!(committed.exists());
    assert_eq!(fs::read(target.join("data")).unwrap(), b"new");
    let blocked =
        |_: &Path| -> io::Result<DirectoryChange> { panic!("清理失败时不能开始暂存") };
    assert!(change_directory(&target, blocked, |_| Ok(()), on_remove).is_err());
    fs::remove_file(busy).unwrap();
    assert!(matches!(recover().unwrap(), DirectoryRecovery::Clean));
    assert_eq!(fs::read(target.join("data")).unwrap(), b"new");
    assert!(!committed.exists());

    let remove = |_: &Path| Ok(DirectoryChange::Remove);
    let reject_removal = |previous: Option<&Path>| {
        assert!(!target.exists());
        assert_eq!(fs::read(previous.unwrap().join("data"))?, b"new");
        Err::<(), _>(io::Error::other("原目录已变更"))
    };
    let rejected = change_directory(&target, remove, reject_removal, on_remove);
    assert_eq!(rejected.unwrap_err().to_string(), "原目录已变更");
    assert_eq!(fs::read(target.join("data")).unwrap(), b"new");
    assert_eq!(calls.get(), 0);
    let removed = change_directory(&target, remove, |old| Ok(old.is_some()), on_remove).unwrap();
    assert!(matches!(
        removed,
        (true, DirectoryRecovery::CleanupPending(_))
    ));
    assert_eq!(calls.get(), 1);
    assert!(!target.exists());
    fs::create_dir(&target).unwrap();
    fs::write(target.join("data"), "another").unwrap();
    assert!(matches!(recover().unwrap(), DirectoryRecovery::Clean));
    assert_eq!(calls.get(), 2);
    assert_eq!(fs::read(target.join("data")).unwrap(), b"another");
    fs::remove_dir_all(&target).unwrap();
    assert!(!target.exists() && !pending.exists() && !committed.exists());
    let missing = change_directory::<()>(&target, remove, |_| unreachable!(), on_remove);
    assert_eq!(missing.unwrap_err().kind(), io::ErrorKind::NotFound);

    // 外部目录没有暂存标记，不能因一份孤立记录而被移除。
    fs::create_dir(&target).unwrap();
    fs::write(target.join("data"), "new").unwrap();
    fs::create_dir_all(pending.join("自定义名称")).unwrap();
    assert!(recover().is_err());
    assert_eq!(calls.get(), 2);
    assert_eq!(fs::read(target.join("data")).unwrap(), b"new");
    assert!(pending.join("自定义名称").is_dir());
    fs::remove_dir_all(base).unwrap();
}
