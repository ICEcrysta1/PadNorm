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
    let (resume, wait) = mpsc::channel();
    let (done, completed) = mpsc::channel();
    input.sync(
        true,
        idle,
        &events,
        |cancelled| {
            open_input(move || {
                // 模拟直到会话退出后才返回的驱动调用。
                wait.recv_timeout(Duration::from_secs(2)).unwrap();
                let (endpoint, port, _) = Endpoint::loopback(UsbOutput::Keyboard)?;
                done.send((cancelled.load(Ordering::Relaxed), port))
                    .unwrap();
                Ok(endpoint)
            })
        },
        encode,
    );
    input.sync(true, idle, &events, unexpected, encode);
    input.sync(false, idle, &events, unexpected, encode);
    input.finish();
    resume.send(()).unwrap();
    let (cancelled, port) = completed.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(cancelled);
    // 接收方已退出，工作线程应自行释放迟到的端点及监听端口。
    fs_kit::wait::retry(Duration::from_secs(2), Duration::from_millis(10), || {
        std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
    })
    .unwrap();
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
    let mut input = Input::<KeyboardState> {
        opening: Some(open_input(move || Ok(endpoint))?),
        ..Default::default()
    };
    let unexpected = |_| panic!("端点不应重建");
    let encode = |keys: KeyboardState, _| Frame::Keyboard(keys.report());
    fs_kit::wait::wait_for(Duration::from_secs(2), Duration::from_millis(1), || {
        input.sync(true, idle, &events, unexpected, encode);
        Ok(input.connected.is_some().then_some(()))
    })?
    .expect("后台端点未交给会话");
    let mut next = idle;
    next.press(crate::mapping::KeyboardKey::ShiftRight);
    for state in [next, next, idle, idle] {
        input.sync(true, state, &events, unexpected, encode);
    }
    assert_eq!(input.connected.as_ref().map(|(_, held)| *held), Some(idle));
    assert_eq!(input.pending, [next, idle]);
    assert!(received.try_recv().is_err());
    for _ in 0..64 {
        input.sync(true, next, &events, unexpected, encode);
        input.sync(true, idle, &events, unexpected, encode);
    }
    assert_eq!(input.pending.len(), 64);
    assert_eq!(input.pending.back(), Some(&idle));

    // 主机一直不轮询时，释放应超时并记录诊断，退出不应卡住。
    input.stop(&events);
    assert!(input.pending.is_empty());
    assert!(matches!(
        received.recv_timeout(Duration::from_secs(3)),
        Ok(crate::integrations::output::Event::Diagnostic { .. })
    ));
    input.finish();
    Ok(())
}

#[test]
fn stalled_mouse_replays_clicks_and_wheel_edges_once() -> io::Result<()> {
    use crate::mapping::MouseAction;

    let idle = MouseState::default();
    let mut pressed = idle;
    pressed.press(MouseAction::Left);
    pressed.press(MouseAction::WheelUp);
    let mut held = idle;
    let mut pending = VecDeque::new();
    for next in [pressed, pressed, idle, pressed, idle] {
        submit_input(&mut held, &mut pending, next, |_, _| Ok(false))?;
    }
    let mut reports = Vec::new();
    for _ in 0..5 {
        submit_input(&mut held, &mut pending, idle, |state, previous| {
            let report = state.report(previous);
            reports.push((report.buttons, report.wheel));
            Ok(true)
        })?;
    }
    assert_eq!(reports, [(1, 1), (0, 0), (1, 1), (0, 0)]);
    assert!(pending.is_empty());
    assert_eq!(held, idle);
    Ok(())
}
