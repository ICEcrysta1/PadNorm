use std::cell::Cell;

use super::*;

#[test]
fn wait_until_returns_ready_on_first_success() {
    let calls = Cell::new(0);
    let outcome = wait_until(
        None,
        Duration::from_millis(50),
        |_| {
            calls.set(calls.get() + 1);
            Ok::<_, io::Error>(Some(7))
        },
        || false,
    )
    .unwrap();
    assert_eq!(outcome, WaitOutcome::Ready(7));
    assert_eq!(calls.get(), 1, "条件成立后不得继续轮询");
}

#[test]
fn wait_until_reports_timeout_after_attempting_once_with_zero_deadline() {
    let calls = Cell::new(0);
    let outcome = wait_until(
        Some(Instant::now()),
        Duration::from_millis(50),
        |chunk| {
            assert!(chunk.is_zero());
            calls.set(calls.get() + 1);
            Ok::<Option<u8>, io::Error>(None)
        },
        || false,
    )
    .unwrap();
    assert_eq!(outcome, WaitOutcome::TimedOut);
    assert_eq!(calls.get(), 1, "零超时仍至少执行一次");
}

#[test]
fn wait_until_skips_the_poll_when_already_interrupted() {
    let outcome = wait_until(
        None,
        Duration::from_millis(50),
        |_| -> io::Result<Option<()>> {
            panic!("停止标志已置位时不得执行阻塞探测")
        },
        || true,
    )
    .unwrap();
    assert_eq!(outcome, WaitOutcome::Interrupted);
}

#[test]
fn wait_until_reports_interruption_without_waiting_for_deadline() {
    let stop = Cell::new(false);
    let outcome = wait_until(
        Some(Instant::now() + Duration::from_secs(30)),
        Duration::from_millis(50),
        |_| {
            // 模拟“被中断”发生在首轮之后，避免依赖真实时间。
            stop.set(true);
            Ok::<Option<u8>, io::Error>(None)
        },
        || stop.get(),
    )
    .unwrap();
    assert_eq!(outcome, WaitOutcome::Interrupted);
}

#[test]
fn wait_until_propagates_poll_error_without_retrying() {
    let calls = Cell::new(0);
    let result = wait_until(
        Some(Instant::now() + Duration::from_secs(30)),
        Duration::from_millis(50),
        |_| {
            calls.set(calls.get() + 1);
            Err::<Option<()>, _>(io::Error::new(io::ErrorKind::NotFound, "句柄失效"))
        },
        || false,
    );
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
    assert_eq!(calls.get(), 1, "真实错误不得重试");
}

#[test]
fn wait_until_prefers_ready_over_a_later_stop_flag() {
    // 同一轮内结果与停止标志同时为真时，结果优先，避免丢弃已到达的数据。
    let stop = Cell::new(false);
    let outcome = wait_until(
        None,
        Duration::from_millis(50),
        |_| {
            stop.set(true);
            Ok::<_, io::Error>(Some("report"))
        },
        || stop.get(),
    )
    .unwrap();
    assert_eq!(outcome, WaitOutcome::Ready("report"));
}

#[test]
fn pause_returns_interrupted_before_sleeping() {
    let started = Instant::now();
    let outcome = pause(
        Instant::now() + Duration::from_secs(30),
        Duration::from_millis(50),
        || true,
    );
    assert_eq!(outcome, WaitOutcome::Interrupted);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "停止标志已置位时不得睡满截止时间"
    );
}

#[test]
fn pause_returns_timed_out_at_deadline() {
    let outcome = pause(Instant::now(), Duration::from_millis(50), || false);
    assert_eq!(outcome, WaitOutcome::TimedOut);
}

#[test]
fn wait_for_returns_the_probe_result_and_does_not_swallow_errors() {
    let mut probes = [Ok(None), Ok(Some(3))].into_iter();
    let value = wait_for(Duration::from_secs(1), Duration::from_millis(1), || {
        probes.next().unwrap()
    })
    .unwrap();
    assert_eq!(value, Some(3));

    let error = wait_for(Duration::from_secs(1), Duration::from_millis(1), || {
        Err::<Option<()>, _>(io::Error::new(io::ErrorKind::NotFound, "句柄失效"))
    });
    assert_eq!(error.unwrap_err().kind(), io::ErrorKind::NotFound);
}

