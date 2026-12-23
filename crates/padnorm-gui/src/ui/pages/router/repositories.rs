//! 插件管理和设置共用的在线仓库刷新与预览校验。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io;

use iced_controls::graphics::decode_png;
use iced_controls::render::image;
use iced_controls::runtime::Task;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Output;
use padnorm_core::plugins::repository;
use padnorm_core::plugins::repository::Sources;
use padnorm_core::plugins::repository::Update;
use padnorm_message::Text;
use padnorm_message::message;

use super::Message;
use crate::ui::app::task::Operation;
use crate::ui::app::task::progress_task;

/// 两个页面共用的在线仓库目录及正在进行的刷新。
#[derive(Clone)]
pub(super) struct OnlineCatalog {
    output: Output,
    sources: Sources,
    pub(super) catalog: repository::Catalog,
    pub(super) logos: BTreeMap<repository::Release, image::Handle>,
    // 同时只有一次刷新，进度与完成消息按序到达，共用启动时的来源。
    pub(super) refresh: Operation<Sources>,
}

impl OnlineCatalog {
    pub(super) fn new(sources: Sources, output: Output) -> Self {
        Self {
            output,
            sources,
            catalog: repository::Catalog::default(),
            logos: BTreeMap::new(),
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
        self.retain_logos();
        true
    }

    pub(super) fn refresh(&mut self) -> Task<Message> {
        self.refresh.run(self.sources.clone(), || {
            let sources = self.sources.list();
            let mut catalog = self.catalog.clone();
            let output = self.output.clone();
            let cached_logos = self.logos.clone();
            progress_task(
                move |publish| {
                    catalog.refresh(
                        &sources,
                        |update| publish(Message::RepositoryUpdated(update)),
                        |fetch_logo, source, plugin| {
                            let release = plugin.release();
                            let logo = if let Some(cached) = cached_logos.get(release) {
                                Ok(Some(cached.clone()))
                            } else {
                                load_online_logo(plugin, fetch_logo)
                            };
                            match logo {
                                Ok(Some(logo)) => publish(Message::RepositoryLogo(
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
                Message::RepositoriesRefreshed,
            )
        })
    }

    pub(super) fn apply(&mut self, update: Update) -> Option<String> {
        if self.refresh.active() != Some(&self.sources) {
            return None;
        }
        // 单个清单预览不会改变索引顺序或淘汰图标。
        let Update::Index(index) = &update else {
            self.catalog.update(update);
            return None;
        };
        let refreshed = index.error.is_none().then(|| index.source.url.clone());
        self.catalog.update(update);
        let order = self.sources.list();
        self.catalog
            .indexes
            .sort_by_key(|index| order.iter().position(|source| source == &index.source));
        self.retain_logos();
        refreshed
    }

    fn retain_logos(&mut self) {
        let visible: BTreeSet<_> = self
            .catalog
            .indexes
            .iter()
            .filter(|index| index.source.enabled)
            .flat_map(|index| &index.plugins)
            .filter(|plugin| plugin.manifest().is_some())
            .map(repository::Plugin::release)
            .collect();
        self.logos.retain(|release, _| visible.contains(release));
    }

    pub(super) fn apply_logo(
        &mut self,
        source: &str,
        release: repository::Release,
        logo: image::Handle,
    ) {
        if self.refresh.active() == Some(&self.sources)
            && self.catalog.indexes.iter().any(|index| {
                index.source.enabled
                    && index.source.url == source
                    && index
                        .plugins
                        .iter()
                        .any(|plugin| plugin.release() == &release && plugin.manifest().is_some())
            })
        {
            self.logos.insert(release, logo);
        }
    }

    pub(super) fn complete(&mut self, result: Result<repository::Catalog, Text>) -> Task<Message> {
        let current = self.refresh.active() == Some(&self.sources);
        self.refresh.finish();
        if !current {
            return self.refresh();
        }
        match result {
            Ok(catalog) => {
                self.catalog = catalog;
                self.retain_logos();
            }
            Err(error) => self.output.error(Category::Settings, error),
        }
        Task::none()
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
