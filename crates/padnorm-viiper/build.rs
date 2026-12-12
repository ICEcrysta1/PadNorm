// VIIPER 原生共享库的 Cargo 构建入口。

use std::env;
use std::io;
use std::path::Path;
use std::process::Stdio;

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    let target_os = env::var("CARGO_CFG_TARGET_OS");
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64")
        || !matches!(target_os.as_deref(), Ok("windows" | "linux"))
    {
        return Ok(());
    }

    println!("cargo:rerun-if-changed=patch/raw.patch");
    let out = padnorm_build::out_dir()?;
    let profile = padnorm_build::profile_dir(&out)?;
    let windows_compiler = (target_os.as_deref() == Ok("windows"))
        .then(|| padnorm_build::target_tool("CC"))
        .transpose()?;
    let built = padnorm_build::run_python("scripts/build_viiper_raw.py", |python| {
        if let Some(compiler) = &windows_compiler {
            python.env("CC", compiler);
        }
        python.arg(profile).stderr(Stdio::inherit()).output()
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
    // Windows 编译器由 target_tool 选取并追踪，Linux 由构建脚本解析 CC。
    if windows_compiler.is_none() {
        println!("cargo:rerun-if-env-changed=CC");
        println!("cargo:rerun-if-changed={compiler}");
    }
    for name in ["build.sha256", "libVIIPER_raw.h"] {
        println!("cargo:rerun-if-changed={}", cache.join(name).display());
    }
    padnorm_build::stage_file(source, profile, library)?;
    println!("cargo:rustc-env=PADNORM_VIIPER_LIBRARY_NAME={library}");
    if env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_some() {
        println!(
            "cargo:rustc-env=PADNORM_BUILT_VIIPER_LIBRARY={}",
            profile.join(library).display()
        );
    }
    Ok(())
}
