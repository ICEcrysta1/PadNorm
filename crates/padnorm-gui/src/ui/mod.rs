//! 界面模块与应用窗口入口。

padnorm_platform::desktop! {
    {
        mod configuration;
        mod dialog;
        mod display;
        mod messages;
        mod pages;
        mod task;
        mod theme;
        mod titlebar;
        mod window;

        #[cfg(test)]
        #[path = "../../tests/src/ui/mod_test.rs"]
        mod test_helpers;

        #[cfg(test)]
        pub(crate) use display::Display;
        pub use display::launch;
    } else {
        pub fn launch() -> std::process::ExitCode {
            let language = padnorm_core::settings::system_language();
            let text = padnorm_message::message::err_desktop_backend_unavailable();
            padnorm_platform::notification::diagnostic(padnorm_i18n::render_in(language, &text));
            std::process::ExitCode::FAILURE
        }
    }
}
