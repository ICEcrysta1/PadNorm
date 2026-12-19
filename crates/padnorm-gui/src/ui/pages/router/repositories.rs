//! 插件管理和设置共用的在线仓库刷新与预览校验。

use std::io;

use iced_controls::graphics::decode_png;
use iced_controls::render::image;
use iced_controls::runtime::Task;
use padnorm_core::files::background::Background;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Output;
use padnorm_core::plugins::repository;
use padnorm_core::plugins::repository::Sources;
use padnorm_core::plugins::repository::Update;
use padnorm_message::Text;
use padnorm_message::message;

use super::Message;
use crate::ui::app::task::Operation;
use crate::ui::app::task::background_task;
use crate::ui::pages::plugin;

/// 两个页面共用的在线仓库目录及正在进行的刷新。
#[derive(Clone)]
pub(super) struct OnlineCatalog {
    output: Output,
    sources: Sources,
    pub(super) catalog: repository::Catalog,
    pub(super) refresh: Operation,
}

impl OnlineCatalog {
    pub(super) fn new(sources: Sources, output: Output) -> Self {
        Self {
            output,
            sources,
            catalog: repository::Catalog::default(),
            refresh: Operation::default(),
        }
    }

    pub(super) fn update_sources(&mut self, sources: &Sources) -> bool {
        if &self.sources == sources {
            return false;
        }
        self.sources = sources.clone();
        let active = sources.list();
        self.catalog
            .indexes
            .retain(|index| index.source.enabled && active.contains(&index.source));
        true
    }

    pub(super) fn refresh(&mut self, cached_logos: &plugin::OnlineLogos) -> Task<Message> {
        self.refresh.run((), || {
            let sources = self.sources.clone();
            let request = sources.clone();
            let mut catalog = self.catalog.clone();
            let output = self.output.clone();
            let cached_logos = cached_logos.clone();
            background_task(
                Background::Detached,
                move |publish| {
                    catalog.refresh(
                        &request.list(),
                        |update| publish(Message::RepositoryUpdated(request.clone(), update)),
                        |fetch_logo, source, plugin| {
                            let release = plugin.release();
                            let logo = if let Some(cached) = cached_logos.get(release) {
                                Ok(Some(cached.clone()))
                            } else {
                                load_online_logo(plugin, fetch_logo)
                            };
                            match logo {
                                Ok(Some(logo)) => publish(Message::RepositoryLogo(
                                    request.clone(),
                                    source.to_owned(),
                                    release.clone(),
                                    logo,
                                )),
                                Ok(None) => {}
                                Err(error) => output.error(
                                    Category::Plugin,
                                    message::message_context(source, &Text::from(error)),
                                ),
                            }
                        },
                        &output,
                    );
                    Ok(catalog)
                },
                move |result| Message::RepositoriesRefreshed(sources, result),
            )
        })
    }

    pub(super) fn apply(&mut self, sources: &Sources, update: Update) -> bool {
        if sources != &self.sources {
            return false;
        }
        self.catalog.update(update);
        let order = self.sources.list();
        self.catalog
            .indexes
            .sort_by_key(|index| order.iter().position(|source| source == &index.source));
        true
    }

    pub(super) fn accepts_logo(
        &self,
        sources: &Sources,
        source: &str,
        release: &repository::Release,
    ) -> bool {
        sources == &self.sources
            && self.catalog.indexes.iter().any(|index| {
                index.source.enabled
                    && index.source.url == source
                    && index
                        .plugins
                        .iter()
                        .any(|plugin| plugin.release() == release && plugin.manifest().is_some())
            })
    }

    pub(super) fn complete(
        &mut self,
        sources: Sources,
        result: Result<repository::Catalog, Text>,
        cached_logos: &plugin::OnlineLogos,
    ) -> (Task<Message>, bool) {
        self.refresh.finish();
        if sources != self.sources {
            return (self.refresh(cached_logos), false);
        }
        match result {
            Ok(catalog) => {
                self.catalog = catalog;
                (Task::none(), true)
            }
            Err(error) => {
                self.output.error(Category::Settings, error);
                (Task::none(), false)
            }
        }
    }
}

fn load_online_logo(
    plugin: &repository::Plugin,
    fetch_logo: impl FnOnce() -> io::Result<Option<Vec<u8>>>,
) -> io::Result<Option<image::Handle>> {
    let invalid_png = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            message::err_plugin_preview_png(),
        )
    };
    if plugin
        .manifest()
        .and_then(|manifest| manifest.logo.as_deref())
        .is_some_and(|path| !path.to_ascii_lowercase().ends_with(".png"))
    {
        return Err(invalid_png());
    }
    let Some(bytes) = fetch_logo()? else {
        return Ok(None);
    };
    // 解码器按 PNG 声明的尺寸分配像素缓冲区，先检查宽高。
    let dimensions = bytes
        .strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        .and_then(|rest| rest.first_chunk::<8>())
        .ok_or_else(invalid_png)?;
    if dimensions
        .as_chunks::<4>()
        .0
        .iter()
        .any(|value| u32::from_be_bytes(*value) > 4096)
    {
        return Err(invalid_png());
    }
    decode_png(&bytes).map(Some)
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/router/repositories_test.rs"]
mod tests;
