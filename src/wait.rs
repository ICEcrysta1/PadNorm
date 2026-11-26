//! 同步等待与重试原语；全仓的阻塞等待只能经此模块发起。
//!
//! 五个入口按语义区分，不互相替代：
//! - `retry`：有限时间内重试一个可能失败的操作，返回该操作的结果；
//! - `retry_forever`：持续重试直到成功，用于退出路径上必须完成的清理；
//! - `wait_until`：等待条件成立，同时支持截止时间与停止标志；
//! - `pause`：可中断的延时等待；
//! - `wait_for`：只对尚未就绪的探测重试，就绪或出错立即返回。
//!
//! 异步延时（`tokio::time::sleep`）不属于本模块：周期采样、退避重发与插件
//! `host.sleep` 各有独立语义，不并入同步等待。

use std::io;
use std::time::Duration;
use std::time::Instant;

/// 可中断等待的结束原因。
///
/// 真实故障不进入本枚举，而是经 `Result` 向上传递，避免把“超时”“取消”
/// 与“操作失败”混为一谈。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WaitOutcome<T> {
    /// 条件成立。
    Ready(T),
    /// 到达截止时间仍未成立。
    TimedOut,
    /// 停止标志置位，提前结束。
    Interrupted,
}

/// 可中断等待：按切片轮询，直到条件成立、停止标志置位或到达截止时间。
///
/// `poll` 接收本轮可用时长并自行消耗它（阻塞等待或睡眠），返回 `Ok(Some)`
/// 表示条件成立，`Ok(None)` 表示继续等待，`Err` 立即上抛且不再重试。
/// 至少执行一次 `poll`，因此零超时也会尝试一次。
///
/// 契约：`poll` 必须消耗 `chunk`（阻塞在其上或睡满），否则本函数会空转。
/// 需要无记录截止时间的纯延时等待时用 `pause`，不要用 `deadline: None` 反复空轮询。
pub(crate) fn wait_until<T, E>(
    deadline: Option<Instant>,
    slice: Duration,
    mut poll: impl FnMut(Duration) -> Result<Option<T>, E>,
    should_stop: impl Fn() -> bool,
) -> Result<WaitOutcome<T>, E> {
    loop {
        let chunk = deadline.map_or(slice, |deadline| {
            deadline
                .saturating_duration_since(Instant::now())
                .min(slice)
        });
        if let Some(value) = poll(chunk)? {
            return Ok(WaitOutcome::Ready(value));
        }
        if should_stop() {
            return Ok(WaitOutcome::Interrupted);
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Ok(WaitOutcome::TimedOut);
        }
    }
}

/// 可中断睡眠：按切片分段睡到 `deadline`，停止标志置位时提前返回。
#[expect(
    clippy::disallowed_methods,
    reason = "可中断睡眠即统一等待原语，阻塞睡眠只在本模块实现供全仓复用"
)]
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
#[expect(
    clippy::disallowed_methods,
    reason = "限时重试即统一等待原语，阻塞睡眠只在本模块实现供全仓复用"
)]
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
#[expect(
    clippy::disallowed_methods,
    reason = "无限重试即统一等待原语，阻塞睡眠只在本模块实现供全仓复用"
)]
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
