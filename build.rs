use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    process::Command,
};

const MANIFEST: &str = "padnorm.runtime-files";

fn main() -> io::Result<()> {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    if arguments
        .first()
        .is_some_and(|argument| argument == "--compile")
    {
        return compile(&arguments[1..]);
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=scripts/rustc.cmd");
    println!(
        "cargo:rustc-env=PADNORM_BUILD_HELPER={}",
        env::current_exe()?.display()
    );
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
    let destination = out.ancestors().nth(3).expect("Cargo 提供 profile 目录");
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
        &root.join("src/devices/gamepad/sony/dualsense/connect/native/raw.patch"),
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
    // 许可与运行库使用同一部署清单，随主程序和示例一起增量同步。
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
    if env::var("PROFILE").as_deref() == Ok("release") {
        // 删除发布目录或运行资源后重新发布，不将编译后生成的 EXE 作为构建输入。
        for relative in files
            .keys()
            .map(PathBuf::as_path)
            .chain([Path::new(MANIFEST)])
        {
            println!(
                "cargo:rerun-if-changed={}",
                root.join("target/release").join(relative).display()
            );
        }
    }
    sync_files(&files, destination, true)?;
    let examples = destination.join("examples");
    fs::create_dir_all(&examples)?;
    sync_files(&files, &examples, true)
}

// Cargo 没有稳定的构建后钩子；只在正式 release 程序编译成功后复用部署清单。
fn compile(arguments: &[std::ffi::OsString]) -> io::Result<()> {
    let status = Command::new(&arguments[0]).args(&arguments[1..]).status()?;
    if !status.success() {
        std::process::exit(status.code().unwrap_or(1));
    }
    let option = |name: &str| {
        arguments
            .windows(2)
            .find(|pair| pair[0] == name)
            .map(|pair| &pair[1])
    };
    if option("--crate-name").is_none_or(|name| name != "padnorm")
        || option("--crate-type").is_none_or(|kind| kind != "bin")
        || arguments.iter().any(|argument| argument == "--test")
    {
        return Ok(());
    }
    let Some(output) = option("--out-dir").map(PathBuf::from) else {
        return Ok(());
    };
    let profile = output.parent().expect("Cargo 提供 deps 目录");
    if profile.file_name().is_none_or(|name| name != "release") {
        return Ok(());
    }
    let suffix = arguments
        .iter()
        .filter_map(|arg| arg.to_str())
        .find_map(|arg| arg.strip_prefix("extra-filename="))
        .unwrap_or("");
    let executable = output.join(format!("padnorm{suffix}.exe"));
    // cargo check 只生成元数据，不发布上次构建的程序。
    if !arguments.iter().filter_map(|arg| arg.to_str()).any(|arg| {
        arg.strip_prefix("--emit=")
            .is_some_and(|emit| emit.split(',').any(|kind| kind == "link"))
    }) {
        return Ok(());
    }
    let profile = profile.canonicalize()?;
    let mut files = BTreeMap::new();
    for relative in fs::read_to_string(profile.join(MANIFEST))?.lines() {
        let relative = PathBuf::from(relative);
        validate_resource(&relative)?;
        files.insert(relative.clone(), checked_target(&profile, &relative)?);
    }
    files.insert(PathBuf::from("padnorm.exe"), executable);
    let release = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo 提供包目录"))
        .join("target/release");
    fs::create_dir_all(&release)?;
    sync_files(&files, &release, false)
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
        if !current.contains(&path_key(&relative)) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn sync_runtime(source: &Path, destination: &Path) -> io::Result<()> {
        let mut files = BTreeMap::new();
        collect_files(source, source, &mut files)?;
        sync_files(&files, destination, false)
    }

    fn fixture() -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = env::temp_dir().join(format!(
            "padnorm-runtime-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        for directory in ["source", "output", "outside"] {
            fs::create_dir(root.join(directory)).unwrap();
        }
        fs::write(root.join("source/current.dll"), b"new").unwrap();
        root
    }

    fn cleanup(root: &Path) {
        assert!(
            root.canonicalize()
                .unwrap()
                .starts_with(env::temp_dir().canonicalize().unwrap())
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replaces_resources_and_only_removes_manifest_entries() {
        let root = fixture();
        let output = root.join("output");
        fs::write(output.join("current.dll"), b"old").unwrap();
        fs::write(output.join("old.dll"), b"old").unwrap();
        fs::write(output.join("user.dll"), b"user").unwrap();
        fs::create_dir(output.join("config")).unwrap();
        fs::write(output.join("config/settings.yaml"), b"user").unwrap();
        fs::write(output.join(MANIFEST), "old.dll\nmissing.dll\n").unwrap();
        sync_runtime(&root.join("source"), &output).unwrap();
        assert_eq!(fs::read(output.join("current.dll")).unwrap(), b"new");
        assert!(!output.join("old.dll").exists());
        assert_eq!(fs::read(output.join("user.dll")).unwrap(), b"user");
        assert_eq!(
            fs::read(output.join("config/settings.yaml")).unwrap(),
            b"user"
        );
        let modified = fs::metadata(output.join("current.dll"))
            .unwrap()
            .modified()
            .unwrap();
        sync_runtime(&root.join("source"), &output).unwrap();
        assert_eq!(
            fs::metadata(output.join("current.dll"))
                .unwrap()
                .modified()
                .unwrap(),
            modified
        );
        cleanup(&root);
    }

    #[test]
    fn rejects_escaping_manifest_before_changing_any_files() {
        let root = fixture();
        let output = root.join("output");
        fs::write(root.join("outside/keep.dll"), b"keep").unwrap();
        for invalid in [
            "../outside/keep.dll",
            "C:/outside.dll",
            "config/settings.yaml",
            "file.dll:stream",
        ] {
            fs::write(output.join(MANIFEST), invalid).unwrap();
            assert!(sync_runtime(&root.join("source"), &output).is_err());
            assert!(!output.join("current.dll").exists());
            assert_eq!(fs::read(root.join("outside/keep.dll")).unwrap(), b"keep");
        }
        cleanup(&root);
    }

    #[test]
    fn rejects_linked_parent_without_removing_outside_file() {
        let root = fixture();
        let output = root.join("output");
        let linked = output.join("linked");
        fs::write(root.join("outside/keep.dll"), b"keep").unwrap();
        #[cfg(windows)]
        assert!(
            Command::new("cmd.exe")
                .args(["/C", "mklink", "/J"])
                .arg(&linked)
                .arg(root.join("outside"))
                .output()
                .unwrap()
                .status
                .success()
        );
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("outside"), &linked).unwrap();
        fs::write(output.join(MANIFEST), "linked/keep.dll\n").unwrap();
        assert!(sync_runtime(&root.join("source"), &output).is_err());
        assert_eq!(fs::read(root.join("outside/keep.dll")).unwrap(), b"keep");
        #[cfg(windows)]
        fs::remove_dir(linked).unwrap();
        #[cfg(unix)]
        fs::remove_file(linked).unwrap();
        cleanup(&root);
    }
}
