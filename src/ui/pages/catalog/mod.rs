//! 共享映射配置列表的状态与视图。

mod state;
mod view;

pub(in crate::ui) use state::Catalog;
pub(in crate::ui) use state::Message;
pub(in crate::ui) use state::Observed;
pub(in crate::ui) use state::OperationKind;
pub(in crate::ui) use state::profile_name;
pub(in crate::ui) use view::check_icon;
pub(in crate::ui) use view::profile_icon;
