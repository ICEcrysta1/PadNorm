//! 将当前手柄映射配置导出为独立 YAML 文件。

use std::io;
use std::path::Path;

use super::catalog::Snapshot;
use crate::files::io::WriteMode;
use crate::files::io::save_file;

impl Snapshot {
    /// 导出指定的已保存配置；调用方负责确认覆盖已有文件。
    pub(crate) fn export(
        &self,
        directory: &Path,
        name: &str,
        destination: &Path,
    ) -> io::Result<()> {
        let current = self.check_current(directory)?;
        let path = current.profile_path(directory, name)?;
        let content = current.profile_text(&path)?;
        save_file(destination, &content, WriteMode::Overwrite)
    }
}

#[cfg(test)]
#[path = "../../tests/src/files/export_test.rs"]
mod tests;
