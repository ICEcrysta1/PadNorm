//! 外部映射文件导入，复用设备兼容加载及配置目录的创建流程。

use std::{io, path::Path};

use super::{
    catalog::{Snapshot, profile_error, read_text},
    profile::Profile,
};

impl Snapshot {
    /// 导入并激活所选文件的独立副本，不修改源文件。
    #[allow(dead_code, reason = "导入入口等待界面接入")]
    pub(crate) fn import(&self, directory: &Path, source: &Path) -> io::Result<Self> {
        let current = self.check_current(directory)?;
        let name = source
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    i18n!(err_settings_missing_filename),
                )
            })?
            .trim();
        if name.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                i18n!(err_mapping_profile_name),
            ));
        }
        let content = read_text(source)?;
        // 暂时只识别来源型号，不根据它改变导入行为。
        let (profile, _source_device) = Profile::parse_with_source_device(&content, self.device)
            .map_err(|error| profile_error(source, error))?;
        let name = current.available_profile_name(directory, name);
        current.create_profile(directory, &name, &profile.to_yaml()?, true)
    }
}

#[cfg(test)]
#[path = "../../tests/src/settings/import_test.rs"]
mod tests;
