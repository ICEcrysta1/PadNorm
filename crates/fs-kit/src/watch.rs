//! 把平台目录通知和定时复查统一为文件刷新触发。

use std::io;
use std::path::Path;
use std::time::Duration;
use std::time::Instant;

use crate::checked_target;
use crate::io::read_error;
use crate::read_bytes;
use crate::wait;
use crate::wait::WaitOutcome;

/// 原生通知只负责提示目录发生变化，具体变更由调用方重新读取确认。
pub trait DirectoryNotifications: Sized {
    fn open(directory: &Path) -> io::Result<Self>;
    fn arm(&mut self) -> bool;
    /// 同时等待非空的已监听列表。只有返回下标对应的通知需要重新监听。
    fn wait_any(watches: &mut [&mut Self], timeout: Duration) -> io::Result<Option<usize>>;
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
const COALESCE: Duration = Duration::from_millis(100);

struct Watch<'a, B: DirectoryNotifications> {
    path: &'a Path,
    backend: Option<B>,
    armed: bool,
    deadline: Option<Instant>,
    delay: Duration,
}

impl<B: DirectoryNotifications> Watch<'_, B> {
    fn close(&mut self) {
        if let Some(mut backend) = self.backend.take() {
            backend.cancel();
        }
        self.armed = false;
    }

    fn arm(&mut self) {
        if self.backend.is_none() {
            self.backend = B::open(self.path).ok();
        }
        if let Some(backend) = &mut self.backend {
            if self.armed {
                backend.cancel();
            }
            self.armed = backend.arm();
            if !self.armed {
                self.close();
            }
        }
    }
}

impl<B: DirectoryNotifications> Drop for Watch<'_, B> {
    fn drop(&mut self) {
        self.close();
    }
}

/// 首次逐目录刷新，随后一起等待通知，各目录独立退避或降级为定时复查。
/// 多目录时短暂合并同一目录的连续变化，单目录收到通知后立即刷新。
pub fn directories<B: DirectoryNotifications>(
    directories: &[&Path],
    should_stop: impl Fn() -> bool,
    mut refresh: impl FnMut(&Path) -> Refresh,
) {
    let now = Instant::now();
    let mut watches: Vec<Watch<B>> = directories
        .iter()
        .map(|&path| Watch {
            path,
            backend: None,
            armed: false,
            deadline: Some(now),
            delay: POLL_INTERVAL,
        })
        .collect();
    while !should_stop() {
        for watch in &mut watches {
            if watch.deadline.is_none_or(|due| due > Instant::now()) {
                continue;
            }
            if should_stop() {
                return;
            }
            watch.arm();
            watch.deadline = match refresh(watch.path) {
                Refresh::Ready => {
                    watch.delay = POLL_INTERVAL;
                    (!watch.armed).then(|| Instant::now() + POLL_INTERVAL)
                }
                Refresh::Retry => {
                    let retry = Instant::now() + watch.delay;
                    watch.delay = (watch.delay * 2).min(Duration::from_secs(30));
                    Some(retry)
                }
                Refresh::Stop => return,
            };
        }

        let deadline = watches.iter().filter_map(|watch| watch.deadline).min();
        let (indices, mut pending): (Vec<_>, Vec<_>) = watches
            .iter_mut()
            .enumerate()
            .filter(|(_, watch)| watch.armed)
            .filter_map(|(index, watch)| Some((index, watch.backend.as_mut()?)))
            .unzip();
        if pending.is_empty() {
            let Some(deadline) = deadline else {
                return;
            };
            wait::pause(deadline, WAIT_SLICE, &should_stop);
            continue;
        }
        match wait::wait_until(
            deadline,
            WAIT_SLICE,
            |chunk| B::wait_any(&mut pending, chunk),
            &should_stop,
        ) {
            Ok(WaitOutcome::Ready(index)) => {
                // 合并期间只移出命中的目录，重读前重新监听，避免连续事件推迟刷新。
                let watch = &mut watches[indices[index]];
                watch.armed = false;
                let mut due = Instant::now();
                if directories.len() > 1 {
                    due += COALESCE;
                }
                watch.deadline = Some(watch.deadline.map_or(due, |retry| retry.min(due)));
            }
            Ok(WaitOutcome::TimedOut) => {}
            Ok(WaitOutcome::Interrupted) => return,
            Err(_) => {
                let retry = Instant::now() + WAIT_SLICE;
                for index in indices {
                    watches[index].close();
                    watches[index].deadline = Some(retry);
                }
            }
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
    directories::<B>(&[directory_path], should_stop, |_| {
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
