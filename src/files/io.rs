//! 文件错误本地化与后台保存生命周期。

use std::future::Future;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::LazyLock;

use ::files::FileError;
pub(crate) use ::files::WriteMode;
use tokio::sync::watch;

use crate::i18n::display::error_at;
use crate::i18n::message;
use crate::messages;
use crate::messages::Category;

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

pub(crate) fn checked_target(root: Option<&Path>, relative: &Path) -> io::Result<PathBuf> {
    ::files::checked_target(root, relative).map_err(crate::i18n::paths::localize)
}

pub(crate) fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    ::files::read_bytes(path).map_err(localize)
}

pub(crate) fn read_text(path: &Path) -> io::Result<String> {
    ::files::read_text(path).map_err(localize)
}

pub(crate) fn read_if_present(path: &Path) -> io::Result<Option<String>> {
    ::files::read_if_present(path).map_err(localize)
}

pub(crate) fn create_if_missing(path: &Path, content: &str) -> io::Result<()> {
    ::files::create_if_missing(path, content).map_err(localize)
}

pub(crate) fn save_config<T>(
    path: &Path,
    parse: impl FnOnce(Option<&str>) -> io::Result<T>,
    mutate: impl FnOnce(&mut T) -> io::Result<()>,
    validate: impl FnOnce(&mut T) -> io::Result<()>,
    serialize: impl FnOnce(&T) -> io::Result<String>,
) -> io::Result<(T, String)> {
    ::files::save_config(path, parse, mutate, validate, serialize).map_err(localize)
}

pub(crate) fn repair_file(
    path: &Path,
    original: Option<&str>,
    replacement: &str,
) -> io::Result<String> {
    ::files::repair_file(path, original, replacement).map_err(localize)
}

pub(crate) fn save_file(path: &Path, content: &str, mode: WriteMode<'_>) -> io::Result<()> {
    ::files::save_file(path, content, mode).map_err(localize)
}

pub(crate) fn save_stream(path: &Path, source: impl io::Read) -> io::Result<()> {
    ::files::save_stream(path, source).map_err(localize)
}

fn localize(error: io::Error) -> io::Error {
    let kind = error.kind();
    match error.downcast::<FileError>() {
        Ok(FileError::Read { path, source }) => error_at(&path, source),
        Ok(FileError::MissingFilename) => {
            io::Error::new(kind, message::err_settings_missing_filename())
        }
        Ok(FileError::Changed) => io::Error::new(kind, message::err_settings_external_change()),
        Ok(FileError::Cleanup { operation, cleanup }) => crate::CleanupError::after_failure(
            localize(operation),
            Err(cleanup),
            crate::Cleanup::FileWrite,
        ),
        Err(error) => error,
    }
}

#[cfg(test)]
#[path = "../../tests/src/files/io_test.rs"]
mod tests;
