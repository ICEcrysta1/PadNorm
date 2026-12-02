//! 映射配置与插件清单的文件选择对话框显示入口。

use std::io;
use std::path::PathBuf;

use padnorm_i18n::message;
use padnorm_platform::dialogs::Filter;
use padnorm_platform::dialogs::select_file;

/// 选择待导入的 YAML 映射文件。
pub(crate) fn import_profile() -> io::Result<Option<PathBuf>> {
    select_file(message::profile_import_title(), profile_filter(), None).map_err(|error| {
        io::Error::other(padnorm_message::message::profile_import_dialog_error(
            &error,
        ))
    })
}

/// 选择导出路径；已有文件由系统对话框确认覆盖。
pub(crate) fn export_profile(name: &str) -> io::Result<Option<PathBuf>> {
    select_file(
        message::profile_export_title(),
        profile_filter(),
        Some((name, "yaml")),
    )
    .map_err(|error| {
        io::Error::other(padnorm_message::message::profile_export_dialog_error(
            &error,
        ))
    })
}

/// 选择本地插件的能力声明文件。
pub(crate) fn choose_manifest() -> io::Result<Option<PathBuf>> {
    select_file(
        message::err_plugin_manifest_title(),
        Filter {
            label: message::err_plugin_manifest_filter(),
            patterns: &["manifest.yaml"],
        },
        None,
    )
    .map_err(|error| io::Error::other(padnorm_message::message::err_plugin_open_file(&error)))
}

fn profile_filter() -> Filter<'static> {
    Filter {
        label: message::profile_yaml_filter(),
        patterns: &["*.yaml", "*.yml"],
    }
}
