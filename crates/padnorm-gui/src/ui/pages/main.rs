//! 切换主页面，协调共享 Catalog（配置基线权威）与映射草稿工作区。

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use iced_controls::Element;
use iced_controls::graphics::decode_png;
use iced_controls::layout::Column;
use iced_controls::layout::Fill;
use iced_controls::layout::Pixels;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::space;
use iced_controls::render::image;
use iced_controls::runtime::Task;
use iced_controls::style::Font;
use iced_controls::style::font;
use iced_controls::text::text;
use padnorm_core::files::background::Background;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Output;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::plugins::PluginPhase;
use padnorm_core::plugins::repository;
use padnorm_core::plugins::repository::Sources;
use padnorm_core::plugins::repository::Update;
use padnorm_core::settings::Settings;
use padnorm_message::Text;
use padnorm_message::message;

use super::catalog;
use super::catalog::Catalog;
use super::mapping::other_config_view;
use super::mapping::workspace;
use super::plugin;
use super::setting;
use crate::ui::configuration::GuiSettings;
use crate::ui::task::Operation;
use crate::ui::task::background_task;
use crate::ui::theme;
use crate::ui::theme::Palette;

/// 主区与属性区共用面包屑行高和下方留白，较高的标题只占用留白，不下推首张卡片或操作行。
pub(super) fn panel_header<'a, M: 'a>(
    heading: impl Into<Element<'a, M>>,
    first_row: impl Into<Element<'a, M>>,
) -> Column<'a, M> {
    column![
        container(heading).height(theme::CAPTION_LINE_HEIGHT + 14.0),
        first_row.into(),
    ]
}

