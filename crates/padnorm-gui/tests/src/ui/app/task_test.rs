use super::*;

#[test]
fn background_progress_precedes_completion_under_backpressure() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let messages = runtime.block_on(async {
        let messages = background_messages(
            |sender| {
                for value in 0..64 {
                    sender.blocking_send(Ok(value)).unwrap();
                }
                Err(io::Error::other("模拟后台任务失败"))
            },
            Some,
        );
        tokio::time::timeout(Duration::from_secs(5), messages.collect::<Vec<_>>())
            .await
            .unwrap()
    });
    assert_eq!(messages.len(), 65);
    assert!(messages[..64].iter().cloned().eq((0..64).map(Ok)));
    assert_eq!(messages[64], Err("模拟后台任务失败".into()));
}
