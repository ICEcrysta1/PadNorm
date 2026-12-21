//! 标题栏、工作区与主题过渡的组合。

use iced_controls::Element;
use iced_controls::graphics::theme_reveal;
use iced_controls::interaction::sensor;
use iced_controls::layout::column;
use iced_controls::layout::stack;

use super::layout;
use super::state::Message;
use super::state::ThemeChange;
use super::state::Window;

impl Window {
    pub(super) fn view(&self) -> Element<'_, Message> {
        let palette = self.visible_palette();
        let body = self.layout.view(
            palette,
            self.pages.active,
            |palette| {
                self.sidebar.view(
                    palette,
                    self.pages.active,
                    self.pages.profiles(palette).map(Message::Pages),
                    Message::Sidebar,
                    Message::Navigate,
                    Message::OpenProjectRepository,
                )
            },
            |palette| self.pages.view(palette).map(Message::Pages),
            Message::Layout,
        );
        let titlebar = self.titlebar.view(
            palette,
            self.layout.sidebar_progress(),
            Message::ToggleSidebar,
            self.pages
                .history()
                .map(|action| action.map(Message::Pages)),
            Message::Exit,
            Message::Titlebar,
        );
        let mut layers = stack![column![titlebar, body]];
        if let Some(ThemeChange::Revealing(frame)) = &self.theme_change {
            layers = layers.push(theme_reveal(
                frame,
                palette.theme_transition(),
                Message::ThemeFrame(self.pages.theme().generation(), None),
            ));
        }
        sensor(layers)
            .on_resize(|size| Message::Layout(layout::Message::Resized(size)))
            .into()
    }
}

#[cfg(test)]
#[path = "../../../tests/src/ui/window/view_test.rs"]
mod tests;
