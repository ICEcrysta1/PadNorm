use super::*;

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
