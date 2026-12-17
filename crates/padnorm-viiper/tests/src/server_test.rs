//! 使用宿主构建部署的 VIIPER 运行库验证 USB/IP 监听。

use std::io;
use std::io::Read;
use std::io::Write;
use std::net::Ipv4Addr;
use std::net::TcpListener;
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use padnorm_gamepad::models::OutputKind;

use super::UsbIpServer;
use crate::Endpoint;
use crate::Error;
use crate::UsbOutput;

/// 验证切换期间两个服务可并存，释放后端口可重新绑定，以及端口占用错误。
#[test]
fn listener_lifecycle() -> io::Result<()> {
    let library_path = Path::new(env!("PADNORM_BUILT_VIIPER_LIBRARY"));
    // 仅在进程内创建总线和虚拟设备，禁止挂接本机 USB/IP 驱动。
    let mut previous: Option<Endpoint> = None;
    for kind in OutputKind::ALL
        .into_iter()
        .map(UsbOutput::Gamepad)
        .chain([UsbOutput::Keyboard, UsbOutput::Mouse])
    {
        let (endpoint, port, bus) = Endpoint::loopback(kind)?;
        assert_eq!(endpoint.kind(), kind);
        assert_eq!(endpoint.feedback().motors, [0; 2]);
        let server = &endpoint.server;
        assert_eq!((port, bus), (server.port, server.bus));
        assert_ne!(server.port, 0);
        if let Some(old) = previous.take() {
            assert!(Arc::ptr_eq(&server.library, &old.server.library));
            assert_ne!(server.bus, old.server.bus);
            let port = old.server.port;
            assert_ne!(server.port, port);
            drop(old);
            drop(TcpListener::bind((Ipv4Addr::LOCALHOST, port))?);
        }
        // USB/IP 1.1.1 的设备清单查询必须收到成功响应，且只发布当前端点。
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port))?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.write_all(&[1, 0x11, 0x80, 5, 0, 0, 0, 0])?;
        let mut response = [0; 12];
        stream.read_exact(&mut response)?;
        assert_eq!(response, [1, 0x11, 0, 5, 0, 0, 0, 0, 0, 0, 0, 1]);
        // USB/IP 设备项的路径、总线 ID 和三个 u32 后依次为大端 VID、PID。
        const ID_OFFSET: usize = 256 + 32 + 3 * 4;
        let mut descriptor = [0; ID_OFFSET + 4];
        stream.read_exact(&mut descriptor)?;
        assert_eq!(
            descriptor[256..288].split(|&b| b == 0).next().unwrap(),
            format!("{bus}-1").as_bytes()
        );
        let (vendor, product) = kind.usb_id();
        assert_eq!(
            &descriptor[ID_OFFSET..],
            &[vendor.to_be_bytes(), product.to_be_bytes()].concat(),
            "{kind:?}"
        );
        previous = Some(endpoint);
    }
    drop(previous);

    let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = occupied.local_addr()?.port();
    let mut server = unsafe { UsbIpServer::load(library_path, None)? };
    let Err(error) = server.bind(port) else {
        panic!("已占用的端口应绑定失败");
    };
    assert!(matches!(
        error
            .get_ref()
            .and_then(|error| error.downcast_ref::<Error>()),
        Some(Error::UsbIpStart(_))
    ));
    assert_eq!(server.handle, 0);
    drop(occupied);
    server.bind(port)?;
    assert_eq!(server.port, port);
    Ok(())
}

