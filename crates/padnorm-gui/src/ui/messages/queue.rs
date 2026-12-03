//! Windows 弹窗队列的合并与退出排空。

use std::collections::VecDeque;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;

use padnorm_core::integrations::output::Notification;

use super::popup::show_batch;

#[derive(Default)]
struct Queue {
    items: VecDeque<Notification>,
    finished: bool,
}

#[derive(Default)]
pub(in crate::ui) struct Messages {
    queue: Mutex<Queue>,
    ready: Condvar,
}

impl Messages {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 队列内的相同通知合并为一条，避免连续弹出相同消息。
    pub(in crate::ui) fn push(&self, notification: Notification) {
        let mut queue = self.queue();
        if !queue.items.contains(&notification) {
            queue.items.push_back(notification);
        }
        drop(queue);
        self.ready.notify_one();
    }

    /// 独立线程显示弹窗，窗口和后台工作退出后等最后一批通知投递完成。
    pub(in crate::ui) fn with_consumer<T>(&self, run: impl FnOnce() -> T) -> T {
        std::thread::scope(|scope| {
            let consumer = scope.spawn(|| self.consume(|batch| show_batch(&batch)));
            let finish = Finish(self);
            let result = run();
            drop(finish);
            let _ = consumer.join();
            result
        })
    }

    fn consume(&self, mut display: impl FnMut(Vec<Notification>)) {
        loop {
            let mut queue = self
                .ready
                .wait_while(self.queue(), |queue| {
                    queue.items.is_empty() && !queue.finished
                })
                .unwrap_or_else(PoisonError::into_inner);
            if queue.items.is_empty() {
                return;
            }
            let batch = queue.items.drain(..).collect();
            drop(queue);
            display(batch);
        }
    }
}

/// 窗口运行异常退出时也唤醒消费线程，保证作用域可以结束。
struct Finish<'a>(&'a Messages);

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        self.0.queue().finished = true;
        self.0.ready.notify_one();
    }
}

#[cfg(test)]
#[path = "../../../tests/src/ui/messages/queue_test.rs"]
mod tests;
