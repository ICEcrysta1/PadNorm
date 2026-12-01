use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::Command;

#[expect(
    clippy::disallowed_macros,
    reason = "Cargo 指令通过构建脚本 stdout 协议发送"
)]
fn cargo_directive(key: &str, value: impl std::fmt::Display) {
    println!("cargo:{key}={value}");
}

#[expect(
    clippy::disallowed_methods,
    reason = "在 Cargo 的 OUT_DIR 生成 Windows 链接资源"
)]
fn main() -> io::Result<()> {
    cargo_directive("rustc-check-cfg", "cfg(padnorm_desktop)");
    cargo_directive("rerun-if-changed", "build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
        return Err(io::Error::other("PadNorm 仅支持 Windows x64"));
    }

    cargo_directive("rustc-cfg", "padnorm_desktop");
    cargo_directive("rustc-link-arg-bin", "padnorm=-Wl,--subsystem,windows");
    cargo_directive("rerun-if-env-changed", "PATH");
    let directory = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(io::Error::other)?)
        .join("crates/padnorm-windows-support");
    let manifest = directory.join("padnorm.manifest");
    cargo_directive("rerun-if-changed", manifest.display());

    // 主程序和运行 LuaJIT 的库单测都依赖进程 UTF-8 代码页。
    if env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("llvm")
        && let Some(mt) = find_build_tool("mt.exe")
    {
        cargo_directive("rerun-if-changed", mt.display());
        cargo_directive(
            "rustc-link-arg",
            "-Wl,-Xlink=/manifest:embed,-Xlink=/manifestuac:no",
        );
        cargo_directive("rustc-link-arg", "-Xlinker");
        cargo_directive(
            "rustc-link-arg",
            format_args!("-Xlink=/manifestinput:{}", manifest.display()),
        );
        return Ok(());
    }

    let windres = find_build_tool("x86_64-w64-mingw32-windres.exe").ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "找不到 x86_64-w64-mingw32-windres.exe，请确认 LLVM-MinGW 的 bin 已加入 PATH",
        )
    })?;
    cargo_directive("rerun-if-changed", windres.display());
    let out = PathBuf::from(env::var("OUT_DIR").map_err(io::Error::other)?);
    let object = out.join("windows-utf8.o");
    fs::write(out.join("windows-utf8.rc"), b"1 24 \"padnorm.manifest\"\n")?;
    let status = Command::new(std::path::absolute(windres)?)
        .current_dir(&out)
        .arg("-I")
        .arg(&directory)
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
    cargo_directive("rustc-link-arg", object.display());
    Ok(())
}

fn find_build_tool(name: &str) -> Option<PathBuf> {
    env::var_os("PATH")
        .iter()
        .flat_map(env::split_paths)
        .map(|directory| directory.join(name))
        .find(|path| path.is_file())
}
