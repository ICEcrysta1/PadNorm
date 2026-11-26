//! 外部映射文件导入，复用设备兼容加载及配置目录的创建流程。

use crate::i18n::message;
use std::io;
use std::path::Path;

use super::catalog::Snapshot;
use super::catalog::read_at;

impl Snapshot {
    /// 导入并激活所选文件的独立副本，不修改源文件。
    pub(crate) fn import(&self, directory: &Path, source: &Path) -> io::Result<Self> {
        let current = self.check_current(directory)?;
        let name = source
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    message::err_settings_missing_filename(),
                )
            })?
            .trim();
        if name.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                message::err_mapping_profile_name(),
            ));
        }
        let (_, profile) = read_at(source, self.device)?;
        let name = current.available_profile_name(directory, name);
        current.create_profile(directory, &name, &profile.to_yaml()?, Some(profile))
    }
}

#[cfg(test)]
#[path = "../../tests/src/settings/import_test.rs"]
mod tests;
