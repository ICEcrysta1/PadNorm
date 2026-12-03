use std::fs;

use super::*;
use crate::WriteMode;
use crate::save_file;

struct Notifications<const CHANGED: bool>;

impl<const CHANGED: bool> DirectoryNotifications for Notifications<CHANGED> {
    fn open(_: &Path) -> io::Result<Self> {
        Ok(Self)
    }

    fn arm(&mut self) -> bool {
        true
    }

    fn wait(&mut self, timeout: Duration) -> io::Result<Option<()>> {
        if CHANGED {
            return Ok(Some(()));
        }
        padnorm_wait::pause(Instant::now() + timeout, WAIT_SLICE, || false);
        Ok(None)
    }

    fn cancel(&mut self) {}
}

#[test]
fn watch_directory_returns_when_refresh_declines() {
    let mut calls = 0;
    directory::<Notifications<true>>(
        Path::new("."),
        || false,
        || {
            calls += 1;
            assert_eq!(calls, 1);
            Refresh::Stop
        },
    );
    assert_eq!(calls, 1);
}

#[test]
fn watch_directory_retries_without_another_notification() {
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut calls = 0;
    directory::<Notifications<false>>(
        Path::new("."),
        || Instant::now() >= deadline,
        || {
            calls += 1;
            if calls == 1 {
                Refresh::Retry
            } else {
                Refresh::Stop
            }
        },
    );
    assert_eq!(calls, 2);
}

#[test]
fn watch_file_reports_snapshots_retry_and_recovery() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "padnorm-watch-file-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let relative = Path::new("gui.yaml");
    let path = directory.join(relative);
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut calls = 0;
    file::<Notifications<true>>(
        &directory,
        relative,
        || Instant::now() >= deadline,
        |event| {
            calls += 1;
            match calls {
                1 => {
                    assert_eq!(event.unwrap(), None);
                    save_file(&path, "one", WriteMode::CreateNew).unwrap();
                }
                2 => {
                    assert_eq!(event.unwrap(), Some(b"one".as_slice()));
                    return Refresh::Retry;
                }
                3 => {
                    assert_eq!(event.unwrap(), Some(b"one".as_slice()));
                    save_file(&path, "two", WriteMode::Overwrite).unwrap();
                }
                4 => {
                    assert_eq!(event.unwrap(), Some(b"two".as_slice()));
                    fs::remove_file(&path).unwrap();
                    fs::create_dir(&path).unwrap();
                }
                5 => {
                    assert!(event.is_err());
                    fs::remove_dir(&path).unwrap();
                    save_file(&path, "two", WriteMode::CreateNew).unwrap();
                }
                6 => {
                    assert_eq!(event.unwrap(), Some(b"two".as_slice()));
                    fs::remove_file(&path).unwrap();
                }
                7 => {
                    assert_eq!(event.unwrap(), None);
                    return Refresh::Stop;
                }
                _ => unreachable!(),
            }
            Refresh::Ready
        },
    )
    .unwrap();
    fs::remove_dir(directory).unwrap();
    assert_eq!(calls, 7);
}
