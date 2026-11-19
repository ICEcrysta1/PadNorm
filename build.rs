use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    process::Command,
};

const MANIFEST: &str = "padnorm.runtime-files";

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
        return Err(io::Error::other("原始 HID 运行库仅支持 Windows x64"));
    }
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo 提供包目录"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo 提供输出目录"));
    // LuaJIT 的窄字符文件接口使用 UTF-8，资源文件随每个 Windows 程序链接。
    fs::write(
        out.join("windows-utf8.manifest"),
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings><activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage></windowsSettings>
  </application>
</assembly>
"#,
    )?;
    fs::write(
        out.join("windows-utf8.rc"),
        "1 24 \"windows-utf8.manifest\"\n",
    )?;
    let status = Command::new("x86_64-w64-mingw32-windres")
        .current_dir(&out)
        .args([
            "-i",
            "windows-utf8.rc",
            "-o",
            "windows-utf8.o",
            "-O",
            "coff",
        ])
        .status()
        .map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "无法执行 x86_64-w64-mingw32-windres，请确认 LLVM-MinGW 的 bin 已加入 PATH；安装后需刷新终端环境：{error}"
                ),
            )
        })?;
    if !status.success() {
        return Err(io::Error::other("编译 Windows UTF-8 进程清单失败"));
    }
    println!(
        "cargo:rustc-link-arg={}",
        out.join("windows-utf8.o").display()
    );
    let destination = out.ancestors().nth(4).expect("Cargo 提供 profile 目录");
    println!(
        "cargo:rustc-env=PADNORM_RUNTIME_DIR={}",
        destination.display()
    );
    let raw = destination
        .parent()
        .expect("profile 有父目录")
        .join("viiper_raw");
    fs::create_dir_all(&raw)?;
    // debug、release 共用原生构建；锁覆盖资源同步，避免读取正在替换的产物。
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(raw.join("build.lock"))?;
    lock.lock()?;
    let script = root.join("scripts/build_viiper_raw.ps1");
    for path in [
        &script,
        &root.join("src/mapping/gamepad/outputs/dualsense/viiper/raw.patch"),
        &root.join("third_party/viiper/LICENSE.txt"),
    ] {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .arg("-OutputDirectory")
        .arg(&raw)
        .status()?;
    if !status.success() {
        return Err(io::Error::other("构建原始 HID 运行库失败"));
    }
    let runtime = raw.join("runtime");
    let mut files = BTreeMap::new();
    collect_files(&runtime, &runtime, &mut files)?;
    let sdl = raw.with_file_name("sdl3");
    let prepare_sdl = root.join("scripts/prepare_sdl.ps1");
    println!("cargo:rerun-if-changed={}", prepare_sdl.display());
    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&prepare_sdl)
        .arg("-OutputDirectory")
        .arg(&sdl)
        .status()?;
    if !status.success() {
        return Err(io::Error::other("准备 SDL3 运行库失败"));
    }
    files.insert(PathBuf::from("SDL3.dll"), sdl.join("SDL3.dll"));
    files.insert(
        PathBuf::from("licenses/SDL3/LICENSE.txt"),
        sdl.join("LICENSE.txt"),
    );
    let unwind = Command::new("x86_64-w64-mingw32-clang")
        .arg("--print-file-name=../bin/libunwind.dll")
        .output()?;
    if !unwind.status.success() {
        return Err(io::Error::other("查找 LLVM 运行库失败"));
    }
    let unwind = PathBuf::from(String::from_utf8_lossy(&unwind.stdout).trim());
    reject_link(&fs::symlink_metadata(&unwind)?, &unwind)?;
    println!("cargo:rerun-if-changed={}", unwind.display());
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
        let source = root.join(source);
        reject_link(&fs::symlink_metadata(&source)?, &source)?;
        println!("cargo:rerun-if-changed={}", source.display());
        files.insert(PathBuf::from(relative), source);
    }
    sync_files(&files, destination, true)?;
    let profile = destination.file_name().expect("Cargo 提供 profile 名称");
    let artifacts = root.join("target").join(profile);
    fs::create_dir_all(&artifacts)?;
    sync_files(&files, &artifacts, true)
}

