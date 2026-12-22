use super::parse_preferences;
use super::repair_preferences;

const GUID: &str = "019b6bae-8fc4-49c9-aef2-2e392d022e7e";
const SECOND_GUID: &str = "00000000-0000-4000-8000-000000000001";

#[test]
fn corrupt_preferences_salvage_valid_entries() {
    let content =
        format!("{GUID}: {{enabled: true, last_used: 5}}\n{SECOND_GUID}: {{enabled: notbool}}\n");
    assert!(parse_preferences(&content).is_err());
    let salvaged = repair_preferences(&content).unwrap();
    assert!(salvaged[GUID].enabled);
    assert!(!salvaged[SECOND_GUID].enabled);
    assert_eq!(salvaged[GUID].last_used, 5);
    let missing = format!("{GUID}: {{last_used: 7}}");
    let preferences = parse_preferences(&missing).unwrap();
    assert!(!preferences[GUID].enabled);
    assert!(!repair_preferences(&missing).unwrap()[GUID].enabled);
    assert!(repair_preferences("enabled: [").is_err());
    let duplicate = format!(
        "{}: {{enabled: false}}\n{GUID}: {{enabled: true}}",
        GUID.to_ascii_uppercase()
    );
    assert!(parse_preferences(&duplicate).is_err());
    let preferences = repair_preferences(&duplicate).unwrap();
    assert!(!preferences[GUID].enabled);
}

#[test]
fn invalid_config_value_keeps_plugin_disabled_and_preserves_valid_fields() {
    let yaml = format!(
        "{}:\n  enabled: false\n  last_used: 7\n  config: {{bad: {{button: select}}, active: true}}\nold_id: {{enabled: false}}\n",
        GUID.to_ascii_uppercase()
    );
    assert!(parse_preferences(&yaml).is_err());
    let preferences = repair_preferences(&yaml).unwrap();
    assert_eq!(preferences.len(), 1);
    let preference = &preferences[GUID];
    assert!(!preference.enabled);
    assert_eq!(preference.last_used, 7);
    assert_eq!(
        preference.config,
        [("active".into(), super::ConfigValue::Toggle(true))].into()
    );
    let yaml = format!("{GUID}: {{enabled: false, last_used: invalid}}");
    assert!(parse_preferences(&yaml).is_err());
    let preferences = repair_preferences(&yaml).unwrap();
    assert!(!preferences[GUID].enabled);
}
