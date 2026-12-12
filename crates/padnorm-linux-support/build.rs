//! 检查 Linux 后端的目标架构。

use std::env;
use std::io;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return Ok(());
    }
    let arch = env::var("CARGO_CFG_TARGET_ARCH").map_err(io::Error::other)?;
    if arch != "x86_64" {
        return Err(io::Error::other(format!(
            "PadNorm Linux 后端仅支持 x86_64，当前目标架构为 {arch}"
        )));
    }

    Ok(())
}
