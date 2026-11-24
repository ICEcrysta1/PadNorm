//! 映射页面按型号加载配置，保留草稿并分发所属页面的任务结果。

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use iced::widget::{Space, container};
use iced::{Element, Fill, Subscription, Task};

use super as button_mapping;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::settings::catalog::Snapshot;
use crate::ui::{controls, theme};

#[derive(Clone)]
pub(in crate::ui) struct Workspace {
    directory: PathBuf,
    selected: Option<&'static str>,
    pages: BTreeMap<&'static str, button_mapping::Page>,
    loading: BTreeSet<&'static str>,
    error: Option<String>,
    unconfigured: bool,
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
            unconfigured: false,
        }
    }

    pub(in crate::ui) fn show_unconfigured(&mut self, show: bool) {
        self.unconfigured = show;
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

    /// 切回映射页时立即刷新选中型号，避免订阅门控重启前短暂落后于磁盘状态。
    pub(in crate::ui) fn refresh(&self) -> Task<Message> {
        match self.selected {
            Some(id) if self.pages.contains_key(id) => {
                Task::done(Message::ButtonMapping(id, button_mapping::Message::Tick))
            }
            _ => Task::none(),
        }
    }

    pub(in crate::ui) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::RetryLoad => self.select(
                self.selected
                    .and_then(crate::mapping::gamepad::device::models::find),
            ),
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
                    i18n!(mapping_loading)
                } else if self.unconfigured {
                    i18n!(device_sdl_unconfigured)
                } else {
                    i18n!(device_connect_hint)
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
#[path = "../../../../tests/src/ui/pages/button_mapping/workspace_test.rs"]
mod tests;
