use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::thread;

#[path = "src/paths.rs"]
mod paths;
use self::paths::checked_target;
use self::paths::reject_link;

#[path = "src/i18n/build.rs"]
mod build_i18n;

const MANIFEST: &str = "padnorm.runtime-files";

#[expect(
    clippy::disallowed_macros,
    reason = "Cargo 指令通过构建脚本 stdout 协议发送"
)]
fn cargo_directive(key: &str, value: impl std::fmt::Display) {
    println!("cargo:{key}={value}");
}

fn main() -> io::Result<()> {
    cargo_directive("rerun-if-changed", "build.rs");
    cargo_directive("rerun-if-changed", "src/paths.rs");
    cargo_directive("rerun-if-changed", "src/i18n/build.rs");
    cargo_directive("rerun-if-changed", "src/i18n/paths.rs");
    cargo_directive("rerun-if-changed", "src/i18n/locales/zh-hans.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
        return Err(io::Error::other("VIIPER 运行库仅支持 Windows x64"));
    }
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo 提供包目录"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo 提供输出目录"));
    cargo_directive("rerun-if-env-changed", "PATH");
    let compiler = find_llvm_tool("x86_64-w64-mingw32-clang.exe")?;
    let windres = find_llvm_tool("x86_64-w64-mingw32-windres.exe")?;
    let destination = out.ancestors().nth(4).expect("Cargo 提供 profile 目录");
    cargo_directive(
        "rustc-env",
        format_args!("PADNORM_RUNTIME_DIR={}", destination.display()),
    );
    let native = destination.parent().expect("profile 有父目录");
    let raw = checked_target(Some(native), Path::new("viiper_raw"))?;
    fs::create_dir_all(&raw)?;
    // debug、release 共用原生构建；锁覆盖资源同步，避免读取正在替换的产物。
    #[expect(
        clippy::disallowed_methods,
        reason = "Cargo 使用独立锁文件串行化原生资源准备"
    )]
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(checked_target(Some(&raw), Path::new("build.lock"))?)?;
    lock.lock()?;
    let runtime = raw.join("runtime");
    let path_rules = checked_target(Some(&root), Path::new("scripts/runtime_paths.ps1"))?;
    let sdl = checked_target(Some(native), Path::new("sdl3"))?;
    let sdl_library = sdl.join("SDL3.dll");
    let sdl_license = sdl.join("LICENSE.txt");
    thread::scope(|scope| {
        let viiper = scope.spawn(|| prepare_viiper(&root, &raw, &compiler));
        let prepare_sdl = scope.spawn(|| {
            let script = root.join("scripts/prepare_sdl.ps1");
            prepare_cached(
                &sdl.join("prepared.inputs"),
                &[&script, &path_rules],
                &[&sdl_library, &sdl_license],
                || run_powershell(&script, &sdl, "准备 SDL3 运行库失败"),
            )
        });
        prepare_manifest(&out, &windres)?;
        viiper.join().expect("VIIPER 构建线程异常")?;
        prepare_sdl.join().expect("SDL3 准备线程异常")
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
    )?;
    let profile = destination.file_name().expect("Cargo 提供 profile 名称");
    let artifacts = checked_target(Some(&root.join("target")), Path::new(profile))?;
    fs::create_dir_all(&artifacts)?;
    sync_files(
        &files,
        &artifacts,
        &out.join("runtime-artifacts.inputs"),
        true,
    )
}

