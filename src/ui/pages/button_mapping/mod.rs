//! 映射页面、工作区及控件选区的模块入口。

mod diagram;
mod layout;
mod page;
mod properties;
pub(in crate::ui) mod selection;
pub(in crate::ui) mod workspace;

pub(in crate::ui) use page::BindingEdit;
pub(in crate::ui) use page::CurveEdit;
pub(in crate::ui) use page::Message;
pub(in crate::ui) use page::Page;
