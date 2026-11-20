//! 将当前手柄映射配置导出为独立 YAML 文件。

use std::{io, path::Path};

use super::{
    catalog::{Snapshot, read_at},
    file::{WriteMode, save_file},
};

impl Snapshot {
    /// 导出指定的已保存配置；不覆盖已有文件或更改应用配置。
    pub(crate) fn export(
        &self,
        directory: &Path,
        name: &str,
        destination: &Path,
    ) -> io::Result<()> {
        let current = self.check_current(directory)?;
        let path = current.profile_path(directory, name)?;
        let (_, profile) = read_at(&path, self.device)?;
        let content = profile.to_yaml()?;
        save_file(destination, &content, WriteMode::CreateNew)
    }
}

#[cfg(test)]
#[path = "../../tests/src/settings/export_test.rs"]
mod tests;
