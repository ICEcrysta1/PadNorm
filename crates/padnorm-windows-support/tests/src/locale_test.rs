use super::language_code;

#[test]
fn maps_system_language_ids_to_interface_codes() {
    for (language, expected) in [
        (0x0804, "zh-hans"),
        (0x1004, "zh-hans"),
        (0x0004, "zh-hans"),
        (0x7804, "zh-hans"),
        (0x0404, "zh-hant"),
        (0x0c04, "zh-hant"),
        (0x1404, "zh-hant"),
        (0x7c04, "zh-hant"),
        (0x0409, "en"),
        (0x0809, "en"),
        (0x040a, "en"),
        (0x040c, "fr"),
        (0x080c, "fr"),
        (0x0c0c, "fr"),
        (0x000c, "fr"),
        (0x0407, "de"),
        (0x0807, "de"),
        (0x0c07, "de"),
        (0x0007, "de"),
        (0x0411, "ja"),
        (0x0011, "ja"),
        (0x0412, "ko"),
        (0x0012, "ko"),
        (0, "en"),
    ] {
        assert_eq!(language_code(language), expected);
    }
}
