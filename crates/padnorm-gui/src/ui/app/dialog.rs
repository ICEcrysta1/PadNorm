//! 映射配置与插件清单的文件选择对话框。

use std::io;
use std::path::PathBuf;

use padnorm_i18n::message;
use padnorm_platform::dialogs::Filter;
use padnorm_platform::dialogs::select_file;

/// 选择待导入的 YAML 映射文件。
pub(crate) fn import_profile() -> io::Result<Option<PathBuf>> {
    import_file(message::profile_import_title(), profile_filter())
}

/// 选择待安装的本地插件清单。
pub(crate) fn choose_manifest() -> io::Result<Option<PathBuf>> {
    import_file(
        message::err_plugin_select_manifest(),
        Filter {
            label: "manifest.yaml",
            patterns: &["manifest.yaml"],
        },
    )
}

fn import_file(title: &str, filter: Filter<'_>) -> io::Result<Option<PathBuf>> {
    select_file(title, filter, None)
        .map_err(|error| io::Error::other(padnorm_message::message::import_dialog_error(&error)))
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

fn profile_filter() -> Filter<'static> {
    Filter {
        label: message::profile_yaml_filter(),
        patterns: &["*.yaml", "*.yml"],
    }
}
