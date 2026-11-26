use super::*;
use crate::mapping::gamepad::GamepadButton;

#[test]
fn open_retries_until_the_selected_hid_interface_is_ready() {
    let mut attempts = 0;
    let result = crate::wait::retry(Duration::from_secs(1), Duration::from_millis(1), || {
        attempts += 1;
        if attempts == 1 {
            return Err(io::Error::new(io::ErrorKind::NotFound, "HID 接口未就绪"));
        }
        Ok(42)
    });
    assert_eq!(result.unwrap(), 42);
    assert_eq!(attempts, 2);
}

#[test]
fn open_returns_the_error_when_there_is_no_retry_window() {
    let mut attempts = 0;
    let result = crate::wait::retry(
        Duration::ZERO,
        Duration::from_millis(1),
        || -> io::Result<()> {
            attempts += 1;
            Err(io::Error::new(io::ErrorKind::NotFound, "HID 接口未就绪"))
        },
    );
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
    assert_eq!(attempts, 1);
}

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
    let result = fresh_report(Duration::from_secs(2), false, |buffer, wait| {
        assert_eq!(wait, 0);
        calls += 1;
        match calls {
            // 先返回 0 结束排空，使错误落在等待闭包内，而不是排空循环的 `?`。
            1 => Ok(0),
            2 => Err(io::Error::new(io::ErrorKind::NotFound, "HID 句柄失效")),
            // 真实实现不会走到这里。若退化回“重试所有错误”，会读到空报告并最终
            // 返回 Ok(None)，下面的断言随即失败。
            _ => {
                buffer[0] = 0;
                Ok(0)
            }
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
fn unchanged_enumeration_keeps_the_inventory_generation() {
    let path = Path::new(env!("PADNORM_RUNTIME_DIR")).join("SDL3.dll");
    let mut hid = HidBackend::load(&path).unwrap();
    let (first, generation) = hid.devices();
    let first = first.to_vec();
    // 强制节流到期触发重枚举；清单内容不变时代数不得递增。
    hid.next_scan = Instant::now();
    let (second, next_generation) = hid.devices();
    assert_eq!(first, second);
    assert_eq!(generation, next_generation);
}
