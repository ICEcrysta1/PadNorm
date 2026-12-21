//! 共享映射配置列表的状态与视图。

mod list;
mod menu;
mod state;

pub(in crate::ui) use state::Catalog;
pub(in crate::ui) use state::Message;
pub(in crate::ui) use state::OperationKind;
pub(in crate::ui) use state::profile_name;
