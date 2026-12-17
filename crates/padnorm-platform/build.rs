//! 声明目标平台提供的编译能力。

use std::env;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(padnorm_desktop)");
    let target = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let desktop = matches!(target.as_str(), "windows" | "linux");
    if desktop {
        println!("cargo::rustc-cfg=padnorm_desktop");
    }
    println!("cargo::metadata=desktop={desktop}");
    let uinput = target == "linux";
    println!("cargo::metadata=uinput={uinput}");
}
