//! Windows 进程清单及 SDL3 和 LLVM-MinGW 运行库的 Cargo 构建入口。

use std::env;
use std::fs;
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
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
        return Err(io::Error::other("SDL3 运行库仅支持 Windows x64"));
    }
    println!("cargo:rerun-if-env-changed=PATH");

    let out = PathBuf::from(
        env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo 未提供 OUT_DIR"))?,
    );
    let profile = out
        .ancestors()
        .find(|path| path.ends_with("build"))
        .and_then(Path::parent)
        .ok_or_else(|| io::Error::other("Cargo 输出路径缺少构建配置目录"))?;
    let cache = profile.with_file_name("sdl3");
    let script = Path::new("scripts/prepare_sdl.py");
    println!("cargo:rerun-if-changed={}", script.display());
    let (venv, system_python) = if cfg!(windows) {
        ("../../.venv/Scripts/python.exe", "python.exe")
    } else {
        ("../../.venv/bin/python3", "python3")
    };
    let run = |python| {
        Command::new(python)
            .args(["-I", "-S", "-X", "utf8"])
            .arg(script)
            .arg(&cache)
            .status()
    };
    let status = run(system_python).or_else(|error| {
        if error.kind() == io::ErrorKind::NotFound && Path::new(venv).is_file() {
            println!("cargo:rerun-if-changed={venv}");
            run(venv)
        } else {
            Err(error)
        }
    })?;
    if !status.success() {
        return Err(io::Error::other("准备 SDL3 运行库失败"));
    }

    let compiler = env::var_os("PATH")
        .iter()
        .flat_map(env::split_paths)
        .map(|directory| directory.join("x86_64-w64-mingw32-clang.exe"))
        .find(|path| path.is_file())
        .ok_or_else(|| io::Error::other("请将 LLVM-MinGW 的 bin 加入 PATH"))?;
    println!("cargo:rerun-if-changed={}", compiler.display());
    build_manifest(&compiler, &out)?;
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static:+whole-archive=padnorm_windows_manifest");

    let mut unwind = compiler.with_file_name("../x86_64-w64-mingw32/bin/libunwind.dll");
    if !unwind.try_exists()? {
        let output = Command::new(&compiler)
            .arg("--print-file-name=../bin/libunwind.dll")
            .output()?;
        if !output.status.success() {
            return Err(io::Error::other("查找 LLVM 运行库失败"));
        }
        unwind = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    }

    for (source, relative) in [
        (cache.join("SDL3.dll"), "SDL3.dll"),
        (cache.join("LICENSE.txt"), "licenses/SDL3/LICENSE.txt"),
        (unwind, "libunwind.dll"),
    ] {
        println!("cargo:rerun-if-changed={}", source.display());
        println!(
            "cargo:rerun-if-changed={}",
            profile.join(relative).display()
        );
        copy_if_changed(&source, profile, Path::new(relative))?;
    }
    if env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_some() {
        println!(
            "cargo:rustc-env=PADNORM_BUILT_SDL_LIBRARY={}",
            profile.join("SDL3.dll").display()
        );
    }
    Ok(())
}

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
#[expect(
    clippy::disallowed_methods,
    reason = "在 Cargo 的 OUT_DIR 生成 Windows 链接资源"
)]
fn build_manifest(compiler: &Path, out: &Path) -> io::Result<()> {
    let manifest_dir = env::current_dir()?;
    let windres = compiler.with_file_name("x86_64-w64-mingw32-windres.exe");
    let archiver = compiler.with_file_name("llvm-ar.exe");
    println!("cargo:rerun-if-changed=padnorm.manifest");
    println!("cargo:rerun-if-changed={}", windres.display());
    println!("cargo:rerun-if-changed={}", archiver.display());
    fs::write(out.join("windows-utf8.rc"), b"1 24 \"padnorm.manifest\"\n")?;
    let status = Command::new(windres)
        .current_dir(out)
        .arg("-I")
        .arg(manifest_dir)
        .args([
            "-i",
            "windows-utf8.rc",
            "-o",
            "windows-utf8.o",
            "-O",
            "coff",
        ])
        .status()?;
    if !status.success() {
        return Err(io::Error::other("编译 Windows UTF-8 进程清单失败"));
    }
    let status = Command::new(archiver)
        .current_dir(out)
        .args(["crs", "libpadnorm_windows_manifest.a", "windows-utf8.o"])
        .status()?;
    if !status.success() {
        return Err(io::Error::other("打包 Windows UTF-8 进程清单失败"));
    }
    Ok(())
}
