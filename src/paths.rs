//! 应用共用的路径校验入口。

use std::io;
use std::path::Path;
use std::path::PathBuf;

pub(crate) fn checked_target(root: Option<&Path>, relative: &Path) -> io::Result<PathBuf> {
    ::files::checked_target(root, relative).map_err(crate::i18n::paths::localize)
}
