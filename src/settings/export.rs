//! 将当前手柄映射配置导出为独立 YAML 文件。

use std::{io, path::Path};

use super::{
    catalog::Snapshot,
    file::{WriteMode, save_file},
};

impl Snapshot {
    /// 导出当前已保存的配置；不覆盖已有文件或更改应用配置。
    #[allow(dead_code, reason = "导出入口等待界面接入")]
    pub(crate) fn export(&self, directory: &Path, destination: &Path) -> io::Result<()> {
        let current = self.check_current(directory)?;
        let content = current.profile.to_yaml()?;
        save_file(destination, &content, WriteMode::CreateNew)
    }
}

#[cfg(test)]
#[path = "../../tests/src/settings/export_test.rs"]
mod tests;
