#![expect(
    clippy::disallowed_methods,
    reason = "测试直接构造外部写入或独立核对磁盘内容"
)]

use super::*;
use crate::settings::Settings;

#[test]
fn lease_persistence_preserves_saved_intent_and_recovers_damaged_settings() {
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_SHARE_READ: u32 = 1;
    let root = std::env::temp_dir().join(format!(
        "padnorm-restore-settings-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = root.join("settings.yaml");
    Settings::load_at(&path).unwrap();
    let instances = vec!["lease-device".into()];
    let plan = LeaseInfo {
        instance_ids: &instances,
        baseline_hidden: &[],
        executable: "application",
        baseline_has_executable: false,
        baseline_active: false,
    };
    Settings::save_controller_state_at(&path, |state| {
        state.mapped.insert("controller".into(), instances.clone());
    })
    .unwrap();
    assert!(
        restore_persistence(plan, &path, Persistence::Read)
            .unwrap()
            .is_empty()
    );
    std::fs::write(&path, "debug: [").unwrap();
    // 正常退出用主进程内存移交所有权，同时覆盖已经损坏的磁盘文件。
    let retained = preserve_mapping(plan, &path).unwrap();
    assert_eq!(retained, instances);
    assert_eq!(
        Settings::current_at(&path).unwrap().controller_state.hidden,
        instances
    );
    assert!(Settings::parse(&std::fs::read_to_string(&path).unwrap()).is_ok());
    let content = std::fs::read_to_string(&path).unwrap();
    {
        // 禁止替换目标文件，正常释放仍须成功读取意图，不能尝试保存或修复文件。
        let _read_only = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        assert_eq!(
            restore_persistence(plan, &path, Persistence::Read).unwrap(),
            retained
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
    }
    let settings = Settings::current_at(&path).unwrap();
    Settings::save_preferences_at(
        &path,
        &settings.repositories,
        &settings.repositories,
        crate::settings::PreferenceChanges {
            language: Some(crate::settings::Language::Ja),
            theme: Some(None),
            restore_mapping: Some(true),
        },
        &Default::default(),
        |_| Ok(()),
    )
    .unwrap();
    let latest = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        restore_persistence(plan, &path, Persistence::Read).unwrap(),
        retained
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), latest);
    assert_eq!(
        Settings::parse(&latest).unwrap().language,
        crate::settings::Language::Ja
    );
    // 监护进程没有主进程内存，解析失败由隔离层处理。
    std::fs::write(&path, "debug: [").unwrap();
    assert!(restore_persistence(plan, &path, Persistence::Recover).is_err());
    assert!(root.starts_with(std::env::temp_dir()));
    std::fs::remove_dir_all(root).unwrap();
}
