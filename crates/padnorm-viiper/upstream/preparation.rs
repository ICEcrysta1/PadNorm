// VIIPER 原生共享库的 Cargo 构建入口。

use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=upstream/preparation.rs");
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
        return Ok(());
    }
    let target = env::var("CARGO_CFG_TARGET_OS").map_err(io::Error::other)?;
    let (script, cache, library, compiler, mut command) = match target.as_str() {
        "windows" => {
            let mut powershell = Command::new("powershell.exe");
            powershell.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]);
            (
                "upstream/build_viiper_raw.ps1",
                "viiper_raw",
                "libVIIPER_raw.dll",
                "x86_64-w64-mingw32-clang.exe".to_owned(),
                powershell,
            )
        }
        "linux" => {
            if env::var_os("HOST") != env::var_os("TARGET") {
                return Err(io::Error::other(
                    "VIIPER Linux x86_64 共享库需要在对应的 Linux 宿主上构建",
                ));
            }
            println!("cargo:rerun-if-env-changed=CC");
            (
                "upstream/build_viiper_raw.sh",
                "viiper_raw_linux",
                "libVIIPER_raw.so",
                env::var("CC").unwrap_or_else(|_| "cc".to_owned()),
                Command::new("bash"),
            )
        }
        _ => return Ok(()),
    };

    println!("cargo:rerun-if-env-changed=PATH");
    println!("cargo:rerun-if-changed=upstream/raw.patch");
    println!("cargo:rerun-if-changed={script}");
    if let Some(compiler) = env::var_os("PATH")
        .iter()
        .flat_map(env::split_paths)
        .map(|directory| directory.join(&compiler))
        .find(|path| path.is_file())
    {
        println!("cargo:rerun-if-changed={}", compiler.display());
    }
    let out = PathBuf::from(
        env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo 未提供 OUT_DIR"))?,
    );
    let profile = out
        .ancestors()
        .find(|path| path.ends_with("build"))
        .and_then(Path::parent)
        .ok_or_else(|| io::Error::other("Cargo 输出路径缺少构建配置目录"))?;
    let cache = profile.with_file_name(cache);
    let source = cache.join(library);
    let destination = profile.join(library);
    for path in [
        &source,
        &destination,
        &cache.join("build.sha256"),
        &cache.join("libVIIPER_raw.h"),
    ] {
        println!("cargo:rerun-if-changed={}", path.display());
    }

    command.arg(script);
    if target == "windows" {
        command.arg("-OutputDirectory");
    }
    let status = command.arg(&cache).status()?;
    if !status.success() {
        return Err(io::Error::other("构建 VIIPER 运行库失败"));
    }

    stage(&source, &destination)?;
    if env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_some() {
        println!(
            "cargo:rustc-env=PADNORM_BUILT_VIIPER_LIBRARY={}",
            destination.display()
        );
    }
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "构建产物路径同时检查符号链接和 Windows 重解析点"
)]
fn stage(source: &Path, destination: &Path) -> io::Result<()> {
    for path in destination.ancestors() {
        match fs::symlink_metadata(path) {
            Ok(metadata) => {
                let is_link = metadata.file_type().is_symlink();
                #[cfg(windows)]
                let is_link = {
                    use std::os::windows::fs::MetadataExt;
                    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
                    is_link || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                };
                if is_link {
                    return Err(io::Error::other(format!(
                        "构建产物路径包含链接：{}",
                        path.display()
                    )));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    let content = fs::read(source)?;
    match fs::read(destination) {
        Ok(previous) if content == previous => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fs::copy(source, destination)?;
    Ok(())
}
