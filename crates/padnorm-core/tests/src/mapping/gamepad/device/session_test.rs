use super::*;

#[test]
fn input_retries_without_rebinding_and_cancels_pending_attach() {
    let (events, received) = Output::capture();
    let mut input = Input::<KeyboardState>::default();
    let encode = |keys: KeyboardState, _| Frame::Keyboard(keys.report());
    let idle = KeyboardState::default();
    let unexpected = |_| panic!("重复挂接或过早重试");

    input.sync(
        true,
        idle,
        &events,
        |_| Err(io::ErrorKind::NotConnected.into()),
        encode,
    );
    assert!(received.try_recv().is_ok());
    input.sync(true, idle, &events, unexpected, encode);
    input.retry_at = Some(Instant::now());
    let (send, wait) = std::sync::mpsc::channel();
    input.sync(
        true,
        idle,
        &events,
        |cancelled| {
            thread::Builder::new().spawn(move || {
                wait.recv_timeout(Duration::from_secs(2)).unwrap();
                assert!(cancelled.load(Ordering::Relaxed));
                Err(io::ErrorKind::Interrupted.into())
            })
        },
        encode,
    );
    input.sync(true, idle, &events, unexpected, encode);
    input.sync(false, idle, &events, unexpected, encode);
    send.send(()).unwrap();
    let result = input.opening.take().unwrap().join().unwrap();
    assert!(matches!(result, Err(error) if error.kind() == io::ErrorKind::Interrupted));
    assert!(received.try_recv().is_err());
}

#[test]
fn full_queue_keeps_endpoint_and_does_not_advance_held_state() -> io::Result<()> {
    let (events, received) = Output::capture();
    let (mut endpoint, _, _) = Endpoint::loopback(UsbOutput::Keyboard)?;
    let idle = KeyboardState::default();
    // 端点已提交首帧，不连接主机即可保持队列满。
    for _ in 1..64 {
        assert!(endpoint.submit(Frame::Keyboard(idle.report()))?);
    }
    let mut input = Input {
        connected: Some((endpoint, idle)),
        ..Default::default()
    };
    let mut next = idle;
    next.press(crate::mapping::KeyboardKey::ShiftRight);
    input.sync(
        true,
        next,
        &events,
        |_| panic!("端点不应重建"),
        |keys, _| Frame::Keyboard(keys.report()),
    );
    assert_eq!(input.connected.as_ref().map(|(_, held)| *held), Some(idle));
    assert!(received.try_recv().is_err());

    // 主机一直不轮询时，释放应超时并记录诊断，退出不应卡住。
    input.stop(&events);
    assert!(matches!(
        received.recv_timeout(Duration::from_secs(3)),
        Ok(crate::integrations::output::Event::Diagnostic { .. })
    ));
    input.finish();
    Ok(())
}
