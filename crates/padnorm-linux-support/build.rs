//! 构建并部署 Linux 原生手柄运行库。

use std::env;
use std::io;
use std::path::PathBuf;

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

    let out = PathBuf::from(
        env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo 未提供 OUT_DIR"))?,
    );
    let profile = padnorm_build::profile_dir(&out)?;
    padnorm_build::stage_sdl(profile, "linux")?;
    if env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_some() {
        println!(
            "cargo:rustc-env=PADNORM_BUILT_SDL_LIBRARY={}",
            profile.join("libSDL3.so.0").display()
        );
    }
    Ok(())
}
