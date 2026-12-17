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

/// 主机在按下和释放两次提交后才轮询，两个边沿都必须保留。
#[test]
fn keyboard_and_mouse_preserve_short_presses() -> io::Result<()> {
    use crate::Frame;
    use crate::KeyboardState;
    use crate::MouseState;

    let mut devices = Vec::new();
    for kind in [UsbOutput::Keyboard, UsbOutput::Mouse] {
        let (mut endpoint, port, bus) = Endpoint::loopback(kind)?;
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        // 本进程直接作为 USB/IP 客户端导入，不挂接系统驱动。
        let mut request = [0; 40];
        request[..4].copy_from_slice(&[1, 0x11, 0x80, 3]);
        let id = format!("{bus}-1");
        request[8..8 + id.len()].copy_from_slice(id.as_bytes());
        stream.write_all(&request)?;
        let mut imported = [0; 320];
        stream.read_exact(&mut imported)?;
        assert_eq!(imported[..8], [1, 0x11, 0, 3, 0, 0, 0, 0]);
        let mut serial = 0_u32;
        let mut poll = || -> io::Result<Vec<u8>> {
            serial += 1;
            let mut urb = [0; 48];
            for (index, word) in [1, serial, bus << 16 | 1, 1, 1, 0, 64]
                .into_iter()
                .enumerate()
            {
                urb[index * 4..][..4].copy_from_slice(&word.to_be_bytes());
            }
            stream.write_all(&urb)?;
            stream.read_exact(&mut urb)?;
            assert_eq!(urb[..4], 3_u32.to_be_bytes());
            assert_eq!(urb[4..8], serial.to_be_bytes());
            assert_eq!(urb[20..24], [0; 4]);
            let length = u32::from_be_bytes(urb[24..28].try_into().unwrap());
            assert!(length <= 64);
            let mut report = vec![0; length as usize];
            stream.read_exact(&mut report)?;
            Ok(report)
        };
        let neutral = poll()?;
        if kind == UsbOutput::Keyboard {
            let mut keys = KeyboardState::default();
            keys.press(0xe1);
            keys.press(0x04);
            keys.press(0xe8);
            endpoint.submit(Frame::Keyboard(keys))?;
            endpoint.submit(Frame::Keyboard(KeyboardState::default()))?;
            let mut expected = [0; 35];
            expected[0] = 1;
            assert_eq!(neutral, expected);
            expected[1] = 2;
            expected[3] = 16;
            assert_eq!(poll()?, expected);
            assert_eq!(poll()?, [2, 8]);
            assert_eq!(poll()?, neutral);
            assert_eq!(poll()?, [2, 0]);
        } else {
            assert_eq!(neutral, [0; 9]);
            endpoint.submit(Frame::Mouse(MouseState {
                buttons: 0x1f,
                wheel: 1,
                pan: -1,
                ..Default::default()
            }))?;
            endpoint.submit(Frame::Mouse(MouseState::default()))?;
            assert_eq!(poll()?, [0x1f, 0, 0, 0, 0, 1, 0, 255, 255]);
            assert_eq!(poll()?, neutral);
            assert_eq!(poll()?, neutral);
        }
        // 暂停轮询并填满队列，恢复后同一个端点必须可以继续提交。
        let pressed = || match kind {
            UsbOutput::Keyboard => {
                let mut keys = KeyboardState::default();
                keys.press(0x1a);
                keys.press(0xe8);
                Frame::Keyboard(keys)
            }
            _ => Frame::Mouse(MouseState {
                buttons: 1,
                ..Default::default()
            }),
        };
        for _ in 0..64 {
            assert!(endpoint.submit(pressed())?);
        }
        assert!(!endpoint.submit(pressed())?);
        assert_ne!(poll()?, neutral);
        assert!(endpoint.submit(pressed())?);
        if kind == UsbOutput::Keyboard {
            assert_eq!(poll()?, [2, 8]);
        }
        std::thread::scope(|scope| -> io::Result<()> {
            let released = scope.spawn(|| endpoint.release());
            for _ in 0..64 {
                assert_ne!(poll()?, neutral);
            }
            assert!(!released.is_finished());
            // 等待后台任务提交的释放帧，期间空闲报告仍保持原来的按键。
            while poll()? != neutral {
                assert!(!released.is_finished());
            }
            if kind == UsbOutput::Keyboard {
                assert!(!released.is_finished());
                assert_eq!(poll()?, [2, 0]);
            }
            released.join().unwrap()
        })?;
        devices.push((endpoint, stream));
    }
    Ok(())
}
