//! 以同卷目录重命名切换整棵目录。进程中断后沿用普通失败的回滚流程。

use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use super::FileError;
use super::WriteMode;
use super::checked_target;
use super::save_file;

const MARKER: &str = ".fs-kit-pending";

/// 暂存完成后替换目标目录，或将现有目录移出并删除。
pub enum DirectoryChange {
    Replace,
    Remove,
}

/// 目录变更或恢复成功后的工作区状态。
#[derive(Debug)]
pub enum DirectoryRecovery {
    Clean,
    /// 变更已提交，旧备份或提交标记仍待清理。
    CleanupPending(io::Error),
}

impl DirectoryRecovery {
    fn require_clean(self) -> io::Result<()> {
        match self {
            Self::Clean => Ok(()),
            Self::CleanupPending(error) => Err(error),
        }
    }
}

// 工作区在被管理目录之外，避免被调用方当作正常子目录扫描。
fn workspace(root: &Path) -> io::Result<PathBuf> {
    let name = root.file_name().ok_or(FileError::MissingFilename)?;
    let parent = root.parent().ok_or(FileError::MissingFilename)?;
    let base = checked_target(Some(&parent.join(".")), Path::new(".fs-kit"))?;
    checked_target(Some(&base), Path::new(name))
}

#[allow(
    clippy::disallowed_methods,
    reason = "锁文件只创建一次，不截断或替换已加锁的文件"
)]
fn lock(work: &Path) -> io::Result<fs::File> {
    let file = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(checked_target(Some(work), Path::new("lock"))?)?;
    file.try_lock()?;
    Ok(file)
}

fn remove_directory(path: &Path) -> io::Result<()> {
    if path.try_exists()? {
        fs::remove_dir_all(path)?;
    }
    Ok(())
}

