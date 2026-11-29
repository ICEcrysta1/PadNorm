use super::*;
use crate::mapping::gamepad::GamepadButton;

#[test]
fn startup_uses_the_first_fresh_report_after_draining_stale_edges() {
    let mut bytes = [0; 64];
    bytes[0] = 1;
    let mut stale_press = Report::from_bytes(bytes).unwrap();
    stale_press.set_button(GamepadButton::South, true);
    let mut fresh_release = Report::from_bytes(bytes).unwrap();
    fresh_release.as_bytes_mut()[7] = 42;

    // 等待在锁外进行，锁内读取始终非阻塞。
    let mut reads = [
        stale_press.as_bytes().as_slice(),
        &[0xff][..],
        &[][..],
        fresh_release.as_bytes().as_slice(),
    ]
    .into_iter();
    let initial = fresh_report(Duration::from_secs(2), false, |buffer, wait| {
        assert_eq!(wait, 0);
        let report = reads.next().unwrap();
        buffer[..report.len()].copy_from_slice(report);
        Ok(report.len())
    })
    .unwrap();

    assert_eq!(initial, Some(fresh_release));
    assert!(reads.next().is_none());
}

#[test]
fn startup_propagates_read_errors_without_retrying_or_masking_them() {
    // 排空积压后读取报错：必须原样上抛，不能被后续空报告改写成未就绪。
    let mut calls = 0;
    let result = fresh_report(Duration::from_secs(2), false, |_, wait| {
        assert_eq!(wait, 0);
        calls += 1;
        match calls {
            // 先返回 0 结束排空，再在读取首帧时模拟句柄失效。
            1 => Ok(0),
            2 => Err(io::Error::new(io::ErrorKind::NotFound, "HID 句柄失效")),
            _ => panic!("读取失败后不得重试"),
        }
    });
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);

    // 解码失败同样立即终止，不等待超时，也不因后续空报告退化为 Ok(None)。
    let mut reads = [&[][..], &[0x02][..], &[][..]].into_iter();
    let result = fresh_report(Duration::from_secs(2), false, |buffer, _| {
        let report = reads.next().unwrap();
        buffer[..report.len()].copy_from_slice(report);
        Ok(report.len())
    });
    assert_eq!(
        result.unwrap_err().kind(),
        io::ErrorKind::InvalidData,
        "长度不足的报告应按解码错误上抛"
    );
}

#[test]
fn bluetooth_startup_skips_bad_input_and_uses_the_next_valid_report() {
    let mut valid = [0; 78];
    valid[0] = 0x31;
    valid[8] = 42;
    bluetooth::sign(0xa1, &mut valid);
    let mut corrupt = valid;
    corrupt[8] ^= 1;
    let mut reads = [&[][..], &corrupt, &[0x31, 0], &valid].into_iter();

    let initial = fresh_report(Duration::from_secs(2), true, |buffer, _| {
        let report = reads.next().unwrap();
        buffer[..report.len()].copy_from_slice(report);
        Ok(report.len())
    })
    .unwrap()
    .unwrap();

    assert_eq!(initial.as_bytes()[7], 42);
    assert!(reads.next().is_none());
}

#[test]
fn unchanged_enumeration_keeps_the_inventory_generation() {
    let path = Path::new(env!("PADNORM_RUNTIME_DIR")).join("SDL3.dll");
    let mut hid = HidBackend::load(&path).unwrap();
    let (first, generation, _) = hid.devices(None);
    let first = first.to_vec();
    // 强制节流到期检查；清单内容不变时代数不得递增。
    hid.next_scan = Instant::now();
    let (second, next_generation, _) = hid.devices(None);
    assert_eq!(first, second);
    assert_eq!(generation, next_generation);
}

#[test]
fn bluetooth_disconnect_and_reconnect_refresh_the_same_candidate() {
    unsafe extern "C" fn unchanged() -> u32 {
        1
    }

    let path = Path::new(env!("PADNORM_RUNTIME_DIR")).join("SDL3.dll");
    let mut hid = HidBackend::load(&path).unwrap();
    Arc::get_mut(&mut hid.api).unwrap().changes = unchanged;
    hid.changes = 1;
    let id = r"\\?\HID#VID&0002054c_PID&0df2#padnorm-disconnect-test#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    let model = discovery::model(0x054c, 0x0df2, SDL_GAMEPAD_TYPE_PS5).unwrap();
    hid.candidates.push(DeviceInfo {
        id: id.into(),
        model: Some(model),
        name: model.name.into(),
        connection: Connection::Wireless,
        arrival: 1,
        can_takeover: true,
        capabilities: model.input_capabilities(),
    });

    assert!(!hid.refresh_devices(Some(id), |_| false));
    assert_eq!(hid.devices[0].id, id);
    let (devices, revision, disconnected) = hid.devices(Some(id));
    assert!(devices.is_empty());
    assert_eq!(revision, 2);
    assert!(disconnected);

    // SDL 候选和到达时间未变，连接恢复后仍应重新显示同一实例。
    assert!(!hid.refresh_devices(None, |_| false));
    assert_eq!(hid.revision, 3);
    assert_eq!(hid.devices[0].id, id);
    assert_eq!(hid.devices[0].arrival, 1);
}
