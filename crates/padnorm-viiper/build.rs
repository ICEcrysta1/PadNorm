// VIIPER 原生共享库的 Cargo 构建入口。

use std::env;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;

use files::copy_if_changed;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    let target_os = env::var("CARGO_CFG_TARGET_OS");
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64")
        || !matches!(target_os.as_deref(), Ok("windows" | "linux"))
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
    let profile = padnorm_build::profile_dir(&out)?;
    let windows_compiler = (target_os.as_deref() == Ok("windows"))
        .then(|| padnorm_build::target_tool("CC"))
        .transpose()?;
    let built = padnorm_build::run_python(|python| {
        if let Some(compiler) = &windows_compiler {
            python.env("CC", compiler);
        }
        python
            .arg(script)
            .arg(profile)
            .stderr(Stdio::inherit())
            .output()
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