pub(super) fn page_title(palette: Palette, title: &'static str) -> text::Text<'static> {
    text(title)
        .font(Font {
            weight: font::Weight::Semibold,
            ..palette.font()
        })
        .size(theme::TITLE_SIZE)
        .line_height(Pixels(theme::TITLE_LINE_HEIGHT))
        .color(palette.text_bright)
        .width(Fill)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Page {
    Mapping,
    OtherConfig,
    Plugin,
    Setting,
}

#[derive(Clone)]
pub(in crate::ui) struct MainPage {
    pub(in crate::ui) active: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    catalog: Catalog,
    mapping: workspace::Workspace,
    plugin: plugin::Page,
    setting: setting::Page,
    online: OnlineCatalog,
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    Back,
    Forward,
    Catalog(catalog::Message),
    Mapping(workspace::Message),
    Plugin(plugin::Message),
    Setting(setting::Message),
    RefreshRepositories,
    RepositoryUpdated(Sources, Update),
    RepositoryLogo(Sources, String, repository::Release, image::Handle),
    RepositoriesRefreshed(Sources, Result<repository::Catalog, Text>),
}

/// 两个页面共用的在线仓库目录及正在进行的刷新。
#[derive(Clone)]
struct OnlineCatalog {
    output: Output,
    sources: Sources,
    catalog: repository::Catalog,
    refresh: Operation,
}

impl OnlineCatalog {
    fn new(sources: Sources, output: Output) -> Self {
        Self {
            output,
            sources,
            catalog: repository::Catalog::default(),
            refresh: Operation::default(),
        }
    }

    fn update_sources(&mut self, sources: &Sources) -> bool {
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

    fn refresh(&mut self, cached_logos: &plugin::OnlineLogos) -> Task<Message> {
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

    fn apply(&mut self, sources: &Sources, update: Update) -> bool {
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

    fn accepts_logo(&self, sources: &Sources, source: &str, release: &repository::Release) -> bool {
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

    fn complete(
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

impl MainPage {
    pub(in crate::ui) fn new(
        directory: PathBuf,
        commands: std::sync::mpsc::Sender<padnorm_core::mapping::gamepad::Command>,
        wake: padnorm_platform::wait::Wake,
        settings: &Settings,
        gui: &GuiSettings,
        revision: Arc<AtomicU64>,
        output: &Output,
    ) -> Self {
        Self {
            active: Page::Mapping,
            back: Vec::new(),
            forward: Vec::new(),
            catalog: Catalog::new(directory.clone(), revision, output.clone()),
            online: OnlineCatalog::new(settings.repositories.clone(), output.clone()),
            setting: setting::Page::new(
                directory,
                settings.repositories.clone(),
                settings.language,
                settings.restore_mapping,
                gui,
                output.clone(),
            ),
            mapping: workspace::Workspace::new(output.clone()),
            plugin: plugin::Page::new(commands, wake, output.clone()),
        }
    }

    pub(in crate::ui) fn theme(&self) -> &theme::Runtime {
        &self.setting.theme
    }

    pub(in crate::ui) fn load_theme(&mut self) -> Task<Message> {
        self.setting.load_theme().map(Message::Setting)
    }

    pub(in crate::ui) fn theme_loading(&self) -> bool {
        self.setting.theme_loading()
    }

    pub(in crate::ui) fn navigate(&mut self, page: Page) -> Task<Message> {
        if self.active != page {
            self.back.push(self.active);
            self.forward.clear();
        }
        self.show(page)
    }

    pub(in crate::ui) fn history(&self) -> [Option<Message>; 2] {
        [
            self.back.last().map(|_| Message::Back),
            self.forward.last().map(|_| Message::Forward),
        ]
    }

    fn show(&mut self, page: Page) -> Task<Message> {
        self.active = page;
        if matches!(page, Page::Setting | Page::Plugin) {
            let refresh = if self.online.catalog.indexes.is_empty() {
                self.online.refresh(self.plugin.online_logos())
            } else {
                Task::none()
            };
            Task::batch([refresh, self.setting.load_mappings().map(Message::Setting)])
        } else {
            // 映射基线由统一显示事件更新，切回映射页无需额外读盘。
            Task::none()
        }
    }

    pub(in crate::ui) fn status(
        &mut self,
        remembered_devices: &BTreeMap<String, String>,
        phases: Option<BTreeMap<String, PluginPhase>>,
        diagnostics: Option<Vec<padnorm_core::plugins::Diagnostic>>,
    ) -> Task<Message> {
        self.plugin.status(phases, diagnostics);
        self.setting
            .status(remembered_devices)
            .map(Message::Setting)
    }

    pub(in crate::ui) fn select(
        &mut self,
        device: Option<&'static DeviceDefinition>,
        connected: Option<&padnorm_core::mapping::gamepad::DeviceStatus>,
    ) -> Task<Message> {
        let capabilities = device.map(|model| {
            connected.map_or_else(|| model.input_capabilities(), |pad| pad.info.capabilities)
        });
        self.plugin.device = device.zip(capabilities);
        self.mapping.select(device, capabilities, &self.catalog);
        self.catalog.select(device).map(Message::Catalog)
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Back | Message::Forward => {
                let (from, to) = if matches!(message, Message::Back) {
                    (&mut self.back, &mut self.forward)
                } else {
                    (&mut self.forward, &mut self.back)
                };
                let Some(page) = from.pop() else {
                    return Task::none();
                };
                to.push(self.active);
                self.show(page)
            }
            Message::RefreshRepositories => self.online.refresh(self.plugin.online_logos()),
            Message::RepositoryUpdated(sources, update) => {
                if self.online.apply(&sources, update) {
                    self.plugin.refresh_catalog(&self.online.catalog);
                }
                Task::none()
            }
            Message::RepositoryLogo(sources, source, release, logo) => {
                if self.online.accepts_logo(&sources, &source, &release) {
                    self.plugin.set_online_logo(release, logo);
                }
                Task::none()
            }
            Message::RepositoriesRefreshed(sources, result) => {
                let (task, applied) =
                    self.online
                        .complete(sources, result, self.plugin.online_logos());
                if applied {
                    self.plugin.refresh_catalog(&self.online.catalog);
                }
                task
            }
            Message::Plugin(message) => {
                let mut registry_operation_finished = false;
                let task = self
                    .plugin
                    .update(message, &mut registry_operation_finished)
                    .map(Message::Plugin);
                if registry_operation_finished {
                    Task::batch([task, self.load_theme()])
                } else {
                    task
                }
            }
            Message::Mapping(message) => {
                self.mapping
                    .update(message, &mut self.catalog, self.plugin.registry())
            }
            Message::Catalog(message) => self
                .mapping
                .apply_catalog(&mut self.catalog, message)
                .map(Message::Catalog),
            Message::Setting(message) => {
                let task = self.setting.update(message).map(Message::Setting);
                if self.online.update_sources(self.setting.sources()) {
                    self.plugin.refresh_catalog(&self.online.catalog);
                    Task::batch([task, self.online.refresh(self.plugin.online_logos())])
                } else {
                    task
                }
            }
        }
    }

    pub(in crate::ui) fn settings_changed(&mut self) -> Task<Message> {
        self.update(Message::Setting(setting::Message::ExternalChanged))
    }

    pub(in crate::ui) fn gui_settings_changed(&mut self, settings: &GuiSettings) -> Task<Message> {
        self.setting
            .gui_settings_changed(settings)
            .map(Message::Setting)
    }

    pub(in crate::ui) fn set_registry(
        &mut self,
        registry: Arc<padnorm_core::plugins::Registry>,
    ) -> Task<Message> {
        let refresh_theme = self.setting.set_registry(registry.clone());
        let plugins = self.plugin.set_registry(registry).map(Message::Plugin);
        if refresh_theme {
            Task::batch([plugins, self.load_theme()])
        } else {
            plugins
        }
    }

    pub(in crate::ui) fn view(&self, palette: Palette) -> Element<'_, Message> {
        match self.active {
            Page::Mapping => self
                .mapping
                .view(palette, &self.catalog, &self.plugin.button_icons)
                .map(Message::Mapping),
            Page::OtherConfig => {
                other_config_view(palette, &self.mapping, &self.catalog).map(Message::Mapping)
            }
            Page::Plugin => {
                self.plugin
                    .view(palette, &self.online.catalog, self.online.refresh.running())
            }
            Page::Setting => self
                .setting
                .view(
                    palette,
                    &self.online.catalog,
                    self.online.refresh.running(),
                    self.plugin.registry(),
                )
                .map(Message::Setting),
        }
    }

    pub(in crate::ui) fn properties(&self, palette: Palette) -> Element<'_, Message> {
        match self.active {
            Page::Mapping => self
                .mapping
                .properties(
                    palette,
                    &self.catalog,
                    self.plugin.registry(),
                    &self.plugin.button_icons,
                )
                .map(Message::Mapping),
            Page::Plugin => self
                .plugin
                .properties(palette, &self.online.catalog)
                .map(Message::Plugin),
            Page::OtherConfig | Page::Setting => space().into(),
        }
    }

    pub(in crate::ui) fn profiles(&self, palette: Palette) -> Element<'_, Message> {
        let Some(selected) = self.catalog.selected() else {
            return space().into();
        };
        let dirty = self.mapping.selected_dirty();
        self.catalog
            .profiles(palette, selected, dirty)
            .map(Message::Catalog)
    }
}

#[cfg(test)]
#[path = "../../../tests/src/ui/pages/main_test.rs"]
mod tests;
