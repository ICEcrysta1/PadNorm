//! 将前端收到的通知及致命错误渲染为 Windows 弹窗。

use padnorm_message::Text;
use padnorm_message::message;
use padnorm_platform::notification;

use crate::integrations::output::Level;
use crate::integrations::output::Notification;
use crate::integrations::presentation::notice_line;

pub(super) fn show_batch(batch: &[Notification]) {
    let language = padnorm_i18n::language();
    let body: String = batch
        .iter()
        .map(|notice| notice_line(language, notice))
        .collect();
    let title = message::message_title();
    let level = batch
        .iter()
        .map(|notice| notice.level)
        .max()
        .unwrap_or(Level::Info);
    show(
        body.trim_end(),
        &padnorm_i18n::render_in(language, &title),
        level,
    );
}

pub(in crate::ui) fn show_failure(text: &Text) {
    let language = padnorm_i18n::language();
    let text = message::app_error(text);
    let title = message::app_error_title();
    show(
        &padnorm_i18n::render_in(language, &text),
        &padnorm_i18n::render_in(language, &title),
        Level::Error,
    );
}

fn show(body: &str, title: &str, level: Level) {
    if cfg!(test) {
        return;
    }
    let level = match level {
        Level::Info => notification::Level::Info,
        Level::Warning => notification::Level::Warning,
        Level::Error => notification::Level::Error,
    };
    notification::show(body, title, level);
}
