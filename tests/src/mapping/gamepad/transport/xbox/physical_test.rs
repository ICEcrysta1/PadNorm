use super::*;

#[test]
fn xusb_packet_preserves_signed_sticks_separate_triggers_and_guide() {
    let mut bytes = [0u8; 29];
    bytes[2] = 1;
    bytes[10] = 20;
    bytes[11..13].copy_from_slice(&0x1401u16.to_le_bytes());
    bytes[13..15].copy_from_slice(&[31, 219]);
    for (offset, value) in [(15, i16::MIN), (17, i16::MAX), (19, -1234), (21, 2345)] {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    let report = decode(&bytes).unwrap().unwrap();
    assert_eq!(report.buttons, 0x1401);
    assert_eq!([report.left_trigger, report.right_trigger], [31, 219]);
    assert_eq!(report.left_stick, [i16::MIN, i16::MAX]);
    assert_eq!(report.right_stick, [-1234, 2345]);
    bytes[2] = 0;
    assert_eq!(decode(&bytes).unwrap_err().raw_os_error(), Some(1167));
}

#[test]
fn game_bar_suppressed_input_releases_controls_but_keeps_guide_edges() {
    // 实机捕获：长度标记归零后，包序号停止变化，但 Guide 仍报告每次按下和松开。
    let mut bytes = [0u8; 29];
    bytes[..9].copy_from_slice(&[3, 1, 1, 0, 255, 212, 19, 0, 0]);
    bytes[10] = 20;
    bytes[11] = 0x10;
    assert_eq!(decode(&bytes).unwrap().unwrap().buttons, 0x0010);

    bytes[10] = 0;
    for buttons in [0u16, 0x0400, 0, 0x0400, 0, 0xffff] {
        bytes[11..13].copy_from_slice(&buttons.to_le_bytes());
        bytes[13..23].fill(0xff);
        assert_eq!(
            decode(&bytes).unwrap().unwrap(),
            InputReport {
                buttons: buttons & 0x0400,
                ..InputReport::default()
            }
        );
    }
    bytes[10] = 20;
    bytes[11..23].fill(0);
    assert_eq!(decode(&bytes).unwrap().unwrap(), InputReport::default());
    for header in [[1, 20], [0, 3]] {
        bytes[9..11].copy_from_slice(&header);
        assert_eq!(decode(&bytes).unwrap(), None);
    }
    assert!(decode(&bytes[..28]).is_err());
    bytes[2] = 0;
    assert_eq!(decode(&bytes).unwrap_err().raw_os_error(), Some(1167));
}
