//! 文件选择对话框与外部网页打开入口。

use std::io;
use std::path::PathBuf;

use iced_controls::runtime::Task;
use padnorm_core::files::background::Background;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Output;
use padnorm_i18n::message;
use padnorm_platform::dialogs::Filter;
use padnorm_platform::dialogs::select_file;
use padnorm_plugin_api::Manifest;

/// 只在用户点击时交给系统浏览器，插件正文不能启动文件或自定义协议。
pub(in crate::ui) fn open_link<M: Send + 'static>(url: String, output: Output) -> Task<M> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Task::none();
    }
    super::task::background_task(
        Background::Detached,
        move || padnorm_platform::dialogs::open_url(&url),
        move |result| {
            if let Err(error) = result {
                output.error(Category::App, error);
            }
        },
    )
    .discard()
}

/// 选择待导入的 YAML 映射文件。
pub(crate) fn import_profile() -> io::Result<Option<PathBuf>> {
    import_file(message::profile_import_title(), profile_filter())
}

/// 选择待安装的本地插件清单。
pub(crate) fn choose_manifest() -> io::Result<Option<PathBuf>> {
    import_file(
        message::err_plugin_select_manifest(),
        Filter {
            label: Manifest::FILE_NAME,
            patterns: &[Manifest::FILE_NAME],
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
