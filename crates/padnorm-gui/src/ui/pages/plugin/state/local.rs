//! 按注册快照在后台读取本地安装包大小和插件图标。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use iced_controls::graphics::decode_png;
use iced_controls::render::image;
use padnorm_core::integrations::errors::to_text;
use padnorm_core::plugins::Diagnostic;
use padnorm_core::plugins::DiagnosticLevel;
use padnorm_core::plugins::Registry;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_plugin_api::DEFAULT_LANGUAGE;

use crate::assets::keys::PluginButtonIcons;

type Stamp = (SystemTime, u64);
pub(super) type IconCache = BTreeMap<PathBuf, (Option<Stamp>, image::Handle)>;

#[derive(Clone, Debug, Default)]
pub(in crate::ui) struct LocalAssets {
    pub(super) cache: IconCache,
    pub(in crate::ui::pages::plugin) sizes: BTreeMap<PathBuf, u64>,
    pub(in crate::ui::pages::plugin) logos: BTreeMap<PathBuf, image::Handle>,
    pub(in crate::ui) buttons: PluginButtonIcons,
    pub(in crate::ui::pages::plugin) diagnostics: BTreeMap<PathBuf, Vec<Diagnostic>>,
}

impl LocalAssets {
    pub(super) fn load(registry: &Registry, previous: &IconCache) -> Self {
        let mut result = Self::default();
        for entry in registry.entries() {
            let Some(manifest) = &entry.manifest else {
                continue;
            };
            if let Some(bytes) = package_size(&entry.directory, &manifest.files) {
                result.sizes.insert(entry.directory.clone(), bytes);
            }
            let paths: BTreeSet<_> = manifest
                .logo
                .iter()
                .chain(
                    manifest
                        .controls()
                        .filter_map(|(_, control)| control.icon.as_ref()),
                )
                .collect();
            for path in paths {
                let path = Path::new(path);
                let absolute = entry.directory.join(path);
                match load_icon(&entry.directory, path, previous.get(&absolute)) {
                    Ok(icon) => {
                        result.cache.insert(absolute, icon);
                    }
                    Err(error) => {
                        let name = Text::localized(
                            manifest.name.0.clone(),
                            manifest
                                .default_language
                                .as_deref()
                                .unwrap_or(DEFAULT_LANGUAGE),
                        );
                        result
                            .diagnostics
                            .entry(entry.directory.clone())
                            .or_default()
                            .push(Diagnostic {
                                plugin: Some(manifest.guid.clone()),
                                level: DiagnosticLevel::Warning,
                                message: message::err_plugin_icon(&name, path, &to_text(&error)),
                            });
                    }
                }
            }
            if let Some(path) = &manifest.logo
                && let Some((_, logo)) = result.cache.get(&entry.directory.join(path))
            {
                result.logos.insert(entry.directory.clone(), logo.clone());
            }
        }
        result.buttons = registry
            .button_targets()
            .iter()
            .filter_map(|target| {
                let path = target.icon_path(registry)?;
                let (_, icon) = result.cache.get(&path)?;
                Some((target.clone(), icon.clone()))
            })
            .collect();
        result
    }
}

// 与安装时复制的文件范围一致，未声明的用户文件不计入安装包。
fn package_size(directory: &Path, files: &[String]) -> Option<u64> {
    let mut paths: BTreeSet<_> = files
        .iter()
        .map(String::as_str)
        .filter(|file| !file.eq_ignore_ascii_case("manifest.yaml"))
        .collect();
    paths.insert("manifest.yaml");
    paths.into_iter().try_fold(0u64, |total, file| {
        let path = fs_kit::checked_target(Some(directory), Path::new(file)).ok()?;
        let metadata = fs::metadata(path).ok()?;
        metadata.is_file().then_some(())?;
        total.checked_add(metadata.len())
    })
}

fn load_icon(
    directory: &Path,
    relative: &Path,
    previous: Option<&(Option<Stamp>, image::Handle)>,
) -> io::Result<(Option<Stamp>, image::Handle)> {
    // 即使能复用纹理，也要重新检查目录和资源是否被替换成链接。
    let path = fs_kit::checked_target(Some(directory), relative)?;
    let metadata = fs::metadata(&path)?;
    let stamp = metadata
        .modified()
        .ok()
        .map(|modified| (modified, metadata.len()));
    if let Some((previous_stamp, icon)) = previous
        && stamp.is_some()
        && stamp == *previous_stamp
    {
        return Ok((stamp, icon.clone()));
    }
    Ok((stamp, decode_png(&fs_kit::read_bytes(&path)?)?))
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/plugin/state/local_test.rs"]
mod tests;
