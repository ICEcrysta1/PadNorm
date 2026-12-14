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

/// 验证切换期间两个服务可并存，释放后端口可重新绑定，以及端口占用错误。
#[test]
fn listener_lifecycle() -> io::Result<()> {
    let library_path = Path::new(env!("PADNORM_BUILT_VIIPER_LIBRARY"));
    // 仅在进程内创建总线和虚拟设备，禁止挂接本机 USB/IP 驱动。
    let mut previous: Option<Endpoint> = None;
    for kind in OutputKind::ALL {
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
