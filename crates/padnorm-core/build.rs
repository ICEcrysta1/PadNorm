use std::env;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() -> Result<(), env::VarError> {
    println!("cargo:rustc-check-cfg=cfg(padnorm_desktop)");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("DEP_PADNORM_PLATFORM_DESKTOP")? == "true" {
        println!("cargo:rustc-cfg=padnorm_desktop");
    }
    Ok(())
}
