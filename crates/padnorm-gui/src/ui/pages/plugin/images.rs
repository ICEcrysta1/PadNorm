//! 插件 PNG 的解码与本地纹理缓存。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use iced_controls::graphics::rgba_handle;
use iced_controls::render::image;
use padnorm_core::integrations::errors::to_text;
use padnorm_core::plugins::ButtonTarget;
use padnorm_core::plugins::Diagnostic;
use padnorm_core::plugins::Registry;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_plugin_api::DEFAULT_LANGUAGE;
use padnorm_plugin_api::DiagnosticLevel;

#[derive(Clone, Debug)]
pub(in crate::ui) struct PngHandle {
    pub(in crate::ui) handle: image::Handle,
}

impl PngHandle {
    pub(in crate::ui) fn decode(bytes: &[u8]) -> io::Result<Self> {
        let image = resvg::tiny_skia::Pixmap::decode_png(bytes).map_err(io::Error::other)?;
        // Iced 接收直 RGBA，避免把解码后的预乘颜色再次乘以透明度。
        let rgba = image
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let pixel = pixel.demultiply();
                [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
            })
            .collect();
        Ok(Self {
            handle: rgba_handle(image.width(), image.height(), rgba),
        })
    }
}

pub(in crate::ui) type ButtonIcons = BTreeMap<ButtonTarget, PngHandle>;
type Stamp = (SystemTime, u64);
pub(super) type IconCache = BTreeMap<PathBuf, (Option<Stamp>, PngHandle)>;

#[derive(Clone, Debug, Default)]
pub(in crate::ui) struct LocalIcons {
    pub(super) cache: IconCache,
    pub(super) logos: BTreeMap<PathBuf, PngHandle>,
    pub(super) buttons: ButtonIcons,
    pub(super) diagnostics: BTreeMap<PathBuf, Vec<Diagnostic>>,
}

impl LocalIcons {
    pub(super) fn load(registry: &Registry, previous: &IconCache) -> Self {
        let mut result = Self::default();
        let mut registered = BTreeMap::new();
        for entry in registry.entries() {
            let Some(manifest) = &entry.manifest else {
                continue;
            };
            let paths: BTreeSet<_> = manifest
                .logo
                .iter()
                .chain(
                    manifest
                        .buttons
                        .iter()
                        .chain(&manifest.sticks)
                        .chain(&manifest.triggers)
                        .filter_map(|control| control.icon.as_ref()),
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
                                message: message::err_plugin_icon(
                                    &name,
                                    &absolute,
                                    &to_text(&error),
                                ),
                            });
                    }
                }
            }
            if let Some(path) = &manifest.logo
                && let Some((_, logo)) = result.cache.get(&entry.directory.join(path))
            {
                result.logos.insert(entry.directory.clone(), logo.clone());
            }
            if entry.is_registered() {
                registered.insert(manifest.guid.as_str(), &entry.directory);
            }
        }
        result.buttons = registry
            .button_targets()
            .iter()
            .filter_map(|target| {
                let (manifest, declaration) = target.declaration(registry)?;
                let directory = registered.get(manifest.guid.as_str())?;
                let path = directory.join(declaration.icon.as_ref()?);
                let (_, icon) = result.cache.get(&path)?;
                Some((target.clone(), icon.clone()))
            })
            .collect();
        result
    }
}

fn load_icon(
    directory: &Path,
    relative: &Path,
    previous: Option<&(Option<Stamp>, PngHandle)>,
) -> io::Result<(Option<Stamp>, PngHandle)> {
    // 即使能复用纹理，也要重新检查目录和资源是否被替换成链接。
    let path = files::checked_target(Some(directory), relative)?;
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
    Ok((stamp, PngHandle::decode(&files::read_bytes(&path)?)?))
}
