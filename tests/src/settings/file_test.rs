use super::*;

#[test]
fn drain_waits_for_queued_and_running_saves_even_if_they_fail() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async {
        use std::time::Duration;

        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, ready) = std::sync::mpsc::channel();
        let save = save_in_background(move || {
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
        assert!(saving.await.unwrap().is_err());
        tokio::time::timeout(Duration::from_secs(5), drained)
            .await
            .unwrap();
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
