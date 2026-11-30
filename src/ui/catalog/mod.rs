//! 共享配置目录及其配置操作菜单。

mod native;
mod profile_menu;
mod state;
mod view;

pub(super) use state::Catalog;
pub(super) use state::Message;
pub(super) use state::Observed;
pub(super) use state::OperationKind;
pub(super) use state::profile_name;
pub(super) use view::check_icon;
pub(super) use view::profile_icon;