#[test]
fn wait_for_returns_none_when_the_probe_never_becomes_ready() {
    let value = wait_for(Duration::ZERO, Duration::from_millis(1), || {
        Ok::<Option<()>, io::Error>(None)
    })
    .unwrap();
    assert_eq!(value, None);
}

/// 时间行为是接口契约的一部分：就绪后必须立即返回，不得等满整个超时窗口。
/// 旧回归把 1ms 探测间隔做成了整整 1s 等待，结果断言仍然通过，所以这里断言耗时。
#[test]
fn wait_for_returns_as_soon_as_the_probe_is_ready_instead_of_sleeping_the_full_timeout() {
    let timeout = Duration::from_secs(2);
    let interval = Duration::from_millis(1);
    let mut probes = 0;
    let started = Instant::now();
    let value = wait_for(timeout, interval, || {
        probes += 1;
        if probes == 2 {
            Ok::<Option<u8>, io::Error>(Some(1))
        } else {
            Ok(None)
        }
    })
    .unwrap();
    let elapsed = started.elapsed();
    assert_eq!(value, Some(1));
    assert!(
        elapsed < Duration::from_millis(500),
        "第二次探测就绪时不得睡满超时窗口，实际耗时 {elapsed:?}"
    );
}

/// 未就绪时必须按间隔连续探测多次，而不是探测一次就睡到截止时间。
#[test]
fn wait_for_keeps_probing_at_each_interval_until_the_deadline() {
    let timeout = Duration::from_millis(120);
    let interval = Duration::from_millis(10);
    let probes = Cell::new(0);
    let value = wait_for(timeout, interval, || {
        probes.set(probes.get() + 1);
        Ok::<Option<()>, io::Error>(None)
    })
    .unwrap();
    assert_eq!(value, None);
    assert!(
        probes.get() >= 3,
        "间隔 10ms、超时 120ms 应探测多次，实际只有 {} 次",
        probes.get()
    );
}

/// 等待总时长不应明显超过截止时间；区间按切片收敛，不会额外多等若干个间隔。
#[test]
fn wait_for_does_not_overshoot_the_deadline_by_more_than_scheduling_slack() {
    let timeout = Duration::from_millis(80);
    let started = Instant::now();
    wait_for(timeout, Duration::from_millis(20), || {
        Ok::<Option<()>, io::Error>(None)
    })
    .unwrap();
    let elapsed = started.elapsed();
    assert!(
        elapsed < timeout + Duration::from_millis(300),
        "耗时 {elapsed:?} 明显超出 {timeout:?} 的截止时间"
    );
}

/// 真实错误必须立即终止等待，不占用剩余的重试窗口。
#[test]
fn wait_for_aborts_immediately_on_a_real_error() {
    let started = Instant::now();
    let error = wait_for(Duration::from_secs(2), Duration::from_millis(1), || {
        Err::<Option<()>, _>(io::Error::new(io::ErrorKind::NotFound, "句柄失效"))
    });
    assert_eq!(error.unwrap_err().kind(), io::ErrorKind::NotFound);
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "真实错误不得进入重试窗口"
    );
}

#[test]
fn retry_returns_last_error_after_the_window_expires() {
    let mut attempts = 0;
    let result = retry(
        Duration::ZERO,
        Duration::from_millis(1),
        || -> io::Result<()> {
            attempts += 1;
            Err(io::Error::new(io::ErrorKind::NotFound, "未就绪"))
        },
    );
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
    assert_eq!(attempts, 1, "零超时只尝试一次");
}

#[test]
fn retry_stops_at_the_first_success() {
    let mut attempts = 0;
    let value = retry(Duration::from_secs(1), Duration::from_millis(1), || {
        attempts += 1;
        if attempts < 3 {
            Err(attempts)
        } else {
            Ok(attempts)
        }
    })
    .unwrap();
    assert_eq!(value, 3);
    assert_eq!(attempts, 3);
}
