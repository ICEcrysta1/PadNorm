use super::*;

#[test]
fn bluetooth_input_preserves_common_state_and_rejects_corruption() {
    let mut bytes = [0; 78];
    bytes[0] = 0x31;
    for (index, byte) in bytes[2..65].iter_mut().enumerate() {
        *byte = index as u8;
    }
    sign(0xa1, &mut bytes);
    let input = decode_input(&bytes).unwrap();
    assert_eq!(&input.as_bytes()[1..], &bytes[2..65]);
    bytes[10] ^= 0x80;
    assert!(decode_input(&bytes).is_err());
    bytes[0] = 1;
    sign(0xa1, &mut bytes);
    assert!(decode_input(&bytes).is_err());
    assert!(decode_input(&bytes[..64]).is_err());
}

#[test]
fn feedback_wraps_usb_payload_and_signs_the_bluetooth_frame() {
    let mut usb = [0; 64];
    usb[0] = 2;
    usb[1] = 3;
    usb[3] = 0x42;
    let output = encode_output(&usb, 17).unwrap();
    assert_eq!(&output[..3], &[0x31, 0x10, 0x10]);
    assert_eq!(&output[3..66], &usb[1..]);
    assert!(check_crc(0xa2, &output));
    assert!(!check_crc(0xa1, &output));
    // 独立已知CRC向量，避免编解码共用错误的算法却互相通过。
    assert_eq!(crc32(b'1', b"23456789"), 0xcbf4_3926);
}

#[test]
fn virtual_pairing_address_is_distinct_and_keeps_other_feature_data() {
    let mut report = [0; 20];
    report[0] = 9;
    report[1..7].copy_from_slice(&[0x2e, 0xce, 0x3f, 0x3a, 0x47, 0xe8]);
    report[7..16].fill(0x42);
    sign(0xa3, &mut report);
    let original = report;
    virtual_feature(&mut report);
    assert_ne!(&report[1..7], &original[1..7]);
    assert_eq!(report[6] & 3, 2);
    assert_eq!(&report[7..16], &original[7..16]);
    assert!(check_crc(0xa3, &report));
    let mut firmware = [0; 64];
    firmware[0] = 0x20;
    let original = firmware;
    virtual_feature(&mut firmware);
    assert_eq!(firmware, original);
}

#[test]
fn feature_sizes_keep_report_ids_and_global_push_pop() {
    let descriptor = [
        0x85, 9, 0x75, 8, 0x95, 19, 0xb1, 2, 0xa4, 0x85, 0x20, 0x95, 63, 0xb1, 2, 0xb4, 0x85, 0x31,
        0x95, 77, 0x91, 2,
    ];
    let (features, output) = report_sizes(&descriptor).unwrap();
    assert_eq!(features[&9], 20);
    assert_eq!(features[&0x20], 64);
    assert_eq!(output, 78);
    assert!(report_sizes(&descriptor[..3]).is_err());
}