fn find_llvm_tool(name: &str) -> io::Result<PathBuf> {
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

fn prepare_manifest(out: &Path, windres: &Path) -> io::Result<()> {
    // LuaJIT 的窄字符文件接口使用 UTF-8，资源文件随每个 Windows 程序链接。
    let manifest = out.join("windows-utf8.manifest");
    let rc = out.join("windows-utf8.rc");
    let object = out.join("windows-utf8.o");
    write_if_changed(
        &manifest,
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings><activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage></windowsSettings>
  </application>
</assembly>
"#,
    )?;
    write_if_changed(&rc, b"1 24 \"windows-utf8.manifest\"\n")?;
    prepare_cached(
        &out.join("windows-utf8.inputs"),
        &[windres, &manifest, &rc],
        &[&object],
        || {
            let status = Command::new(windres)
                .current_dir(out)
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

fn prepare_viiper(root: &Path, raw: &Path, compiler: &Path) -> io::Result<()> {
    let script = checked_target(Some(root), Path::new("scripts/build_viiper_raw.ps1"))?;
    let stamp = raw.join("build.sha256");
    cargo_directive("rerun-if-changed", script.display());
    cargo_directive("rerun-if-changed", stamp.display());
    if !viiper_state_current(&stamp, &script, compiler)? {
        run_powershell(&script, raw, "构建 VIIPER 运行库失败")?;
        // 重新登记脚本刚发布的文件，输入清单由脚本维护。
        viiper_state_current(&stamp, &script, compiler)?;
    }
    Ok(())
}

#[cfg(windows)]
fn viiper_state_current(stamp: &Path, script: &Path, compiler: &Path) -> io::Result<bool> {
    use std::os::windows::fs::MetadataExt;

    let data = read_optional(stamp)?;
    let Ok(text) = str::from_utf8(&data) else {
        return Ok(false);
    };
    let mut lines = text.lines();
    if lines.next().is_none_or(str::is_empty)
        || lines.next().map(Path::new) != stamp.parent()
        || lines.next_back() != Some("end")
    {
        return Ok(false);
    }
    let mut current = true;
    let (mut has_script, mut has_compiler) = (false, false);
    for line in lines {
        let Some((path, expected)) = line.split_once('\t') else {
            return Ok(false);
        };
        let path = Path::new(path);
        if !path.is_absolute() {
            return Ok(false);
        }
        cargo_directive("rerun-if-changed", path.display());
        has_script |= path == script;
        has_compiler |= path == compiler;
        match fs::metadata(checked_file(path)?) {
            Ok(metadata) => {
                current &= metadata.is_file()
                    && expected
                        == format!(
                            "{}:{}:{}",
                            metadata.len(),
                            metadata.last_write_time(),
                            metadata.creation_time()
                        );
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => current = false,
            Err(error) => return Err(error),
        }
    }
    Ok(current && has_script && has_compiler)
}

#[cfg(not(windows))]
fn viiper_state_current(_: &Path, _: &Path, _: &Path) -> io::Result<bool> {
    Ok(false)
}

fn run_powershell(script: &Path, destination: &Path, error: &str) -> io::Result<()> {
    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .arg("-OutputDirectory")
        .arg(destination)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(error));
    }
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "Cargo 构建结束后更新原生构建指纹"
)]
fn prepare_cached(
    stamp: &Path,
    inputs: &[&Path],
    outputs: &[&Path],
    prepare: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    for path in inputs.iter().chain(outputs) {
        cargo_directive("rerun-if-changed", path.display());
    }
    let mut input = fingerprint(inputs.iter().copied())?
        .ok_or_else(|| io::Error::other(format!("原生构建输入不完整：{}", stamp.display())))?;
    let previous = read_optional(stamp)?;
    if fingerprint(outputs.iter().copied())?.is_some_and(|value| {
        previous
            .strip_prefix(input.as_bytes())
            .is_some_and(|rest| rest == value.as_bytes())
    }) {
        return Ok(());
    }
    prepare()?;
    let output = fingerprint(outputs.iter().copied())?
        .ok_or_else(|| io::Error::other(format!("原生构建产物不完整：{}", stamp.display())))?;
    // 保留执行前的输入指纹，构建期间又被编辑的输入会在下次重跑时失效。
    input.push_str(&output);
    fs::write(stamp, input)
}

fn fingerprint<'a>(paths: impl IntoIterator<Item = &'a Path>) -> io::Result<Option<String>> {
    let mut stamp = String::new();
    let mut complete = true;
    for path in paths {
        let metadata = match fs::metadata(checked_file(path)?) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                complete = false;
                continue;
            }
            Err(error) => return Err(error),
        };
        if !metadata.is_file() {
            return Err(io::Error::other(format!(
                "运行资源必须是普通文件：{}",
                path.display()
            )));
        }
        write!(
            stamp,
            "{path:?} {} {:?} {:?};",
            metadata.len(),
            metadata.modified()?,
            metadata.created().ok()
        )
        .expect("写入字符串不会失败");
    }
    Ok(complete.then_some(stamp))
}

fn checked_file(path: &Path) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "运行资源路径缺少文件名"))?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    checked_target(Some(parent), Path::new(name))
}

