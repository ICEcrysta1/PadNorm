//! 映射页面按型号加载配置，保留草稿并分发所属页面的任务结果。

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use iced::widget::{Space, container};
use iced::{Element, Fill, Subscription, Task};

use super as button_mapping;
use crate::devices::gamepad::DeviceDefinition;
use crate::mapping::Snapshot;
use crate::ui::{controls, theme};

#[derive(Clone)]
pub(in crate::ui) struct Workspace {
    directory: PathBuf,
    selected: Option<&'static str>,
    pages: BTreeMap<&'static str, button_mapping::Page>,
    loading: BTreeSet<&'static str>,
    error: Option<String>,
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    ButtonMapping(&'static str, button_mapping::Message),
    RetryLoad,
    Loaded(&'static str, Result<Box<Snapshot>, String>),
}

impl Workspace {
    pub(in crate::ui) fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            selected: None,
            pages: BTreeMap::new(),
            loading: BTreeSet::new(),
            error: None,
        }
    }

    pub(in crate::ui) fn select(
        &mut self,
        device: Option<&'static DeviceDefinition>,
    ) -> Task<Message> {
        let selected = device.map(|device| device.id);
        if self.selected != selected {
            self.selected = selected;
            self.error = None;
        }
        let Some(device) = device else {
            return Task::none();
        };
        if self.pages.contains_key(device.id) || !self.loading.insert(device.id) {
            return Task::none();
        }
        let directory = self.directory.clone();
        Task::perform(
            async move {
                Snapshot::read(&directory, device)
                    .map(Box::new)
                    .map_err(|error| error.to_string())
            },
            move |result| Message::Loaded(device.id, result),
        )
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::RetryLoad => {
                self.select(self.selected.and_then(crate::devices::gamepad::find))
            }
            Message::Loaded(device, result) => {
                self.loading.remove(device);
                match result {
                    Ok(snapshot) => {
                        self.pages.entry(device).or_insert_with(|| {
                            button_mapping::Page::new(self.directory.clone(), *snapshot)
                        });
                        if self.selected == Some(device) {
                            self.error = None;
                        }
                    }
                    Err(error) if self.selected == Some(device) => self.error = Some(error),
                    Err(_) => {}
                }
                Task::none()
            }
            // 异步保存和读取携带型号标识；切换设备后仍交回原页面，避免串配置。
            Message::ButtonMapping(device, message) => self
                .pages
                .get_mut(device)
                .map(|page| {
                    page.update(message)
                        .map(move |message| Message::ButtonMapping(device, message))
                })
                .unwrap_or_else(Task::none),
        }
    }

    pub(in crate::ui) fn subscription(&self) -> Subscription<Message> {
        match self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
        {
            Some((id, page)) => page
                .subscription()
                .with(id)
                .map(|(id, message)| Message::ButtonMapping(id, message)),
            None if self.selected.is_some_and(|id| !self.loading.contains(id)) => {
                iced::time::every(std::time::Duration::from_secs(1)).map(|_| Message::RetryLoad)
            }
            None => Subscription::none(),
        }
    }

    pub(in crate::ui) fn view(&self) -> Element<'_, Message> {
        if let Some((id, page)) = self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
        {
            return page
                .view()
                .map(move |message| Message::ButtonMapping(id, message));
        }
        controls::panel(
            container(
                controls::label(self.error.as_deref().unwrap_or(if self.selected.is_some() {
                    i18n!(loading_mapping)
                } else {
                    i18n!(connect_gamepad)
                }))
                .color(theme::text()),
            )
            .center(Fill),
            theme::background(),
        )
        .into()
    }

    pub(in crate::ui) fn properties(&self) -> Element<'_, Message> {
        match self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
        {
            Some((id, page)) => page
                .properties()
                .map(move |message| Message::ButtonMapping(id, message)),
            None => Space::new().into(),
        }
    }

    pub(in crate::ui) fn profiles(&self) -> Element<'_, Message> {
        match self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
        {
            Some((id, page)) => page
                .profiles()
                .map(move |message| Message::ButtonMapping(id, message)),
            None => Space::new().into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_loads_keep_pending_work_errors_and_results_with_their_device() {
        let temporary_root = std::env::temp_dir().canonicalize().unwrap();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            temporary_root.join(format!("padnorm-page-{}-{unique}", std::process::id()));
        let first = crate::devices::gamepad::DEVICES[0];
        let second = crate::devices::gamepad::DEVICES[1];
        let mut page = Workspace::new(directory.clone());
        // 目录尚不存在；选择设备只创建任务，不在界面线程读取文件。
        drop(page.select(Some(first)));
        drop(page.select(Some(first)));
        assert_eq!(page.loading.len(), 1);
        assert!(page.error.is_none());
        assert!(page.pages.is_empty());
        drop(page.select(Some(second)));
        assert_eq!(page.loading.len(), 2);

        let settings =
            crate::settings::Settings::load_at(&directory.join("settings.yaml")).unwrap();
        for device in [first, second] {
            crate::mapping::Profile::load_active(&directory, &settings, device).unwrap();
        }
        drop(page.update(Message::Loaded(second.id, Err("配置损坏".into()))));
        let saved = Snapshot::read(&directory, first).unwrap();
        drop(page.update(Message::Loaded(first.id, Ok(Box::new(saved)))));
        assert_eq!(page.selected, Some(second.id));
        assert_eq!(page.error.as_deref(), Some("配置损坏"));
        assert!(page.pages.contains_key(first.id));
        assert!(page.loading.is_empty());

        drop(page.select(Some(first)));
        assert!(page.loading.is_empty());
        assert!(page.error.is_none());
        drop(page.select(Some(second)));
        assert!(page.loading.contains(second.id));
        let saved = Snapshot::read(&directory, second).unwrap();
        drop(page.update(Message::Loaded(second.id, Ok(Box::new(saved)))));
        assert!(page.pages.contains_key(second.id));
        assert!(page.loading.is_empty());
        assert!(page.error.is_none());

        let cleanup = directory.canonicalize().unwrap();
        assert!(cleanup.starts_with(&temporary_root) && cleanup != temporary_root);
        std::fs::remove_dir_all(cleanup).unwrap();
    }
}
