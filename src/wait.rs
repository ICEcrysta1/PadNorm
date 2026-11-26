//! 共用的同步重试、就绪探测与可中断等待。

use std::io;
use std::time::Duration;
use std::time::Instant;

/// 可中断等待的结束原因。操作错误由 `Result` 原样返回。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WaitOutcome<T> {
    Ready(T),
    TimedOut,
    Interrupted,
}

/// 等待事件或条件成立，支持截止时间和停止标志。
///
/// 每轮开始前检查停止标志。`poll` 在传入的切片内阻塞，条件成立时返回
/// `Ok(Some(value))`，本轮超时时返回 `Ok(None)`，操作失败立即返回 `Err`。
/// 本轮拿到结果时优先返回结果；空切片只做非阻塞探测。
/// `slice` 应为非零时长，它决定阻塞期间复查停止标志的间隔。
pub(crate) fn wait_until<T, E>(
    deadline: Option<Instant>,
    slice: Duration,
    mut poll: impl FnMut(Duration) -> Result<Option<T>, E>,
    should_stop: impl Fn() -> bool,
) -> Result<WaitOutcome<T>, E> {
    loop {
        if should_stop() {
            return Ok(WaitOutcome::Interrupted);
        }
        let chunk = deadline.map_or(slice, |deadline| {
            deadline
                .saturating_duration_since(Instant::now())
                .min(slice)
        });
        if let Some(value) = poll(chunk)? {
            return Ok(WaitOutcome::Ready(value));
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Ok(WaitOutcome::TimedOut);
        }
    }
}

/// 分段睡到截止时间，在每段开始前检查停止标志。
#[expect(clippy::disallowed_methods, reason = "共用的可中断延时入口")]
pub(crate) fn pause(
    deadline: Instant,
    slice: Duration,
    should_stop: impl Fn() -> bool,
) -> WaitOutcome<()> {
    loop {
        if should_stop() {
            return WaitOutcome::Interrupted;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return WaitOutcome::TimedOut;
        }
        std::thread::sleep(remaining.min(slice));
    }
}

/// 有限时间内重试：至少尝试一次，未成功则按间隔睡眠，到期返回最后一次结果。
#[expect(clippy::disallowed_methods, reason = "设备操作共用的限时重试间隔")]
pub(crate) fn retry<T, E>(
    timeout: Duration,
    interval: Duration,
    mut attempt: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    let deadline = Instant::now() + timeout;
    loop {
        let result = attempt();
        let remaining = deadline.saturating_duration_since(Instant::now());
        if result.is_ok() || remaining.is_zero() {
            return result;
        }
        std::thread::sleep(remaining.min(interval));
    }
}

/// 无限重试：失败时上报并等待固定间隔直到成功，供退出路径上必须完成的清理复用。
#[cfg(windows)]
#[expect(clippy::disallowed_methods, reason = "设备清理共用的无限重试间隔")]
pub(crate) fn retry_forever<E>(
    interval: Duration,
    mut attempt: impl FnMut() -> Result<(), E>,
    mut report: impl FnMut(&E),
) {
    while let Err(error) = attempt() {
        report(&error);
        std::thread::sleep(interval);
    }
}

/// 只对尚未就绪的探测重试：就绪或出错立即返回，到期返回 `None`。
///
/// 借助 `retry` 的“每 `interval` 尝试一次、到期收敛”语义：`Ok(None)` 映射为可重试，
/// 其余结果原样保留，真实错误立即上抛。
pub(crate) fn wait_for<T>(
    timeout: Duration,
    interval: Duration,
    mut probe: impl FnMut() -> io::Result<Option<T>>,
) -> io::Result<Option<T>> {
    retry(timeout, interval, || match probe() {
        Ok(None) => Err(()),
        result => Ok(result),
    })
    .unwrap_or(Ok(None))
}

#[cfg(test)]
#[path = "../tests/src/wait_test.rs"]
mod tests;
