#![allow(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use std::cell::Cell;

use super::*;

#[test]
fn file_saves_serialize_compare_and_replace_without_overwriting_new_files() {
    let root = std::env::temp_dir().join(format!(
        "fs-kit-save-{}-{}",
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
            save_file(&path, "first", WriteMode::IfUnchanged(b"baseline"))
        });
        let second = scope.spawn(|| {
            start.wait();
            save_file(&path, "second", WriteMode::IfUnchanged(b"baseline"))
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
fn repairs_preserve_distinct_originals_and_require_an_intact_backup() {
    let root = std::env::temp_dir().join(format!("fs-kit-repair-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("settings.yaml");
    let first = "# 用户原文\r\ndevices: [";
    let second = "language: unknown";
    let backup = |original: &[u8]| {
        let mut hash = DefaultHasher::new();
        hash.write(original);
        path.with_added_extension(format!("{:016x}.bac", hash.finish()))
    };
    let missing = ConfigFile::read(&path).unwrap();
    assert_eq!(missing.bytes(), None);
    assert_eq!(missing.text().unwrap_err().kind(), io::ErrorKind::NotFound);
    let error = missing
        .parse_or_repair::<()>(|_| unreachable!(), |_| unreachable!())
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    missing.backup().unwrap();
    assert_eq!(missing.write(first, |s| Ok(s.len())).unwrap(), first.len());
    let stale = ConfigFile::from_bytes(&path, b"stale");
    assert_eq!(stale.text().unwrap(), "stale");
    assert!(stale.backup().is_err());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);

    let first_backup = backup(first.as_bytes());
    let file = ConfigFile::read(&path).unwrap();
    let failed = file.parse_or_repair(
        |_| Err::<(), _>(io::ErrorKind::InvalidData.into()),
        |text| {
            assert_eq!(read_bytes(&first_backup).unwrap(), text?.as_bytes());
            Err(io::Error::other("模拟修复失败"))
        },
    );
    assert!(failed.is_err());
    let failed = file.write("invalid", |text| {
        assert_eq!(text, "invalid");
        assert_eq!(fs::read(&first_backup).unwrap(), first.as_bytes());
        Err::<(), _>(io::Error::other("模拟校验失败"))
    });
    assert!(failed.is_err());
    assert_eq!(read_text(&path).unwrap(), first);
    assert_eq!(read_text(&first_backup).unwrap(), first);
    save_file(&path, second, WriteMode::Overwrite).unwrap();
    assert!(file.write("ignored", |_| Ok(())).is_err());
    assert_eq!(read_text(&path).unwrap(), second);

    for original in [first, second, first] {
        fs::write(&path, original).unwrap();
        let file = ConfigFile::read(&path).unwrap();
        file.backup().unwrap();
        file.write("fixed", |_| Ok(())).unwrap();
        assert_eq!(read_text(&path).unwrap(), "fixed");
        assert_eq!(read_text(&backup(original.as_bytes())).unwrap(), original);
    }
    assert_eq!(fs::read_dir(&root).unwrap().count(), 3);

    // 已有备份被改过时，既不能覆盖它，也不能在没有备份的情况下继续修复。
    fs::write(&first_backup, "kept").unwrap();
    fs::write(&path, first).unwrap();
    let calls = Cell::new(0);
    let result = ConfigFile::read(&path).unwrap().load_with(|file| {
        calls.set(calls.get() + 1);
        file.parse_or_repair(
            |_| Err::<(), _>(io::ErrorKind::InvalidData.into()),
            |_| unreachable!(),
        )
    });
    assert!(result.is_err());
    assert_eq!(calls.get(), 1);
    assert_eq!(read_text(&path).unwrap(), first);
    assert_eq!(read_text(&first_backup).unwrap(), "kept");

    let check_invalid = |invalid: &[u8], error: io::Error| {
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains(path.to_string_lossy().as_ref()));
        assert_eq!(read_bytes(&path).unwrap(), invalid);
        assert_eq!(read_bytes(&backup(invalid)).unwrap(), invalid);
    };
    let invalid = b"\xff\xfe\x00";
    fs::write(&path, invalid).unwrap();
    let file = ConfigFile::read(&path).unwrap();
    assert_eq!(file.bytes(), Some(invalid.as_slice()));
    assert!(!backup(invalid).exists());
    let error = file
        .parse_or_repair(|_| unreachable!(), |text| text.map(str::len))
        .unwrap_err();
    check_invalid(invalid, error);

    let watched = b"\xfe\xff\x00";
    fs::write(&path, watched).unwrap();
    let error = file.write("ignored", |_| Ok(())).unwrap_err();
    assert!(matches!(
        error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<FileError>()),
        Some(FileError::Changed)
    ));
    let file = ConfigFile::from_bytes(&path, watched);
    let (replacement, repaired) = file
        .parse_or_repair(
            |_| unreachable!(),
            |text| {
                check_invalid(watched, text.unwrap_err());
                Ok("fixed")
            },
        )
        .unwrap();
    assert!(repaired);
    file.write(replacement, |_| Ok(())).unwrap();
    assert_eq!(read_text(&path).unwrap(), replacement);
    assert_eq!(read_bytes(&backup(watched)).unwrap(), watched);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 5);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn config_load_retries_only_concurrent_changes_and_only_once() {
    let root = std::env::temp_dir().join(format!("fs-kit-load-{}", std::process::id()));
    let path = root.join("settings.yaml");
    let calls = Cell::new(0);
    let error = ConfigFile::read(&path)
        .unwrap()
        .load_with(|file| {
            calls.set(calls.get() + 1);
            file.write("invalid", |_| {
                Err::<(), _>(io::ErrorKind::AlreadyExists.into())
            })
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(calls.get(), 1);
    assert!(!path.exists());

    for next in ["created", "changed"] {
        calls.set(0);
        let actual = ConfigFile::read(&path)
            .unwrap()
            .load_with(|file| {
                calls.set(calls.get() + 1);
                if file.bytes() == Some(next.as_bytes()) {
                    return Ok(file.text()?.to_owned());
                }
                save_file(&path, next, WriteMode::Overwrite)?;
                file.write("ignored", |text| Ok(text.to_owned()))
            })
            .unwrap();
        assert_eq!(calls.get(), 2);
        assert_eq!(actual, next);
        assert_eq!(read_text(&path).unwrap(), next);
    }

    calls.set(0);
    let result = ConfigFile::read(&path).unwrap().load_with(|file| {
        calls.set(calls.get() + 1);
        assert!(calls.get() <= 2);
        fs::write(&path, calls.get().to_string())?;
        file.backup()
    });
    assert!(result.is_err());
    assert_eq!(calls.get(), 2);
    assert_eq!(read_text(&path).unwrap(), "2");
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn read_or_create_uses_existing_text_and_preserves_read_errors() {
    let root = std::env::temp_dir().join(format!(
        "fs-kit-create-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = root.join("settings.yaml");
    let text = read_or_create_text(&path, || {
        // 默认文本尚未准备好时，另一个写者先创建了文件。
        save_file(&path, "concurrent", WriteMode::CreateNew)?;
        Ok("default".into())
    })
    .unwrap();
    assert_eq!(text, "concurrent");
    assert_eq!(
        read_or_create_text(&path, || unreachable!()).unwrap(),
        "concurrent"
    );
    fs::write(&path, [0xff]).unwrap();
    assert_eq!(
        read_or_create_text(&path, || unreachable!())
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(fs::read(&path).unwrap(), [0xff]);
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
        "fs-kit-stream-{}-{}",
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
