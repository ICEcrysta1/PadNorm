use super::*;

#[test]
fn bluetooth_input_preserves_common_state_and_rejects_corruption() {
    let mut bytes = [0; 78];
    bytes[0] = 0x31;
    for (index, byte) in bytes[2..65].iter_mut().enumerate() {
        *byte = index as u8;
    }
    bytes[55] = 0x01;
    sign(0xa1, &mut bytes);
    let input = decode_input(&bytes).unwrap();
    let report = input.as_bytes();
    assert_eq!(&report[1..54], &bytes[2..55]);
    assert_eq!(report[54], 0x09);
    assert_eq!(&report[55..], &bytes[56..65]);
    bytes[10] ^= 0x80;
    assert!(decode_input(&bytes).is_none());
    bytes[0] = 1;
    sign(0xa1, &mut bytes);
    assert!(decode_input(&bytes).is_none());
    assert!(decode_input(&bytes[..64]).is_none());
}

#[test]
fn feedback_wraps_usb_payload_and_signs_the_bluetooth_frame() {
    let mut usb = [0; 64];
    usb[0] = 2;
    usb[1] = 3;
    usb[3] = 0x42;
    for size in [48, 64] {
        let output = encode_output(&usb[..size], 17).unwrap();
        assert_eq!(&output[..3], &[0x31, 0x10, 0x10]);
        assert_eq!(&output[3..size + 2], &usb[1..size]);
        assert!(output[size + 2..74].iter().all(|&byte| byte == 0));
        assert!(check_crc(0xa2, &output));
        assert!(!check_crc(0xa1, &output));
    }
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
fn startup_caches_verified_features_and_leaves_failed_reads_for_the_host_to_retry() {
    let descriptor = [
        0x85, 0x20, 0x75, 8, 0x95, 63, 0xb1, 2, 0x85, 0x09, 0x95, 19, 0xb1, 2, 0x85, 0x05, 0x95,
        40, 0xb1, 2, 0x85, 0x31, 0x95, 77, 0x91, 2,
    ];
    let mut requested = Vec::new();
    let control = Control::from_descriptor(&descriptor, |report| {
        requested.push((report[0], report.len()));
        sign(0xa3, report);
        if report[0] == 0x05 {
            report[1] ^= 1;
        }
        Ok(report.len())
    })
    .unwrap();
    assert_eq!(requested, [(0x20, 64), (0x09, 20), (0x05, 41)]);

    let mut buffer = [0; 64];
    buffer[0] = 0x20;
    let len = control
        .get_feature_report(&mut buffer, |_| panic!("已缓存的固件报告不应再读蓝牙"))
        .unwrap();
    assert_eq!(len, 64);
    assert!(check_crc(0xa3, &buffer));

    buffer[0] = 0x09;
    let len = control
        .get_feature_report(&mut buffer, |_| panic!("已缓存的配对报告不应再读蓝牙"))
        .unwrap();
    assert_eq!(len, 20);
    assert_eq!(buffer[1], 0x80);
    assert_eq!(buffer[6] & 3, 2);
    assert!(check_crc(0xa3, &buffer[..len]));

    buffer[0] = 0x05;
    let len = control
        .get_feature_report(&mut buffer, |report| {
            assert_eq!(report[0], 0x05);
            assert_eq!(report.len(), 41);
            sign(0xa3, report);
            Ok(report.len())
        })
        .unwrap();
    assert_eq!(len, 41);
    assert!(check_crc(0xa3, &buffer[..len]));

    buffer[0] = 0x21;
    let error = control
        .get_feature_report(&mut buffer, |_| panic!("未声明的报告不应发送给实体"))
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
}

#[test]
fn usb_bluetooth_off_is_acknowledged_without_sending_to_the_controller() {
    let descriptor = [
        0x85, 0x08, 0x75, 8, 0x95, 47, 0xb1, 2, 0x85, 0x31, 0x95, 77, 0x91, 2,
    ];
    let mut control = Control::from_descriptor(&descriptor, |_| unreachable!()).unwrap();
    let mut report = [0; 48];
    report[..2].copy_from_slice(&[0x08, 0x02]);
    control
        .send_feature_report(&report, |_| panic!("不能向实体发送关闭蓝牙命令"))
        .unwrap();

    report[1] = 0x01;
    control
        .send_feature_report(&report, |forwarded| {
            assert_eq!(&forwarded[..44], &report[..44]);
            assert!(check_crc(0x53, forwarded));
            assert!(!check_crc(0xa3, forwarded));
            Ok(())
        })
        .unwrap();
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
