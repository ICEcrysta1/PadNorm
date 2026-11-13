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
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // vendored LuaJIT 的静态库声明 LIBCMT；宿主统一链接动态 CRT，避免混用两套运行库。
        println!("cargo:rustc-link-arg=/NODEFAULTLIB:LIBCMT");
    }
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo 提供包目录"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo 提供输出目录"));
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // LuaJIT 的 require/FFI 使用窄字符文件接口；进程代码页统一为 UTF-8 才能读取中文路径。
        let manifest = out.join("windows-utf8.manifest");
        fs::write(
            &manifest,
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings><activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage></windowsSettings>
  </application>
</assembly>
"#,
        )?;
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    }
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
        &root.join("src/devices/gamepad/sony/dualsense/native/raw.patch"),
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
        (
            "licenses/MSVC/Visual_Studio_2026_LICENSE.docx",
            "third_party/msvc/Visual_Studio_2026_LICENSE.docx",
        ),
    ] {
        let source = root.join(source);
        reject_link(&fs::symlink_metadata(&source)?, &source)?;
        println!("cargo:rerun-if-changed={}", source.display());
        files.insert(PathBuf::from(relative), source);
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let crt = msvc_runtime()?;
        println!("cargo:rerun-if-changed={}", crt.display());
        for entry in fs::read_dir(crt)? {
            let path = entry?.path();
            if path
                .extension()
                .is_some_and(|value| value.to_string_lossy().eq_ignore_ascii_case("dll"))
            {
                let metadata = fs::symlink_metadata(&path)?;
                reject_link(&metadata, &path)?;
                println!("cargo:rerun-if-changed={}", path.display());
                files.insert(
                    PathBuf::from(path.file_name().expect("运行库有文件名")),
                    path,
                );
            }
        }
    }
    sync_files(&files, destination)?;
    let examples = destination.join("examples");
    fs::create_dir_all(&examples)?;
    sync_files(&files, &examples)
}

fn msvc_runtime() -> io::Result<PathBuf> {
    println!("cargo:rerun-if-env-changed=VCToolsRedistDir");
    println!("cargo:rerun-if-env-changed=ProgramFiles(x86)");
    if let Some(root) = env::var_os("VCToolsRedistDir")
        && let Some(crt) = crt_directory(Path::new(&root))?
    {
        return Ok(crt);
    }
    let installer = env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("缺少 Visual Studio 安装位置"))?
        .join("Microsoft Visual Studio/Installer/vswhere.exe");
    let result = Command::new(installer)
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
            "-utf8",
        ])
        .output()?;
    let installation = String::from_utf8(result.stdout).map_err(io::Error::other)?;
    if !result.status.success() || installation.trim().is_empty() {
        return Err(io::Error::other(
            "找不到 MSVC x64 运行库，请安装 Visual Studio C++ 工具",
        ));
    }
    let redist = Path::new(installation.trim()).join("VC/Redist/MSVC");
    println!("cargo:rerun-if-changed={}", redist.display());
    let mut versions = Vec::new();
    for entry in fs::read_dir(redist)? {
        let entry = entry?;
        let version: Result<Vec<u32>, _> = entry
            .file_name()
            .to_string_lossy()
            .split('.')
            .map(str::parse)
            .collect();
        if let Ok(version) = version
            && entry.file_type()?.is_dir()
        {
            versions.push((version, entry.path()));
        }
    }
    versions.sort_by(|left, right| right.0.cmp(&left.0));
    for (_, directory) in versions {
        if let Some(crt) = crt_directory(&directory)? {
            return Ok(crt);
        }
    }
    Err(io::Error::other("找不到可分发的 MSVC x64 CRT 目录"))
}

fn crt_directory(version: &Path) -> io::Result<Option<PathBuf>> {
    let name = version.file_name().unwrap_or_default().to_string_lossy();
    if name.starts_with("Microsoft.VC")
        && name.ends_with(".CRT")
        && version.is_dir()
        && version
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("x64"))
    {
        return Ok(Some(version.to_owned()));
    }
    let x64 = if name.eq_ignore_ascii_case("x64") {
        version.to_owned()
    } else {
        version.join("x64")
    };
    let entries = match fs::read_dir(&x64) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    println!("cargo:rerun-if-changed={}", x64.display());
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("Microsoft.VC") && name.ends_with(".CRT") && entry.file_type()?.is_dir()
        {
            return Ok(Some(entry.path()));
        }
    }
    Ok(None)
}

fn sync_files(files: &BTreeMap<PathBuf, PathBuf>, destination: &Path) -> io::Result<()> {
    reject_link(&fs::symlink_metadata(destination)?, destination)?;
    let destination = destination.canonicalize()?;
    let manifest_path = checked_target(&destination, Path::new(MANIFEST))?;
    println!("cargo:rerun-if-changed={}", manifest_path.display());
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
        println!("cargo:rerun-if-changed={}", target.display());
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
        sync_files(&files, destination)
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
