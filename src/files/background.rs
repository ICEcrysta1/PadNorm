//! 后台配置任务、保存登记与应用退出时的等待。

use std::future::Future;
use std::io;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::PoisonError;

use padnorm_message::Text;

use crate::integrations::output::Category;
use crate::integrations::output::Output;

struct SaveState {
    pending: usize,
    closing: bool,
}

static SAVES: Mutex<SaveState> = Mutex::new(SaveState {
    pending: 0,
    closing: false,
});
static IDLE: Condvar = Condvar::new();

pub(crate) struct PendingSave(());

impl PendingSave {
    pub(crate) fn start() -> Self {
        SAVES.lock().unwrap_or_else(PoisonError::into_inner).pending += 1;
        Self(())
    }

    /// 刷新读盘也可能修复文件，关闭后停止开始新的刷新。
    fn refresh() -> Option<Self> {
        let mut state = SAVES.lock().unwrap_or_else(PoisonError::into_inner);
        if state.closing {
            return None;
        }
        state.pending += 1;
        Some(Self(()))
    }
}

impl Drop for PendingSave {
    fn drop(&mut self) {
        let mut state = SAVES.lock().unwrap_or_else(PoisonError::into_inner);
        state.pending -= 1;
        if state.pending == 0 {
            IDLE.notify_all();
        }
    }
}

/// 后台工作的关闭语义由实际影响决定，界面共用结果投递。
pub(crate) enum Background {
    Save(Category, Output),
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
    ) -> impl Future<Output = Result<T, Text>> {
        // 保存交给执行器之前即登记；退出等待不会漏掉尚未轮询的保存。
        let queued = matches!(self, Self::Save(..)).then(PendingSave::start);
        async move {
            let (pending, target) = match self {
                Self::Save(category, output) => (queued, Some((category, output))),
                Self::Refresh(delay) => {
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                    let guard = PendingSave::refresh()
                        .ok_or_else(|| Text::from(io::Error::from(io::ErrorKind::Interrupted)))?;
                    (Some(guard), None)
                }
                Self::Detached => (None, None),
            };
            let report = |target: &Option<(Category, Output)>, message: Text| {
                if let Some((category, output)) = target {
                    output.error(*category, message.clone());
                }
                message
            };
            // 放在阻塞线程内，异步任务被丢弃也会等实际写入结束。
            let pending = pending.map(Arc::new);
            let worker = pending.clone();
            let worker_target = target.clone();
            tokio::task::spawn_blocking(move || {
                let _pending = worker;
                work().map_err(|error| {
                    report(&worker_target, crate::integrations::errors::to_text(&error))
                })
            })
            .await
            .map_err(|error| report(&target, Text::raw(error)))?
        }
    }
}

pub(crate) fn stop_refreshes() {
    SAVES.lock().unwrap_or_else(PoisonError::into_inner).closing = true;
}

pub(crate) fn wait_for_saves() {
    let state = SAVES.lock().unwrap_or_else(PoisonError::into_inner);
    drop(IDLE.wait_while(state, |state| state.pending != 0));
}

#[cfg(test)]
#[path = "../../tests/src/files/background_test.rs"]
mod tests;
