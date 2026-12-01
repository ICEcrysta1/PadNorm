//! Windows 目标的原生构建与运行资源准备。

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::thread;

use super::cargo_directive;
use super::cargo_path;
use super::checked_file;
use super::checked_target;
use super::collect_files;
use super::lock_native;
use super::prepare_cached;
use super::run_powershell;
use super::sync_files;
use super::viiper_preparation::prepare_viiper;
use super::write_if_changed;

pub(super) fn prepare() -> io::Result<()> {
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
        return Err(io::Error::other("VIIPER 运行库仅支持 Windows x64"));
    }
    // 让系统按图形子系统启动正式程序。
    cargo_directive("rustc-link-arg-bin", "padnorm=-Wl,--subsystem,windows");
    let root = cargo_path("CARGO_MANIFEST_DIR")?;
    let out = cargo_path("OUT_DIR")?;
    cargo_directive("rerun-if-env-changed", "PATH");
    let compiler = find_build_tool("x86_64-w64-mingw32-clang.exe")?;
    link_manifest(&root, &out)?;
    let destination = out
        .ancestors()
        .nth(4)
        .ok_or_else(|| io::Error::other("输出路径缺少 Cargo 构建配置目录"))?;
    cargo_directive(
        "rustc-env",
        format_args!("PADNORM_RUNTIME_DIR={}", destination.display()),
    );
    let native = destination
        .parent()
        .ok_or_else(|| io::Error::other("Cargo 构建配置目录缺少父目录"))?;
    let raw = checked_target(Some(native), Path::new("viiper_raw"))?;
    // debug、release 共用原生构建；锁覆盖资源同步，避免读取正在替换的产物。
    let _lock = lock_native(&raw)?;
    let runtime = raw.join("runtime");
    let path_rules = checked_target(Some(&root), Path::new("scripts/runtime_paths.ps1"))?;
    let sdl = checked_target(Some(native), Path::new("sdl3"))?;
    let sdl_library = sdl.join("SDL3.dll");
    let sdl_license = sdl.join("LICENSE.txt");
    thread::scope(|scope| {
        let viiper = scope.spawn(|| prepare_viiper(&root, &raw, &compiler));
        let prepare_sdl = scope.spawn(|| {
            let script = root.join("crates/padnorm-windows-support/prepare_sdl.ps1");
            prepare_cached(
                &sdl.join("prepared.inputs"),
                &[&script, &path_rules],
                &[&sdl_library, &sdl_license],
                || run_powershell(&script, &sdl, "准备 SDL3 运行库失败"),
            )
        });
        let viiper = viiper.join();
        let sdl = prepare_sdl.join();
        viiper.map_err(|_| io::Error::other("VIIPER 构建线程异常"))??;
        sdl.map_err(|_| io::Error::other("SDL3 准备线程异常"))?
    })?;

    let mut files = BTreeMap::new();
    collect_files(&runtime, &runtime, &mut files)?;
    files.insert(PathBuf::from("SDL3.dll"), sdl_library);
    files.insert(PathBuf::from("licenses/SDL3/LICENSE.txt"), sdl_license);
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
    fs::metadata(checked_file(&unwind)?)?;
    cargo_directive("rerun-if-changed", unwind.display());
    files.insert(PathBuf::from("libunwind.dll"), unwind);
    // 许可与运行库使用同一部署清单，随主程序增量同步。
    for (relative, source) in [
        ("LICENSE", "LICENSE"),
        (
            "THIRD_PARTY_NOTICES.md",
            "third_party/THIRD_PARTY_NOTICES.md",
        ),
        (
            "licenses/HidHide/LICENSE.txt",
            "third_party/hidhide/LICENSE.txt",
        ),
        (
            "licenses/USBip/LICENSE.txt",
            "third_party/usbip-win2/LICENSE.txt",
        ),
        (
            "licenses/VIIPER/COPYING.txt",
            "third_party/viiper/COPYING.txt",
        ),
    ] {
        let source = checked_target(Some(&root), Path::new(source))?;
        fs::metadata(&source)?;
        cargo_directive("rerun-if-changed", source.display());
        files.insert(PathBuf::from(relative), source);
    }
    sync_files(
        &files,
        destination,
        &out.join("runtime-profile.inputs"),
        true,
    )
}

fn find_build_tool(name: &str) -> io::Result<PathBuf> {
    env::var_os("PATH")
        .iter()
        .flat_map(env::split_paths)
        .map(|directory| directory.join(name))
        .find(|path| path.is_file())
        .map(std::path::absolute)
        .transpose()?
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("找不到 {name}，请确认 LLVM-MinGW 的 bin 已加入 PATH"),
            )
        })
}

fn link_manifest(root: &Path, out: &Path) -> io::Result<()> {
    let directory = checked_target(Some(root), Path::new("crates/padnorm-windows-support"))?;
    let manifest = checked_target(Some(&directory), Path::new("padnorm.manifest"))?;
    cargo_directive("rerun-if-changed", manifest.display());
    // 主程序和运行 LuaJIT 的库单测都依赖进程 UTF-8 代码页。
    if env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("llvm")
        && let Ok(mt) = find_build_tool("mt.exe")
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

    // 常规 LLVM-MinGW 环境通过资源编译器提供清单。
    let windres = find_build_tool("x86_64-w64-mingw32-windres.exe")?;
    let rc = out.join("windows-utf8.rc");
    let object = out.join("windows-utf8.o");
    write_if_changed(&rc, b"1 24 \"padnorm.manifest\"\n")?;
    prepare_cached(
        &out.join("windows-utf8.inputs"),
        &[&windres, &manifest, &rc],
        &[&object],
        || {
            let status = Command::new(&windres)
                .current_dir(out)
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
            Ok(())
        },
    )?;
    cargo_directive("rustc-link-arg", object.display());
    Ok(())
}
