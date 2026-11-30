#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;

#[test]
fn drain_waits_for_queued_and_running_saves_even_if_they_fail() {
    let _guard = messages::serial_guard();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async {
        use std::time::Duration;

        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, ready) = std::sync::mpsc::channel();
        let save = Background::Save(Category::Mapping).run(move || {
            entered.send(()).unwrap();
            ready.recv().unwrap();
            Err::<(), _>(io::Error::other("模拟保存失败"))
        });

        // 尚未轮询写任务时，退出仍能看见已排队的保存。
        let mut drained = std::pin::pin!(wait_for_saves());
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut drained)
                .await
                .is_err()
        );
        let saving = tokio::spawn(save);
        started.await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut drained)
                .await
                .is_err()
        );
        release.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(5), drained)
            .await
            .unwrap();
        // 像关闭时丢弃页面完成消息一样，无须取任务结果就能得到报错。
        drop(saving);
        let batch = messages::drain();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].category, Category::Mapping);
        assert_eq!(batch[0].message, "模拟保存失败");
    });
}

#[test]
fn file_saves_serialize_compare_and_replace_without_overwriting_new_files() {
    let root = std::env::temp_dir().join(format!(
        "padnorm-file-save-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = root.join("settings.yaml");
    save_file(&path, "baseline", WriteMode::CreateNew).unwrap();
    assert_eq!(
        save_file(&path, "unexpected", WriteMode::CreateNew)
            .unwrap_err()
            .kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "baseline");
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            start.wait();
            save_file(&path, "first", WriteMode::IfUnchanged("baseline"))
        });
        let second = scope.spawn(|| {
            start.wait();
            save_file(&path, "second", WriteMode::IfUnchanged("baseline"))
        });
        let results = [first.join().unwrap(), second.join().unwrap()];
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    });
    assert!(matches!(
        fs::read_to_string(&path).unwrap().as_str(),
        "first" | "second"
    ));
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    assert!(root.starts_with(std::env::temp_dir()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn stream_replaces_target_only_after_the_reader_finishes() {
    use std::io::Read;

    struct BrokenStream;

    impl Read for BrokenStream {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "模拟传输中断"))
        }
    }

    let root = std::env::temp_dir().join(format!(
        "padnorm-file-stream-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let target = root.join("asset.bin");
    save_stream(&target, &b"original"[..]).unwrap();
    let interrupted = (&b"partial"[..]).chain(BrokenStream);
    assert_eq!(
        save_stream(&target, interrupted).unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    assert_eq!(fs::read(&target).unwrap(), b"original");
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);

    let replacement = [0x00, 0xff, 0x42];
    save_stream(&target, replacement.as_slice()).unwrap();
    assert_eq!(fs::read(&target).unwrap(), replacement);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);

    assert!(root.starts_with(std::env::temp_dir()));
    fs::remove_dir_all(root).unwrap();
}