fn read_optional(path: &Path) -> io::Result<Vec<u8>> {
    match fs::read(checked_file(path)?) {
        Ok(content) => Ok(content),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "Cargo 生成文件仅在内容变化时更新"
)]
fn write_if_changed(path: &Path, content: &[u8]) -> io::Result<()> {
    if read_optional(path)? != content {
        fs::write(path, content)?;
    }
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "Cargo 同步资源时维护独立的部署清单和指纹文件"
)]
fn sync_files(
    files: &BTreeMap<PathBuf, PathBuf>,
    destination: &Path,
    stamp: &Path,
    track: bool,
) -> io::Result<()> {
    reject_link(&fs::symlink_metadata(destination)?, destination)?;
    let manifest_path = checked_target(Some(destination), Path::new(MANIFEST))?;
    if track {
        cargo_directive("rerun-if-changed", manifest_path.display());
    }
    let previous = match fs::read_to_string(&manifest_path) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let current: BTreeSet<_> = files.keys().map(|path| path_key(path)).collect();
    let mut obsolete = Vec::new();
    // 先验证完整清单，拒绝越界和链接后才开始写入或删除。
    for line in previous.lines().filter(|line| !line.is_empty()) {
        let relative = PathBuf::from(line);
        validate_resource(&relative)?;
        let target = checked_target(Some(destination), &relative)?;
        // 程序成品由 Cargo 管理，运行资源同步只清理自身负责的文件。
        if relative != Path::new("padnorm.exe") && !current.contains(&path_key(&relative)) {
            match fs::symlink_metadata(&target) {
                Ok(metadata) if metadata.is_file() => obsolete.push(relative),
                Ok(_) => return Err(io::Error::other("旧运行资源必须是普通文件")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
    }
    for relative in files.keys() {
        checked_target(Some(destination), relative)?;
    }
    let previous_stamp = read_optional(stamp)?;
    let cached = String::from_utf8_lossy(&previous_stamp);
    let cached: BTreeSet<_> = cached.lines().collect();
    let mut signatures = String::new();
    let mut manifest = String::new();
    for (relative, source) in files {
        let target = checked_target(Some(destination), relative)?;
        if track {
            cargo_directive("rerun-if-changed", target.display());
        }
        let source_stamp = fingerprint([source.as_path()])?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("缺少运行资源：{}", source.display()),
            )
        })?;
        let mut target_stamp = fingerprint([target.as_path()])?;
        let unchanged = target_stamp
            .as_ref()
            .is_some_and(|value| cached.contains(format!("{source_stamp}{value}").as_str()));
        if !unchanged && !files_equal(source, &target)? {
            fs::create_dir_all(target.parent().expect("资源文件有父目录"))?;
            fs::copy(source, &target)?;
            target_stamp = fingerprint([target.as_path()])?;
        }
        if let Some(target_stamp) = target_stamp {
            writeln!(signatures, "{source_stamp}{target_stamp}").expect("写入字符串不会失败");
        }
        manifest.push_str(&relative.to_string_lossy().replace('\\', "/"));
        manifest.push('\n');
    }
    for relative in obsolete {
        fs::remove_file(checked_target(Some(destination), &relative)?)?;
    }
    if previous != manifest {
        fs::write(
            checked_target(Some(destination), Path::new(MANIFEST))?,
            manifest,
        )?;
    }
    if signatures.as_bytes() != previous_stamp {
        fs::write(stamp, signatures)?;
    }
    Ok(())
}

fn collect_files(
    root: &Path,
    directory: &Path,
    files: &mut BTreeMap<PathBuf, PathBuf>,
) -> io::Result<()> {
    reject_link(&fs::symlink_metadata(directory)?, directory)?;
    cargo_directive("rerun-if-changed", directory.display());
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let metadata = fs::symlink_metadata(&path)?;
        reject_link(&metadata, &path)?;
        if metadata.is_dir() {
            collect_files(root, &path, files)?;
        } else if metadata.is_file() {
            let relative = path.strip_prefix(root).expect("资源位于声明目录内");
            #[cfg(windows)]
            let relative = PathBuf::from(
                relative
                    .to_str()
                    .ok_or_else(|| io::Error::other("运行资源路径必须是 UTF-8"))?
                    .replace('\\', "/"),
            );
            #[cfg(not(windows))]
            let relative = relative.to_path_buf();
            validate_resource(&relative)?;
            checked_target(Some(root), &relative)?;
            cargo_directive("rerun-if-changed", path.display());
            files.insert(relative, path);
        } else {
            return Err(io::Error::other("运行资源必须是普通文件"));
        }
    }
    Ok(())
}

fn validate_resource(relative: &Path) -> io::Result<()> {
    let first = relative
        .components()
        .next()
        .map(std::path::Component::as_os_str);
    if first.is_some_and(|part| part.to_string_lossy().eq_ignore_ascii_case("config"))
        || relative.to_string_lossy().eq_ignore_ascii_case(MANIFEST)
    {
        return Err(io::Error::other("运行资源不得覆盖用户配置或部署清单"));
    }
    Ok(())
}

fn path_key(path: &Path) -> String {
    let key = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        key.to_lowercase()
    } else {
        key
    }
}

fn files_equal(source: &Path, target: &Path) -> io::Result<bool> {
    let mut source = fs::File::open(source)?;
    let mut target = match fs::File::open(target) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if source.metadata()?.len() != target.metadata()?.len() {
        return Ok(false);
    }
    let mut left = [0; 65536];
    let mut right = [0; 65536];
    loop {
        let count = source.read(&mut left)?;
        if count == 0 {
            return Ok(true);
        }
        target.read_exact(&mut right[..count])?;
        if left[..count] != right[..count] {
            return Ok(false);
        }
    }
}
