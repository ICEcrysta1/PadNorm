//! Windows 进程清单及 SDL3 和 LLVM-MinGW 运行库的 Cargo 构建入口。

use std::env;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use files::copy_if_changed;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let arch = env::var("CARGO_CFG_TARGET_ARCH").map_err(io::Error::other)?;
    if arch != "x86_64" {
        return Err(io::Error::other(format!(
            "PadNorm Windows 后端仅支持 x86_64，当前目标架构为 {arch}"
        )));
    }
    let target = env::var("TARGET").map_err(io::Error::other)?;
    if target != "x86_64-pc-windows-gnullvm" {
        return Err(io::Error::other(format!(
            "PadNorm Windows 后端需要 x86_64-pc-windows-gnullvm，当前 Cargo 目标为 {target}。请使用 README.md 中显式选择 GNULLVM 的 Cargo 命令"
        )));
    }

    let out = PathBuf::from(
        env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo 未提供 OUT_DIR"))?,
    );
    let profile = padnorm_build::profile_dir(&out)?;
    padnorm_build::stage_sdl(profile, "windows")?;

    build_manifest(&out)?;
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static:+whole-archive=padnorm_windows_manifest");

    let compiler = padnorm_build::target_tool("CC")?;
    println!("cargo:rerun-if-changed={}", compiler.display());
    let output = Command::new(compiler)
        .arg("--print-file-name=../bin/libunwind.dll")
        .output()?;
    let unwind = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    if !output.status.success() || !unwind.is_absolute() || !unwind.is_file() {
        return Err(io::Error::other("查找 LLVM 运行库失败"));
    }

    println!("cargo:rerun-if-changed={}", unwind.display());
    println!(
        "cargo:rerun-if-changed={}",
        profile.join("libunwind.dll").display()
    );
    copy_if_changed(&unwind, profile, Path::new("libunwind.dll"))?;
    if env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_some() {
        println!(
            "cargo:rustc-env=PADNORM_BUILT_SDL_LIBRARY={}",
            profile.join("SDL3.dll").display()
        );
    }
    Ok(())
}

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn build_manifest(out: &Path) -> io::Result<()> {
    let archiver = padnorm_build::target_tool("AR")?;
    println!("cargo:rerun-if-changed=padnorm.manifest");
    println!("cargo:rerun-if-changed={}", archiver.display());
    let object = padnorm_build::compile_windows_resource(
        out,
        "windows-utf8",
        "1 24 \"padnorm.manifest\"\n",
    )?;
    let status = Command::new(archiver)
        .current_dir(out)
        .args(["crs", "libpadnorm_windows_manifest.a"])
        .arg(object)
        .status()?;
    if !status.success() {
        return Err(io::Error::other("打包 Windows UTF-8 进程清单失败"));
    }
    Ok(())
}
