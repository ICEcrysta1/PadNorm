//! 为当前 Cargo 目标部署 SDL 和许可证。

use std::env;
use std::io;
use std::path::PathBuf;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    let target = env::var("CARGO_CFG_TARGET_OS").map_err(io::Error::other)?;
    let library = match target.as_str() {
        "windows" => "SDL3.dll",
        "linux" => "libSDL3.so.0",
        _ => return Ok(()),
    };
    let out = PathBuf::from(
        env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo 未提供 OUT_DIR"))?,
    );
    let profile = padnorm_build::profile_dir(&out)?;
    padnorm_build::stage_sdl(profile, &target)?;
    println!("cargo:rustc-env=PADNORM_SDL_LIBRARY={library}");
    println!(
        "cargo:rustc-env=PADNORM_BUILT_SDL_LIBRARY={}",
        profile.join(library).display()
    );
    Ok(())
}
