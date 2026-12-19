//! 页面提供内容，窗口按实际布局注入各区的下拉菜单边界。

use iced_controls::Element;

use crate::ui::app::theme::Palette;

type Content<'a, M> = Box<dyn Fn(Palette) -> Element<'a, M> + 'a>;

pub(in crate::ui) struct View<'a, M> {
    pub(in crate::ui) header: Option<Element<'a, M>>,
    pub(in crate::ui) body: Content<'a, M>,
    pub(in crate::ui) properties: Option<Content<'a, M>>,
}

impl<'a, M: 'a> View<'a, M> {
    pub(in crate::ui) fn new(body: impl Fn(Palette) -> Element<'a, M> + 'a) -> Self {
        Self {
            header: None,
            body: Box::new(body),
            properties: None,
        }
    }

    pub(in crate::ui) fn header(mut self, header: impl Into<Element<'a, M>>) -> Self {
        self.header = Some(header.into());
        self
    }

    pub(in crate::ui) fn properties(
        mut self,
        properties: impl Fn(Palette) -> Element<'a, M> + 'a,
    ) -> Self {
        self.properties = Some(Box::new(properties));
        self
    }

    pub(in crate::ui) fn map<N: 'a>(self, f: impl Fn(M) -> N + Copy + 'a) -> View<'a, N> {
        let map = move |content: Content<'a, M>| -> Content<'a, N> {
            Box::new(move |palette| content(palette).map(f))
        };
        View {
            header: self.header.map(|header| header.map(f)),
            body: map(self.body),
            properties: self.properties.map(map),
        }
    }
}
