use super::*;

impl Pages {
    /// 当前选中型号（与左侧栏选区联动），供回归观察 Window 同步。
    pub(in crate::ui) fn selected(&self) -> Option<&'static str> {
        self.catalog.selected()
    }
}
