use std::env;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() -> Result<(), env::VarError> {
    println!("cargo:rerun-if-changed=build.rs");
    for capability in ["desktop", "uinput"] {
        println!("cargo:rustc-check-cfg=cfg(padnorm_{capability})");
        let variable = format!("DEP_PADNORM_PLATFORM_{}", capability.to_ascii_uppercase());
        if env::var(variable)? == "true" {
            println!("cargo:rustc-cfg=padnorm_{capability}");
        }
    }
    Ok(())
}
