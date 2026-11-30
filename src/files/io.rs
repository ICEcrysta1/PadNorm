//! 配置与清单文本读写、条件落盘和后台文件操作。

use std::fs;
use std::future::Future;
use std::io;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::LazyLock;

use tokio::sync::watch;

use crate::i18n::display::error_at;
use crate::i18n::message;
use crate::messages;
use crate::messages::Category;

static FILE_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Copy, Default)]
struct SaveState {
    pending: usize,
    closing: bool,
}

static SAVES: LazyLock<watch::Sender<SaveState>> =
    LazyLock::new(|| watch::channel(SaveState::default()).0);

pub(crate) struct PendingSave(());

impl PendingSave {
    pub(crate) fn start() -> Self {
        SAVES.send_modify(|state| state.pending += 1);
        Self(())
    }

    /// 刷新读盘也可能修复文件，关闭后停止开始新的刷新。
    pub(crate) fn refresh() -> Option<Self> {
        SAVES
            .send_if_modified(|state| {
                if state.closing {
                    return false;
                }
                state.pending += 1;
                true
            })
            .then(|| Self(()))
    }
}

impl Drop for PendingSave {
    fn drop(&mut self) {
        SAVES.send_modify(|state| state.pending -= 1);
    }
}

/// 后台工作的关闭语义由实际影响决定，界面共用结果投递。
pub(crate) enum Background {
    Save(Category),
    Refresh(std::time::Duration),
    Detached,
}

impl Background {
    #[expect(
        clippy::disallowed_methods,
        reason = "后台阻塞工作与保存登记共用执行入口"
    )]
    pub(crate) fn run<T: Send + 'static>(
        self,
        work: impl FnOnce() -> io::Result<T> + Send + 'static,
    ) -> impl Future<Output = Result<T, String>> {
        // 保存交给执行器之前即登记；退出等待不会漏掉尚未轮询的保存。
        let queued = matches!(self, Self::Save(_)).then(PendingSave::start);
        async move {
            let (pending, category) = match self {
                Self::Save(category) => (queued, Some(category)),
                Self::Refresh(delay) => {
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                    let guard = PendingSave::refresh()
                        .ok_or_else(|| io::Error::from(io::ErrorKind::Interrupted).to_string())?;
                    (Some(guard), None)
                }
                Self::Detached => (None, None),
            };
            // 放在阻塞线程内，异步任务被丢弃也会等实际写入结束。
            let pending = pending.map(Arc::new);
            let worker = pending.clone();
            let result = tokio::task::spawn_blocking(move || {
                let _pending = worker;
                work().inspect_err(|error| {
                    if let Some(category) = category {
                        messages::error(category, error.to_string());
                    }
                })
            })
            .await
            .map_err(|error| {
                if let Some(category) = category {
                    messages::error(category, error.to_string());
                }
                error.to_string()
            })?;
            result.map_err(|error| error.to_string())
        }
    }
}

pub(crate) fn stop_refreshes() {
    SAVES.send_modify(|state| state.closing = true);
}

pub(crate) async fn wait_for_saves() {
    let _ = SAVES.subscribe().wait_for(|state| state.pending == 0).await;
}

#[derive(Clone, Copy)]
pub(crate) enum WriteMode<'a> {
    CreateNew,
    Overwrite,
    IfUnchanged(&'a str),
}

impl<'a> WriteMode<'a> {
    fn from_original(original: Option<&'a str>) -> Self {
        original.map_or(Self::CreateNew, Self::IfUnchanged)
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "统一读取文本并为原始 I/O 错误附加路径"
)]
pub(crate) fn read_text(path: &Path) -> io::Result<String> {
    fs::read_to_string(path).map_err(|error| error_at(path, error))
}

