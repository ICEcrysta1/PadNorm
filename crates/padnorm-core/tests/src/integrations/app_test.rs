use std::time::Duration;

use super::*;
use crate::integrations::output::Category;

#[test]
fn exit_waits_for_saves_queued_before_and_during_device_shutdown() {
    let (running, finished) = tokio::sync::watch::channel(());
    let shutdown = Shutdown {
        stop: Arc::default(),
        wake: Wake::new().unwrap(),
        finished,
    };
    let queue_save = || Background::Save(Category::App, Output::discard()).run(|| Ok(()));
    let before_stop = queue_save();
    let (recorded, recording) = tokio::sync::oneshot::channel();
    let device_shutdown = shutdown.clone();
    let device = thread::spawn(move || {
        device_shutdown.wake.wait(Duration::from_secs(5));
        assert!(device_shutdown.should_stop());
        assert!(recorded.send(queue_save()).is_ok());
        drop(running);
    });
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            let mut closing = std::pin::pin!(shutdown.clone().finish());
            let blocked = Duration::from_millis(10);
            assert!(tokio::time::timeout(blocked, &mut closing).await.is_err());
            assert!(!shutdown.should_stop());
            drop(before_stop);

            let last_save = tokio::time::timeout(Duration::from_secs(5), recording)
                .await
                .unwrap()
                .unwrap();
            device.join().unwrap();
            assert!(tokio::time::timeout(blocked, &mut closing).await.is_err());
            drop(last_save);
            tokio::time::timeout(Duration::from_secs(5), closing)
                .await
                .unwrap();
        });
}
