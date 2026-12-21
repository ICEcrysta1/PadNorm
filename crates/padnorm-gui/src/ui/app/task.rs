//! 界面后台任务的有序消息与操作状态。

use std::io;
use std::time::Duration;

use iced_controls::runtime::Task;
use iced_controls::runtime::futures::StreamExt;
use padnorm_core::files::background::Background;
use padnorm_message::Text;

#[expect(
    clippy::disallowed_methods,
    reason = "界面后台任务共用有序的进度和完成消息流"
)]
pub(in crate::ui) fn background_task<T: Send + 'static, Message: Send + 'static>(
    policy: Background,
    work: impl FnOnce(&(dyn Fn(Message) + Sync)) -> io::Result<T> + Send + 'static,
    done: impl FnOnce(Result<T, Text>) -> Message + Send + 'static,
) -> Task<Message> {
    Task::stream(background_messages(policy, work, done))
}

fn background_messages<T: Send + 'static, Message: Send + 'static>(
    policy: Background,
    work: impl FnOnce(&(dyn Fn(Message) + Sync)) -> io::Result<T> + Send + 'static,
    done: impl FnOnce(Result<T, Text>) -> Message + Send + 'static,
) -> impl iced_controls::runtime::futures::Stream<Item = Message> {
    use iced_controls::runtime::futures::stream;
    let (completion, updates) = tokio::sync::mpsc::channel(16);
    let progress = completion.clone();
    let result = policy.run(move || {
        work(&|message| {
            let _ = progress.blocking_send(message);
        })
    });
    let updates = stream::unfold(updates, |mut updates| async move {
        updates.recv().await.map(|message| (message, updates))
    });
    let run = stream::once(async move {
        // 后台工作返回时进度均已入队，完成消息只追加到同一条有界队列。
        let _ = completion.send(done(result.await)).await;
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
