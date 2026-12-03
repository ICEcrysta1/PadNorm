// VIIPER 原生共享库的 Cargo 构建入口。

use std::env;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;

use files::copy_if_changed;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64")
        || !matches!(
            env::var("CARGO_CFG_TARGET_OS").as_deref(),
            Ok("windows" | "linux")
        )
    {
        return Ok(());
    }

    let script = "scripts/build_viiper_raw.py";
    println!("cargo:rerun-if-env-changed=PATH");
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-changed=patch/raw.patch");
    println!("cargo:rerun-if-changed={script}");
    let out = PathBuf::from(
        env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo 未提供 OUT_DIR"))?,
    );
    let profile = out
        .ancestors()
        .find(|path| path.ends_with("build"))
        .and_then(Path::parent)
        .ok_or_else(|| io::Error::other("Cargo 输出路径缺少构建配置目录"))?;
    let (venv, system_python) = if cfg!(windows) {
        ("../../.venv/Scripts/python.exe", "python.exe")
    } else {
        ("../../.venv/bin/python3", "python3")
    };
    let run = |python| {
        Command::new(python)
            .args(["-I", "-S", "-X", "utf8", script])
            .arg(profile)
            .stderr(Stdio::inherit())
            .output()
    };
    let built = run(system_python).or_else(|error| {
        if error.kind() == io::ErrorKind::NotFound && Path::new(venv).is_file() {
            println!("cargo:rerun-if-changed={venv}");
            run(venv)
        } else {
            Err(error)
        }
    })?;
    if !built.status.success() {
        return Err(io::Error::other("构建 VIIPER 运行库失败"));
    }

    let mut paths = std::str::from_utf8(&built.stdout)
        .map_err(io::Error::other)?
        .lines();
    let (Some(source), Some(compiler), None) = (paths.next(), paths.next(), paths.next()) else {
        return Err(io::Error::other("VIIPER 构建脚本未返回运行库和编译器路径"));
    };
    let source = Path::new(source);
    let cache = source
        .parent()
        .ok_or_else(|| io::Error::other("VIIPER 运行库路径缺少缓存目录"))?;
    let library = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::other("VIIPER 运行库路径缺少文件名"))?;
    let destination = profile.join(library);
    for path in [
        Path::new(compiler),
        source,
        &destination,
        &cache.join("build.sha256"),
        &cache.join("libVIIPER_raw.h"),
    ] {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    copy_if_changed(source, profile, Path::new(library))?;
    println!("cargo:rustc-env=PADNORM_VIIPER_LIBRARY_NAME={library}");
    if env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_some() {
        println!(
            "cargo:rustc-env=PADNORM_BUILT_VIIPER_LIBRARY={}",
            destination.display()
        );
    }
    Ok(())
}
