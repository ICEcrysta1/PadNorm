//! 使用宿主构建部署的 VIIPER 运行库验证 USB/IP 监听。

use std::io;
use std::net::Ipv4Addr;
use std::net::TcpListener;
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;

use super::UsbIpServer;
use crate::Error;

#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
pub fn built_library() -> &'static Path {
    Path::new(env!("PADNORM_BUILT_VIIPER_LIBRARY"))
}

/// 验证切换期间两个服务可并存，释放后端口可重新绑定，以及端口占用错误。
///
/// # Safety
///
/// 路径须指向采用本包所绑定 ABI 的可信 VIIPER 库。
pub unsafe fn assert_listener_lifecycle(library_path: &Path) -> io::Result<()> {
    let mut server = unsafe { UsbIpServer::load(library_path, None)? };
    server.start(0)?;
    let port = server.port;
    assert_ne!(port, 0);
    drop(TcpStream::connect((Ipv4Addr::LOCALHOST, port))?);
    let mut replacement = unsafe { UsbIpServer::load(library_path, None)? };
    assert!(Arc::ptr_eq(&server.library, &replacement.library));
    replacement.start(0)?;
    assert_ne!(server.bus, replacement.bus);
    assert_ne!(port, replacement.port);
    drop(server);
    drop(TcpStream::connect((Ipv4Addr::LOCALHOST, replacement.port))?);
    drop(replacement);
    drop(TcpListener::bind((Ipv4Addr::LOCALHOST, port))?);

    let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mut server = unsafe { UsbIpServer::load(library_path, None)? };
    let Err(error) = server.bind(occupied.local_addr()?.port()) else {
        panic!("已占用的端口应绑定失败");
    };
    assert!(matches!(
        error
            .get_ref()
            .and_then(|error| error.downcast_ref::<Error>()),
        Some(Error::UsbIpStart(_))
    ));
    Ok(())
}
