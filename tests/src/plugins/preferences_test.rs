use super::repair_preferences;

const GUID: &str = "019b6bae-8fc4-49c9-aef2-2e392d022e7e";
const SECOND_GUID: &str = "00000000-0000-4000-8000-000000000001";

/// 与 settings/profile 一视同仁：损坏 plugins.yaml 抢救可识别条目，非法条目丢弃，乱码空默认。
#[test]
fn corrupt_preferences_salvage_valid_entries() {
    let content =
        format!("{GUID}: {{enabled: true, last_used: 5}}\n{SECOND_GUID}: {{enabled: notbool}}\n");
    let salvaged = repair_preferences(&content);
    assert!(salvaged.contains_key(GUID));
    assert!(!salvaged.contains_key(SECOND_GUID));
    assert_eq!(salvaged[GUID].last_used, 5);
    assert!(repair_preferences("enabled: [").is_empty());
}
