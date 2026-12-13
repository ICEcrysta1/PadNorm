//! 为当前 Cargo 目标部署 SDL 和许可证。

use std::env;
use std::io;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    let target = env::var("CARGO_CFG_TARGET_OS").map_err(io::Error::other)?;
    let (cache, library) = match target.as_str() {
        "windows" => ("sdl3", "SDL3.dll"),
        "linux" => {
            println!("cargo:rerun-if-env-changed=CC");
            println!("cargo:rerun-if-env-changed=CPATH");
            ("sdl3_linux", "libSDL3.so.0")
        }
        _ => return Ok(()),
    };
    let out = padnorm_build::out_dir()?;
    let profile = padnorm_build::profile_dir(&out)?;
    let cache = profile.with_file_name(cache);
    let status = padnorm_build::run_python("scripts/prepare_sdl.py", |python| {
        python.arg(&target).arg(&cache).status()
    })?;
    if !status.success() {
        return Err(io::Error::other("准备 SDL3 运行库失败"));
    }
    for (source, relative) in [
        (library, library),
        ("LICENSE.txt", "licenses/SDL3/LICENSE.txt"),
        ("HIDAPI-LICENSE.txt", "licenses/SDL3/HIDAPI-LICENSE.txt"),
        ("YUV2RGB-LICENSE.txt", "licenses/SDL3/YUV2RGB-LICENSE.txt"),
    ] {
        padnorm_build::stage_file(&cache.join(source), profile, relative)?;
    }
    println!("cargo:rustc-env=PADNORM_SDL_LIBRARY={library}");
    println!(
        "cargo:rustc-env=PADNORM_BUILT_SDL_LIBRARY={}",
        profile.join(library).display()
    );
    Ok(())
}