/// 同一条 USB/IP 路径验证所有端点，不挂接系统驱动。
#[test]
fn queued_inputs_preserve_edges_and_release() -> io::Result<()> {
    use OutputKind::*;
    use UsbOutput::*;
    use padnorm_gamepad::AxisOutput;
    use padnorm_gamepad::GamepadButton;
    use padnorm_gamepad::GamepadOutput;
    use padnorm_plugin_api::Axis;
    use padnorm_plugin_api::ButtonState;
    use padnorm_plugin_api::TouchpadContact;

    use crate::Frame;
    use crate::KeyboardState;
    use crate::MouseState;

    for kind in OutputKind::ALL
        .into_iter()
        .map(Gamepad)
        .chain([Keyboard, Mouse])
    {
        let (mut endpoint, port, bus) = Endpoint::loopback(kind)?;
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut request = [0; 40];
        request[..4].copy_from_slice(&[1, 0x11, 0x80, 3]);
        let id = format!("{bus}-1");
        request[8..8 + id.len()].copy_from_slice(id.as_bytes());
        stream.write_all(&request)?;
        let mut imported = [0; 320];
        stream.read_exact(&mut imported)?;
        assert_eq!(imported[..8], [1, 0x11, 0, 3, 0, 0, 0, 0]);
        let mut serial = 0_u32;
        let mut transfer = |ep, out: &[u8]| -> io::Result<Vec<u8>> {
            serial += 1;
            let mut urb = [0; 48];
            let input = out.is_empty();
            let size = if input { 64 } else { out.len() as u32 };
            for (index, word) in [1, serial, bus << 16 | 1, u32::from(input), ep, 0, size]
                .into_iter()
                .enumerate()
            {
                urb[index * 4..][..4].copy_from_slice(&word.to_be_bytes());
            }
            stream.write_all(&urb)?;
            stream.write_all(out)?;
            stream.read_exact(&mut urb)?;
            assert_eq!(urb[..4], 3_u32.to_be_bytes());
            assert_eq!(urb[4..8], serial.to_be_bytes());
            assert_eq!(urb[20..24], [0; 4]);
            let length = u32::from_be_bytes(urb[24..28].try_into().unwrap());
            assert!(length <= 64);
            let mut report = vec![0; if input { length as usize } else { 0 }];
            stream.read_exact(&mut report)?;
            Ok(report)
        };
        // Switch 2 Pro 需要先通过批量端点开启输入报告。
        if kind == Gamepad(NintendoSwitch2Pro) {
            transfer(2, &[3, 0, 1, 0x0d, 0, 0, 0, 0])?;
        }
        let (ep, index, mask) = match kind {
            Keyboard => (1, 3, 0x10),
            Mouse => (1, 0, 1),
            Gamepad(Xbox360) => (1, 3, 0x10),
            Gamepad(NintendoSwitch2Pro) => (1, 3, 1),
            Gamepad(DualShock4) => (4, 5, 0x20),
            Gamepad(DualSense | DualSenseEdge) => (4, 8, 0x20),
        };
        let mut poll = || transfer(ep, &[]);
        let neutral = poll()?;
        assert_eq!(neutral[index] & mask, 0);
        let mut keys = KeyboardState::default();
        keys.press(0x04);
        let idle = GamepadOutput::default();
        let mut pad = GamepadOutput::default();
        pad.buttons[GamepadButton::South.into()].pressed = true;
        let frame = |down| match kind {
            Keyboard => Frame::Keyboard(if down { keys } else { KeyboardState::default() }),
            Mouse => Frame::Mouse(MouseState {
                buttons: u8::from(down),
                ..Default::default()
            }),
            Gamepad(_) => Frame::Gamepad(if down { &pad } else { &idle }),
        };

        // 暂停轮询，超过旧的 64 帧容量和新的 128 帧上限后，只保留最近 64 次完整点按。
        for _ in 0..65 {
            endpoint.submit(frame(true))?;
            endpoint.submit(frame(true))?;
            endpoint.submit(frame(false))?;
        }
        for _ in 0..64 {
            assert_eq!(poll()?[index] & mask, mask, "{kind:?}");
            assert_eq!(poll()?[index] & mask, 0, "{kind:?}");
        }
        assert_eq!(poll()?[index] & mask, 0, "{kind:?}");

        match kind {
            Keyboard => {
                keys.press(0xe1);
                keys.press(0xe8);
                endpoint.submit(Frame::Keyboard(keys))?;
                let mut expected = [0; 35];
                expected[0] = 1;
                assert_eq!(neutral, expected);
                expected[1] = 2;
                expected[3] = 16;
                assert_eq!(poll()?, expected);
                assert_eq!(poll()?, [2, 8]);
            }
            Mouse => {
                assert_eq!(neutral, [0; 9]);
                for _ in 0..2 {
                    endpoint.submit(Frame::Mouse(MouseState {
                        buttons: 0x1f,
                        wheel: 1,
                        pan: -1,
                        ..Default::default()
                    }))?;
                }
                for _ in 0..2 {
                    assert_eq!(poll()?, [0x1f, 0, 0, 0, 0, 1, 0, 255, 255]);
                }
                assert_eq!(poll()?, [0x1f, 0, 0, 0, 0, 0, 0, 0, 0]);
            }
            Gamepad(model) => {
                // 同一按键状态下只取最新摇杆位置，回中不能排在历史移动之后。
                let mut stick = pad.stick(Axis::LeftStick);
                for x in [-1.0, 0.25, 1.0] {
                    stick.position[0] = x;
                    pad.axes[Axis::LeftStick] = AxisOutput::Stick(stick);
                    endpoint.submit(Frame::Gamepad(&pad))?;
                }
                endpoint.submit(Frame::Gamepad(&idle))?;
                let moved = poll()?;
                assert_eq!(moved[index] & mask, mask);
                assert_eq!(
                    moved[match model {
                        Xbox360 | NintendoSwitch2Pro => 6,
                        _ => 1,
                    }],
                    255
                );
                assert_eq!(poll()?[index] & mask, 0);

                if model != NintendoSwitch2Pro {
                    let mut trigger = GamepadOutput::default();
                    for value in [5, 190, 0] {
                        trigger.axes[Axis::LeftTrigger] = AxisOutput::Trigger(ButtonState {
                            pressed: false,
                            value,
                        });
                        endpoint.submit(Frame::Gamepad(&trigger))?;
                    }
                    let offset = match model {
                        Xbox360 => 4,
                        DualShock4 => 8,
                        _ => 5,
                    };
                    assert_eq!(poll()?[offset], 190);
                    assert_eq!(poll()?[offset], 0);
                }
                if matches!(model, DualSense | DualSenseEdge | DualShock4) {
                    let mut touch = GamepadOutput::default();
                    for id in [1, 2] {
                        touch.touchpads.first = Some([
                            Some(TouchpadContact {
                                id,
                                x: 0.5,
                                y: 0.5,
                                pressure: 1.0,
                            }),
                            None,
                        ]);
                        endpoint.submit(Frame::Gamepad(&touch))?;
                    }
                    endpoint.submit(Frame::Gamepad(&idle))?;
                    let offset = if model == DualShock4 { 35 } else { 33 };
                    for released in [false, true, false, true] {
                        assert_eq!(poll()?[offset] & 0x80 != 0, released);
                    }
                }
                endpoint.submit(Frame::Gamepad(&pad))?;
                assert_eq!(poll()?[index] & mask, mask);
            }
        }

        std::thread::scope(|scope| -> io::Result<()> {
            let released = scope.spawn(move || endpoint.release());
            // 等待中立帧，键盘还需确认第二份媒体键报告已写回。
            while poll()?[index] & mask != 0 {
                assert!(!released.is_finished());
            }
            if kind == Keyboard {
                assert!(!released.is_finished());
                assert_eq!(poll()?, [2, 0]);
            }
            released.join().unwrap()
        })?;
    }
    Ok(())
}
