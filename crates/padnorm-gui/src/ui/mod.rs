//! 界面模块与应用窗口入口。

mod app;

padnorm_platform::desktop! {
    {
        mod messages;
        mod pages;
        mod titlebar;
        mod window;
        mod workspace;

        #[cfg(test)]
        #[path = "../../tests/src/ui/mod_test.rs"]
        mod test_helpers;
    }
}

pub use app::launch;
