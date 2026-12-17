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
fn stalled_host_keeps_endpoint_and_times_out_on_release() -> io::Result<()> {
    let (events, received) = Output::capture();
    let (endpoint, _, _) = Endpoint::loopback(UsbOutput::Keyboard)?;
    let idle = KeyboardState::default();
    let mut input = Input::<KeyboardState> {
        connected: Some((endpoint, idle)),
        ..Default::default()
    };
    let mut pressed = idle;
    pressed.press(crate::mapping::KeyboardKey::ShiftRight);
    // 主机不轮询并超过端点容量，映射线程仍能提交最新状态，挂接不受影响。
    for _ in 0..100 {
        for next in [pressed, idle] {
            input.sync(
                true,
                next,
                &events,
                |_| panic!("端点不应重建"),
                |keys, _| Frame::Keyboard(keys.report()),
            );
            assert_eq!(input.connected.as_ref().map(|(_, held)| *held), Some(next));
        }
    }
    assert!(received.try_recv().is_err());
    input.stop(&events);
    assert!(matches!(
        received.recv_timeout(Duration::from_secs(3)),
        Ok(crate::integrations::output::Event::Diagnostic { .. })
    ));
    input.finish();
    Ok(())
}
