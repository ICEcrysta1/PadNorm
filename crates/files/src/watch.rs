//! 把平台目录通知和定时复查统一为文件刷新触发。

use std::io;
use std::path::Path;
use std::time::Duration;
use std::time::Instant;

use padnorm_wait::WaitOutcome;

use crate::checked_target;
use crate::io::read_error;
use crate::read_bytes;

/// 原生通知只负责提示目录发生变化，具体变更由调用方重新读取确认。
pub trait DirectoryNotifications: Sized {
    fn open(directory: &Path) -> io::Result<Self>;
    fn arm(&mut self) -> bool;
    fn wait(&mut self, timeout: Duration) -> io::Result<Option<()>>;
    fn cancel(&mut self);
}

/// 刷新后是等待下一次变更、安排重试，还是退出监视。
pub enum Refresh {
    Ready,
    Retry,
    Stop,
}

const WAIT_SLICE: Duration = Duration::from_millis(250);
const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// 先监听目录，再刷新当前状态。原生通知不可用时定时刷新。
/// 通知失效则重开目录，刷新请求重试时即使没有新通知也会按退避间隔再试。
pub fn directory<B: DirectoryNotifications>(
    directory: &Path,
    should_stop: impl Fn() -> bool,
    mut refresh: impl FnMut() -> Refresh,
) {
    let mut backend = None;
    let mut delay = POLL_INTERVAL;
    while !should_stop() {
        if backend.is_none() {
            backend = B::open(directory).ok();
        }
        if let Some(change) = &mut backend
            && !change.arm()
        {
            change.cancel();
            backend = None;
        }

        let retry = match refresh() {
            Refresh::Ready => {
                delay = POLL_INTERVAL;
                None
            }
            Refresh::Retry => {
                let retry = delay;
                delay = (delay * 2).min(Duration::from_secs(30));
                Some(retry)
            }
            Refresh::Stop => {
                if let Some(change) = &mut backend {
                    change.cancel();
                }
                return;
            }
        };

        if let Some(change) = &mut backend {
            let outcome = padnorm_wait::wait_until(
                retry.map(|retry| Instant::now() + retry),
                WAIT_SLICE,
                |chunk| change.wait(chunk),
                &should_stop,
            );
            if matches!(outcome, Ok(WaitOutcome::Ready(()))) {
                continue;
            }
            change.cancel();
            if outcome.is_err() {
                backend = None;
                padnorm_wait::pause(Instant::now() + WAIT_SLICE, WAIT_SLICE, &should_stop);
            }
        } else {
            let deadline = Instant::now() + retry.unwrap_or(POLL_INTERVAL);
            padnorm_wait::pause(deadline, WAIT_SLICE, &should_stop);
        }
    }
}

/// 监视目录中的一个相对路径，通知首次观察及后续字节变化。
/// `Ok(None)` 表示文件缺失，恢复后也会通知。调用方返回 `Retry` 时重读并重新通知。
pub fn file<B: DirectoryNotifications>(
    directory_path: &Path,
    relative: &Path,
    should_stop: impl Fn() -> bool,
    mut notify: impl FnMut(io::Result<Option<&[u8]>>) -> Refresh,
) -> io::Result<()> {
    let relative = checked_target(None, relative)?;
    let mut previous = None;
    directory::<B>(directory_path, should_stop, || {
        let current = checked_target(Some(directory_path), &relative).and_then(|path| {
            match read_bytes(&path) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error),
            }
        });
        match current {
            Ok(current) if previous.as_ref() == Some(&current) => Refresh::Ready,
            Ok(current) => {
                let result = notify(Ok(current.as_deref()));
                previous = matches!(result, Refresh::Ready).then_some(current);
                result
            }
            Err(error) => {
                previous = None;
                match notify(Err(error)) {
                    Refresh::Stop => Refresh::Stop,
                    Refresh::Ready | Refresh::Retry => Refresh::Retry,
                }
            }
        }
    });
    Ok(())
}

/// 以 UTF-8 解码同一份文件快照。缺失或编码错误时返回附带路径的读取错误。
pub fn text<B: DirectoryNotifications>(
    directory: &Path,
    relative: &Path,
    should_stop: impl Fn() -> bool,
    mut notify: impl FnMut(io::Result<&str>) -> Refresh,
) -> io::Result<()> {
    let path = directory.join(relative);
    file::<B>(directory, relative, should_stop, |snapshot| {
        let text = snapshot.and_then(|snapshot| {
            let bytes =
                snapshot.ok_or_else(|| read_error(&path, io::ErrorKind::NotFound.into()))?;
            std::str::from_utf8(bytes).map_err(|error| {
                read_error(&path, io::Error::new(io::ErrorKind::InvalidData, error))
            })
        });
        notify(text)
    })
}

#[cfg(test)]
#[path = "../tests/src/watch_test.rs"]
mod tests;