pub(crate) fn read_if_present(path: &Path) -> io::Result<Option<String>> {
    match read_text(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn create_if_missing(path: &Path, content: &str) -> io::Result<()> {
    match save_file(path, content, WriteMode::CreateNew) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

/// 三类配置（profile/settings/plugins）共用的唯一保存流程：读磁盘原文→解析（含抢救/
/// 兜底，由 parse 闭包决定）→应用修改→校验→IfUnchanged 原子写（缺失 CreateNew）。
/// 返回新值与落盘原文。各配置只提供类型相关的解析/修改闭包，不再各自实现读改写。
pub(crate) fn save_config<T>(
    path: &Path,
    parse: impl FnOnce(Option<&str>) -> io::Result<T>,
    mutate: impl FnOnce(&mut T) -> io::Result<()>,
    validate: impl FnOnce(&mut T) -> io::Result<()>,
    serialize: impl FnOnce(&T) -> io::Result<String>,
) -> io::Result<(T, String)> {
    let text = read_if_present(path)?;
    let mut value = parse(text.as_deref())?;
    mutate(&mut value)?;
    validate(&mut value)?;
    let content = serialize(&value)?;
    save_file(path, &content, WriteMode::from_original(text.as_deref()))?;
    Ok((value, content))
}

/// 三类配置共用的损坏/缺失修复写盘：IfUnchanged 条件写（缺失 CreateNew），失败重读
/// 区分并发修改（采纳磁盘新内容）与真 I/O 故障（报错），不静默覆盖也不谎报成功。
/// 返回修复后磁盘真实内容（成功为 last_good，并发修改为新内容）。
pub(crate) fn repair_file(
    path: &Path,
    corrupt: Option<&str>,
    last_good: &str,
) -> io::Result<String> {
    if let Err(error) = save_file(path, last_good, WriteMode::from_original(corrupt)) {
        return match read_text(path) {
            Ok(current) if corrupt != Some(current.as_str()) => Ok(current),
            _ => Err(error),
        };
    }
    Ok(last_good.to_owned())
}

/// 配置文件统一写盘入口；串行完成原文检查和替换，首次创建保留排他语义。
pub(crate) fn save_file(path: &Path, content: &str, mode: WriteMode<'_>) -> io::Result<()> {
    let _write = FILE_WRITE
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?;
    write_file(path, mode, |file| file.write_all(content.as_bytes()))
}

/// 将流直接写入同目录临时文件，完成后替换目标，不占用配置写锁。
pub(crate) fn save_stream(path: &Path, mut source: impl io::Read) -> io::Result<()> {
    write_file(path, WriteMode::Overwrite, |file| {
        io::copy(&mut source, file).map(|_| ())
    })
}

#[expect(
    clippy::disallowed_methods,
    reason = "统一写盘流程负责排他创建、同步和失败清理"
)]
fn write_file(
    path: &Path,
    mode: WriteMode<'_>,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::Ordering;

    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
    let filename = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            message::err_settings_missing_filename(),
        )
    })?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let create_new = matches!(mode, WriteMode::CreateNew);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    let (destination, mut file) = if create_new {
        (path.to_owned(), options.open(path)?)
    } else {
        loop {
            let name = format!(
                ".padnorm.{}.{}.tmp",
                std::process::id(),
                NEXT_FILE.fetch_add(1, Ordering::Relaxed),
            );
            if filename
                .to_str()
                .is_some_and(|filename| filename.eq_ignore_ascii_case(&name))
            {
                continue;
            }
            let temporary = path.with_file_name(name);
            match options.open(&temporary) {
                Ok(file) => break (temporary, file),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    };
    let result = (|| {
        write(&mut file)?;
        file.sync_all()?;
        drop(file);
        if create_new {
            return Ok(());
        }
        if let WriteMode::IfUnchanged(expected) = mode
            && read_text(path)? != expected
        {
            return Err(io::Error::other(message::err_settings_external_change()));
        }
        fs::rename(&destination, path)
    })();
    if let Err(error) = result {
        return crate::with_cleanup(
            Err(error),
            fs::remove_file(&destination),
            crate::Cleanup::FileWrite,
        );
    }
    result
}

#[cfg(test)]
#[path = "../../tests/src/files/io_test.rs"]
mod tests;
