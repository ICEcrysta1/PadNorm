//! 应用程序入口。

fn main() -> std::process::ExitCode {
    #[cfg(padnorm_desktop)]
    {
        padnorm::ui::launch()
    }
    #[cfg(not(padnorm_desktop))]
    {
        let language = padnorm::settings::system_language();
        let text = padnorm_message::message::err_desktop_backend_unavailable();
        padnorm_platform::notification::diagnostic(padnorm_i18n::render_in(language, &text));
        std::process::ExitCode::FAILURE
    }
}
