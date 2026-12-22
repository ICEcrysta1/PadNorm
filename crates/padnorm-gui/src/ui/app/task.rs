//! 界面后台任务的有序消息与操作状态。

use std::io;
use std::time::Duration;

use iced_controls::runtime::Task;
use iced_controls::runtime::futures::StreamExt;
use padnorm_core::files::background::Background;
use padnorm_message::Text;
use tokio::sync::mpsc;

#[expect(clippy::disallowed_methods, reason = "单次后台任务直接交付完成结果")]
pub(in crate::ui) fn background_task<T: Send + 'static, Message: Send + 'static>(
    policy: Background,
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
    done: impl FnOnce(Result<T, Text>) -> Message + Send + 'static,
) -> Task<Message> {
    Task::perform(policy.run(work), done)
}

#[expect(
    clippy::disallowed_methods,
    reason = "界面后台任务共用有序的进度和完成消息流"
)]
pub(in crate::ui) fn progress_task<T: Send + 'static, Message: Send + 'static>(
    work: impl FnOnce(&(dyn Fn(Message) + Sync)) -> io::Result<T> + Send + 'static,
    done: impl FnOnce(Result<T, Text>) -> Message + Send + 'static,
) -> Task<Message> {
    Task::stream(background_messages(
        move |sender| work(&|message| {
            let _ = sender.blocking_send(message);
        }),
        move |result| Some(done(result)),
    ))
}

/// 仓库刷新和文件监视共用有界队列，取消订阅时工作线程可通过发送端感知。
pub(in crate::ui) fn background_messages<T: Send + 'static, Message: Send + 'static>(
    work: impl FnOnce(&mpsc::Sender<Message>) -> io::Result<T> + Send + 'static,
    done: impl FnOnce(Result<T, Text>) -> Option<Message> + Send + 'static,
) -> impl iced_controls::runtime::futures::Stream<Item = Message> {
    use iced_controls::runtime::futures::stream;
    let (completion, updates) = mpsc::channel(16);
    let progress = completion.clone();
    let result = Background::Detached.run(move || work(&progress));
    let updates = stream::unfold(updates, |mut updates| async move {
        updates.recv().await.map(|message| (message, updates))
    });
    let run = stream::once(async move {
        // 后台工作返回时进度均已入队，完成消息只追加到同一条有界队列。
        if let Some(message) = done(result.await) {
            let _ = completion.send(message).await;
        }
    })
    .filter_map(|()| std::future::ready(None));
    stream::select(updates, run)
}

/// 每个可独立运行的界面操作占一个槽位，直至完成消息在界面线程被接收。
#[derive(Clone, Copy, Default)]
pub(in crate::ui) enum Operation<Kind = ()> {
    #[default]
    Idle,
    Running(Kind),
}

impl<Kind> Operation<Kind> {
    pub(in crate::ui) fn running(&self) -> bool {
        self.active().is_some()
    }

    pub(in crate::ui) fn active(&self) -> Option<&Kind> {
        match self {
            Self::Idle => None,
            Self::Running(kind) => Some(kind),
        }
    }

    pub(in crate::ui) fn run<Message>(
        &mut self,
        kind: Kind,
        task: impl FnOnce() -> Task<Message>,
    ) -> Task<Message> {
        if self.running() {
            return Task::none();
        }
        *self = Self::Running(kind);
        task()
    }

    pub(in crate::ui) fn finish(&mut self) {
        *self = Self::Idle;
    }
}

pub(in crate::ui) fn next_retry_delay(delay: Duration) -> Duration {
    (delay * 2).clamp(Duration::from_secs(1), Duration::from_secs(30))
}

#[cfg(test)]
#[path = "../../../tests/src/ui/app/task_test.rs"]
mod tests;
