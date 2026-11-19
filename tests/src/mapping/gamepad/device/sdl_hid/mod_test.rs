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

    let mut reads = [
        (false, stale_press.as_bytes().as_slice()),
        (false, &[0xff][..]),
        (false, &[][..]),
        (true, fresh_release.as_bytes().as_slice()),
    ]
    .into_iter();
    let initial = fresh_report(Duration::from_secs(2), false, |buffer, wait| {
        let (waits, report) = reads.next().unwrap();
        assert_eq!(wait > 0, waits);
        buffer[..report.len()].copy_from_slice(report);
        Ok(report.len())
    })
    .unwrap();

    assert_eq!(initial, Some(fresh_release));
    assert!(reads.next().is_none());
}
