//! 未提供桌面后端时向用户报告启动失败。

pub fn launch() -> std::process::ExitCode {
    let language = padnorm_core::settings::system_language();
    let text = padnorm_message::message::err_desktop_backend_unavailable();
    padnorm_platform::notification::diagnostic(padnorm_i18n::render_in(language, &text));
    std::process::ExitCode::FAILURE
}
