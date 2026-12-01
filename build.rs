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

#[path = "crates/padnorm-viiper/upstream/preparation.rs"]
mod viiper_preparation;
#[path = "crates/padnorm-windows-support/build_support.rs"]
mod windows_build;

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
    // 桌面组件按目标后端的可用性编译，由构建入口统一声明。
    cargo_directive("rustc-check-cfg", "cfg(padnorm_desktop)");
    cargo_directive("rerun-if-changed", "build.rs");
    cargo_directive("rerun-if-changed", "src/paths.rs");
    cargo_directive("rerun-if-changed", "src/i18n/build.rs");
    cargo_directive("rerun-if-changed", "src/i18n/paths.rs");
    cargo_directive("rerun-if-changed", "src/i18n/locales/zh-hans.rs");
    cargo_directive(
        "rerun-if-changed",
        "crates/padnorm-windows-support/build_support.rs",
    );
    cargo_directive(
        "rerun-if-changed",
        "crates/padnorm-viiper/upstream/preparation.rs",
    );
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => {
            cargo_directive("rustc-cfg", "padnorm_desktop");
            windows_build::prepare()
        }
        Ok("linux") if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") => {
            viiper_preparation::prepare_linux()
        }
        _ => Ok(()),
    }
}

fn cargo_path(name: &str) -> io::Result<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other(format!("Cargo 未提供 {name}")))
}

#[expect(
    clippy::disallowed_methods,
    reason = "Cargo 使用独立锁文件串行化原生资源准备"
)]
fn lock_native(directory: &Path) -> io::Result<fs::File> {
    fs::create_dir_all(directory)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(checked_target(Some(directory), Path::new("build.lock"))?)?;
    lock.lock()?;
    Ok(lock)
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
        .map_err(io::Error::other)?;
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
            let parent = target
                .parent()
                .ok_or_else(|| io::Error::other("部署资源缺少父目录"))?;
            fs::create_dir_all(parent)?;
            fs::copy(source, &target)?;
            target_stamp = fingerprint([target.as_path()])?;
        }
        if let Some(target_stamp) = target_stamp {
            signatures.push_str(&source_stamp);
            signatures.push_str(&target_stamp);
            signatures.push('\n');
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
            let relative = path.strip_prefix(root).map_err(io::Error::other)?;
            let relative = padnorm_platform::filesystem::relative_resource(relative)?;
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
    if padnorm_platform::filesystem::case_insensitive() {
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
