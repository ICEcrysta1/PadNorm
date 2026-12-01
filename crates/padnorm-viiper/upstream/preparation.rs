//! VIIPER 上游补丁产物及缓存登记，供部署它的应用构建脚本复用。

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use super::cargo_directive;
use super::cargo_path;
use super::checked_file;
use super::checked_target;
use super::lock_native;
use super::prepare_cached;
use super::read_optional;
use super::run_powershell;
use super::sync_files;
use super::write_if_changed;

pub(super) fn prepare_linux() -> io::Result<()> {
    if env::var_os("HOST") != env::var_os("TARGET") {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "VIIPER Linux x86_64 共享库需要在对应的 Linux 宿主上构建",
        ));
    }
    let root = cargo_path("CARGO_MANIFEST_DIR")?;
    let out = cargo_path("OUT_DIR")?;
    let upstream = checked_target(Some(&root), Path::new("crates/padnorm-viiper/upstream"))?;
    let raw = checked_target(Some(&root), Path::new("target/viiper_raw_linux"))?;
    let _lock = lock_native(&raw)?;
    let script = upstream.join("build_viiper_raw.sh");
    let patch = upstream.join("raw.patch");
    let library = raw.join("libVIIPER_raw.so");
    let header = raw.join("libVIIPER_raw.h");
    let compiler_env = raw.join("compiler.env");
    for key in ["CC", "PATH"] {
        cargo_directive("rerun-if-env-changed", key);
    }
    let compiler = env::var_os("CC")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "cc".into());
    let compiler_path = env::var_os("PATH")
        .iter()
        .flat_map(env::split_paths)
        .map(|directory| directory.join(&compiler))
        .find(|path| path.is_file())
        .map(fs::canonicalize)
        .transpose()?;
    write_if_changed(&compiler_env, compiler.as_encoded_bytes())?;
    let mut inputs = vec![script.as_path(), patch.as_path(), compiler_env.as_path()];
    inputs.extend(compiler_path.as_deref());
    prepare_cached(
        &raw.join("prepared.inputs"),
        &inputs,
        &[&library, &header],
        || {
            let status = Command::new("bash").arg(&script).arg(&raw).status()?;
            if !status.success() {
                return Err(io::Error::other("构建 VIIPER Linux 运行库失败"));
            }
            Ok(())
        },
    )?;

    let mut files = BTreeMap::from([(PathBuf::from("libVIIPER_raw.so"), library)]);
    let license = root.join("third_party/viiper");
    for (relative, source) in [
        ("LICENSE", root.join("LICENSE")),
        (
            "THIRD_PARTY_NOTICES.md",
            root.join("third_party/THIRD_PARTY_NOTICES.md"),
        ),
        ("licenses/VIIPER/LICENSE.txt", license.join("LICENSE.txt")),
        ("licenses/VIIPER/COPYING.txt", license.join("COPYING.txt")),
        ("licenses/VIIPER/raw.patch", patch),
    ] {
        cargo_directive("rerun-if-changed", source.display());
        files.insert(PathBuf::from(relative), source);
    }
    let runtime = checked_target(Some(&raw), Path::new("runtime"))?;
    fs::create_dir_all(&runtime)?;
    sync_files(&files, &runtime, &out.join("viiper-runtime.inputs"), true)
}

pub(super) fn prepare_viiper(root: &Path, raw: &Path, compiler: &Path) -> io::Result<()> {
    let script = checked_target(
        Some(root),
        Path::new("crates/padnorm-viiper/upstream/build_viiper_raw.ps1"),
    )?;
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

pub(super) fn viiper_state_current(
    stamp: &Path,
    script: &Path,
    compiler: &Path,
) -> io::Result<bool> {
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
                    && padnorm_platform::filesystem::file_stamp(&metadata).is_some_and(
                        |(size, modified, created)| {
                            expected == format!("{size}:{modified}:{created}")
                        },
                    );
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => current = false,
            Err(error) => return Err(error),
        }
    }
    Ok(current && has_script && has_compiler)
}