fn sync_files(
    files: &BTreeMap<PathBuf, PathBuf>,
    destination: &Path,
    track: bool,
) -> io::Result<()> {
    reject_link(&fs::symlink_metadata(destination)?, destination)?;
    let destination = destination.canonicalize()?;
    let manifest_path = checked_target(&destination, Path::new(MANIFEST))?;
    if track {
        println!("cargo:rerun-if-changed={}", manifest_path.display());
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
        let relative = PathBuf::from(line.replace('\\', "/"));
        validate_resource(&relative)?;
        let target = checked_target(&destination, &relative)?;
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
        checked_target(&destination, relative)?;
    }
    let mut manifest = String::new();
    for (relative, source) in files {
        let target = checked_target(&destination, relative)?;
        if track {
            println!("cargo:rerun-if-changed={}", target.display());
        }
        if !files_equal(source, &target)? {
            fs::create_dir_all(target.parent().expect("资源文件有父目录"))?;
            fs::copy(source, &target)?;
        }
        manifest.push_str(&relative.to_string_lossy().replace('\\', "/"));
        manifest.push('\n');
    }
    for relative in obsolete {
        fs::remove_file(checked_target(&destination, &relative)?)?;
    }
    if previous != manifest {
        fs::write(checked_target(&destination, Path::new(MANIFEST))?, manifest)?;
    }
    Ok(())
}

fn collect_files(
    root: &Path,
    directory: &Path,
    files: &mut BTreeMap<PathBuf, PathBuf>,
) -> io::Result<()> {
    reject_link(&fs::symlink_metadata(directory)?, directory)?;
    println!("cargo:rerun-if-changed={}", directory.display());
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let metadata = fs::symlink_metadata(&path)?;
        reject_link(&metadata, &path)?;
        if metadata.is_dir() {
            collect_files(root, &path, files)?;
        } else if metadata.is_file() {
            let relative = path.strip_prefix(root).expect("资源位于声明目录内");
            validate_resource(relative)?;
            println!("cargo:rerun-if-changed={}", path.display());
            files.insert(relative.to_owned(), path);
        } else {
            return Err(io::Error::other("运行资源必须是普通文件"));
        }
    }
    Ok(())
}

fn validate_resource(relative: &Path) -> io::Result<()> {
    let first = relative.components().next().map(|part| part.as_os_str());
    if first.is_some_and(|part| part.to_string_lossy().eq_ignore_ascii_case("config"))
        || relative.to_string_lossy().eq_ignore_ascii_case(MANIFEST)
    {
        return Err(io::Error::other("运行资源不得覆盖用户配置或部署清单"));
    }
    Ok(())
}

fn checked_target(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    if relative.as_os_str().is_empty()
        || !relative.components().all(|part| {
            matches!(part, Component::Normal(_))
                && !part.as_os_str().to_string_lossy().contains(':')
                && !part.as_os_str().to_string_lossy().ends_with(['.', ' '])
        })
    {
        return Err(io::Error::other(format!(
            "运行资源路径无效：{}",
            relative.display()
        )));
    }
    let mut target = root.to_owned();
    for part in relative.components() {
        target.push(part);
        match fs::symlink_metadata(&target) {
            Ok(metadata) => {
                reject_link(&metadata, &target)?;
                if !target.canonicalize()?.starts_with(root) {
                    return Err(io::Error::other("运行资源路径越出输出目录"));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(target)
}

fn reject_link(metadata: &fs::Metadata, path: &Path) -> io::Result<()> {
    let linked = metadata.file_type().is_symlink();
    #[cfg(windows)]
    let linked = {
        use std::os::windows::fs::MetadataExt;
        // 包括目录联接点等重解析点，不能只检查普通符号链接。
        linked || metadata.file_attributes() & 0x400 != 0
    };
    if linked {
        return Err(io::Error::other(format!(
            "运行资源路径不能包含链接：{}",
            path.display()
        )));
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