fn finish(pending: &Path, committed: &Path) -> io::Result<DirectoryRecovery> {
    if !fs::metadata(committed)?.is_dir() {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let cleanup = remove_directory(pending).and_then(|()| fs::remove_dir(committed));
    Ok(match cleanup {
        Ok(()) => DirectoryRecovery::Clean,
        Err(error) => DirectoryRecovery::CleanupPending(error),
    })
}

// pending 中唯一的条目直接使用原目录名，目录本身就是备份，空文件代表新装。
// 新目录移出后才会回滚旧目录，最后清理暂存。任一步中断均可重做。
fn recover(
    root: &Path,
    work: &Path,
    on_remove: &impl Fn(&Path) -> io::Result<()>,
) -> io::Result<DirectoryRecovery> {
    let staged = checked_target(Some(work), Path::new("new"))?;
    let pending = checked_target(Some(work), Path::new("pending"))?;
    let committed = checked_target(Some(work), Path::new("committed"))?;
    let removed = checked_target(Some(work), Path::new("removed"))?;
    if removed.try_exists()? {
        // 删除已提交。先清理关联记录，成功后才清除保留了原目录名的删除记录。
        let cleanup = (|| {
            let mut entries = fs::read_dir(&removed)?;
            if let Some(entry) = entries.next().transpose()? {
                if entries.next().transpose()?.is_some() || !entry.file_type()?.is_dir() {
                    return Err(io::Error::other("目录删除记录无效"));
                }
                on_remove(&checked_target(Some(root), Path::new(&entry.file_name()))?)?;
            }
            drop(entries);
            remove_directory(&removed)
        })();
        return Ok(
            cleanup.map_or_else(DirectoryRecovery::CleanupPending, |()| {
                DirectoryRecovery::Clean
            }),
        );
    }
    if committed.try_exists()? {
        // 已提交的备份可能只剩部分文件，不能再用于恢复。
        return finish(&pending, &committed);
    }
    if pending.try_exists()? {
        let mut entries = fs::read_dir(&pending)?;
        if let Some(entry) = entries.next().transpose()? {
            if entries.next().transpose()?.is_some() {
                return Err(io::Error::other("目录替换记录不唯一"));
            }
            let name = entry.file_name();
            let backup = checked_target(Some(&pending), Path::new(&name))?;
            let target = checked_target(Some(root), Path::new(&name))?;
            let old = fs::metadata(&backup)?;
            if !(old.is_dir() || old.is_file() && old.len() == 0) {
                return Err(io::Error::other("目录替换记录无效"));
            }
            if target.try_exists()? {
                // 不移动后来由外部创建的同名目录。
                if staged.try_exists()?
                    || !checked_target(Some(&target), Path::new(MARKER))?.is_dir()
                {
                    return Err(io::Error::from(io::ErrorKind::AlreadyExists));
                }
                fs::rename(&target, &staged)?;
            }
            if old.is_dir() {
                fs::rename(backup, target)?;
            } else {
                fs::remove_file(backup)?;
            }
        }
        drop(entries);
        fs::remove_dir(pending)?;
    }
    remove_directory(&staged)?;
    Ok(DirectoryRecovery::Clean)
}

/// 对 `root` 下的目录替换执行一次恢复。未完成回滚或无法确认提交状态时返回错误。
/// 仅已提交事务的清理失败会返回 [`DirectoryRecovery::CleanupPending`]。
pub fn recover_directories(
    root: &Path,
    on_remove: impl Fn(&Path) -> io::Result<()>,
) -> io::Result<DirectoryRecovery> {
    let work = workspace(root)?;
    if !work.try_exists()? {
        return Ok(DirectoryRecovery::Clean);
    }
    let _lock = lock(&work)?;
    recover(root, &work, &on_remove)
}

/// 在同卷暂存内容，删除时保留空暂存目录。切换后将实际移走的原目录交给 `validate`，新装时传 `None`。
/// 校验失败则回滚，提交前中断可调用 [`recover_directories`]。遇 [`FileError::DirectoryRollback`] 时须先恢复。
/// 同一父目录的操作互斥。保留同级 `.fs-kit/<父目录名>` 工作区和新目录顶层的 `.fs-kit-pending` 标记。
/// 删除提交后对原路径执行 `on_remove`，中断恢复时可能重复执行。
pub fn change_directory<T>(
    target: &Path,
    prepare: impl FnOnce(&Path) -> io::Result<DirectoryChange>,
    validate: impl FnOnce(Option<&Path>) -> io::Result<T>,
    on_remove: impl Fn(&Path) -> io::Result<()>,
) -> io::Result<(T, DirectoryRecovery)> {
    let root = target.parent().ok_or(FileError::MissingFilename)?;
    let name = Path::new(target.file_name().ok_or(FileError::MissingFilename)?);
    let work = workspace(root)?;
    fs::create_dir_all(&work)?;
    let _lock = lock(&work)?;
    recover(root, &work, &on_remove)?.require_clean()?;
    let staged = work.join("new");
    let pending = work.join("pending");
    let committed = work.join("committed");
    fs::create_dir(&staged)?;
    let result = (|| {
        let replace = matches!(prepare(&staged)?, DirectoryChange::Replace);
        if replace {
            fs::create_dir(checked_target(Some(&staged), Path::new(MARKER))?)?;
            fs::create_dir_all(root)?;
        }
        let target = checked_target(Some(root), name)?;
        fs::create_dir(&pending)?;
        let backup = checked_target(Some(&pending), name)?;
        let previous = if target.try_exists()? {
            if !target.is_dir() {
                return Err(io::Error::from(io::ErrorKind::NotADirectory));
            }
            fs::rename(&target, &backup)?;
            Some(backup.as_path())
        } else if replace {
            save_file(&backup, "", WriteMode::CreateNew)?;
            None
        } else {
            return Err(io::ErrorKind::NotFound.into());
        };
        if replace {
            fs::rename(checked_target(Some(&work), Path::new("new"))?, &target)?;
        }
        let value = validate(previous)?;
        // 以一次重命名提交，清理中断也不会把残缺的旧版恢复回去。
        if replace {
            fs::rename(
                checked_target(Some(&target), Path::new(MARKER))?,
                &committed,
            )?;
        } else {
            fs::remove_dir(checked_target(Some(&work), Path::new("new"))?)?;
            fs::rename(&pending, work.join("removed"))?;
        }
        Ok(value)
    })();
    match result {
        Ok(value) => {
            // 重命名已确认提交，即使此时无法读取提交标记，也只影响清理。
            let cleanup =
                recover(root, &work, &on_remove).unwrap_or_else(DirectoryRecovery::CleanupPending);
            Ok((value, cleanup))
        }
        Err(operation) => {
            match recover(root, &work, &on_remove).and_then(DirectoryRecovery::require_clean) {
                Ok(()) => Err(operation),
                Err(rollback) => Err(FileError::DirectoryRollback {
                    operation,
                    rollback,
                }
                .into()),
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/src/directory_test.rs"]
mod tests;
