//! VIIPER 上游补丁产物及缓存登记，供部署它的应用构建脚本复用。

use std::fs;
use std::io;
use std::path::Path;

use super::cargo_directive;
use super::checked_file;
use super::checked_target;
use super::read_optional;
use super::run_powershell;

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
