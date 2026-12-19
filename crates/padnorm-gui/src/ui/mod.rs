//! 界面模块与应用窗口入口。

padnorm_platform::desktop! {
    {
        mod app;
        mod messages;
        mod pages;
        mod titlebar;
        mod window;
        mod workspace;

        #[cfg(test)]
        #[path = "../../tests/src/ui/mod_test.rs"]
        mod test_helpers;

        pub use app::launch;
    } else {
        pub fn launch() -> std::process::ExitCode {
            let language = padnorm_core::settings::system_language();
            let text = padnorm_message::message::err_desktop_backend_unavailable();
            padnorm_platform::notification::diagnostic(padnorm_i18n::render_in(language, &text));
            std::process::ExitCode::FAILURE
        }
    }
}
