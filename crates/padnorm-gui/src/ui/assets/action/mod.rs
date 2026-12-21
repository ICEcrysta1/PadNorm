#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

pub(crate) const CHECK: &[u8] = include_bytes!("Vector/check.svg");
pub(crate) const COPY: &[u8] = include_bytes!("Vector/copy.svg");
pub(crate) const DOWNLOAD: &[u8] = include_bytes!("Vector/download.svg");
pub(crate) const EXPORT: &[u8] = include_bytes!("Vector/export.svg");
pub(crate) const FUNNEL: &[u8] = include_bytes!("Vector/funnel.svg");
pub(crate) const HARD_DRIVE_DOWNLOAD: &[u8] = include_bytes!("Vector/hard-drive-download.svg");
pub(crate) const PENCIL: &[u8] = include_bytes!("Vector/pencil.svg");
pub(crate) const PLUS: &[u8] = include_bytes!("Vector/plus.svg");
pub(crate) const POWER: &[u8] = include_bytes!("Vector/power.svg");
pub(crate) const REDO: &[u8] = include_bytes!("Vector/redo.svg");
pub(crate) const REFRESH_CW: &[u8] = include_bytes!("Vector/refresh-cw.svg");
pub(crate) const ROTATE_CCW: &[u8] = include_bytes!("Vector/rotate-ccw.svg");
pub(crate) const SEARCH: &[u8] = include_bytes!("Vector/search.svg");
pub(crate) const TRASH: &[u8] = include_bytes!("Vector/trash.svg");
pub(crate) const UNDO: &[u8] = include_bytes!("Vector/undo.svg");
pub(crate) const X: &[u8] = include_bytes!("Vector/x.svg");
