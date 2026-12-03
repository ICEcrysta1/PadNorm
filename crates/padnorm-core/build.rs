use std::env;
use std::io;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() -> io::Result<()> {
    println!("cargo:rustc-check-cfg=cfg(padnorm_desktop)");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
            return Err(io::Error::other("PadNorm 仅支持 Windows x64"));
        }
        println!("cargo:rustc-cfg=padnorm_desktop");
    }
    Ok(())
}
