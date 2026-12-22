//! 按当前选中项和界面语言订阅一份 README，后台读取并解析。

use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use iced_controls::markdown;
use iced_controls::runtime::Subscription;
use iced_controls::runtime::futures::stream;
use padnorm_core::files::background::Background;
use padnorm_core::plugins::repository::Catalog;
use padnorm_core::plugins::repository::Release;
use padnorm_message::Text;
use padnorm_plugin_api::LocalizedText;

use super::Message;
use super::Page;
use crate::ui::workspace::localized_text;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source {
    Local {
        directory: PathBuf,
        guid: String,
        id: String,
        updated: Option<SystemTime>,
    },
    Online(Release),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Readme {
    source: Source,
    path: String,
}

#[derive(Clone, Debug)]
pub(in crate::ui) struct Document {
    request: Readme,
    body: Result<Vec<markdown::Item>, Text>,
}

impl Readme {
    fn new(paths: &LocalizedText, language: Option<&str>, source: Source) -> Option<Self> {
        let path = localized_text(paths, language);
        (!path.is_empty()).then(|| Self {
            source,
            path: path.to_owned(),
        })
    }

    async fn load(self) -> Document {
        let request = self.clone();
        let body = Background::Detached
            .run(move || {
                let text = match self.source {
                    Source::Local { directory, .. } => {
                        let path = fs_kit::checked_target(Some(&directory), Path::new(&self.path))?;
                        fs_kit::read_text(&path)?
                    }
                    Source::Online(release) => release.fetch_readme(&self.path)?,
                };
                Ok(markdown::parse(&text))
            })
            .await;
        Document { request, body }
    }
}

impl Page {
    fn readme(&self, catalog: &Catalog) -> Option<Readme> {
        if let Some(entry) = self.selected_entry() {
            let manifest = entry.manifest.as_deref()?;
            return Readme::new(
                &manifest.readme,
                manifest.default_language.as_deref(),
                Source::Local {
                    directory: entry.directory.clone(),
                    guid: manifest.guid.clone(),
                    id: manifest.id.clone(),
                    updated: entry.updated_at(),
                },
            );
        }
        let selected = self.selected.as_ref()?;
        let (_, plugin, _) = self
            .online_plugins(catalog)
            .find(|(source, plugin, _)| selected.matches_online(source, plugin.release()))?;
        let listing = plugin.listing();
        let manifest = plugin.manifest()?;
        let (paths, language) = if listing.readme.is_empty() {
            (&manifest.readme, manifest.default_language.as_deref())
        } else {
            (&listing.readme, listing.default_language.as_deref())
        };
        Readme::new(paths, language, Source::Online(plugin.release().clone()))
    }

    pub(in crate::ui) fn readme_subscription(&self, catalog: &Catalog) -> Subscription<Message> {
        let Some(request) = self.readme(catalog) else {
            return Subscription::none();
        };
        if self
            .document
            .as_ref()
            .is_some_and(|doc| doc.request == request)
        {
            return Subscription::none();
        }
        Subscription::run_with(request, |request| {
            let request = request.clone();
            stream::once(async move { Message::ReadmeLoaded(Box::new(request.load().await)) })
        })
    }

    pub(in crate::ui::pages::plugin) fn document(
        &self,
        catalog: &Catalog,
    ) -> Option<Result<&[markdown::Item], &Text>> {
        let request = self.readme(catalog)?;
        let doc = self
            .document
            .as_ref()
            .filter(|doc| doc.request == request)?;
        Some(doc.body.as_deref())
    }
}
