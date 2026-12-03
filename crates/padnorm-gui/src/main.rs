//! 应用程序入口。

#![windows_subsystem = "windows"]

fn main() -> std::process::ExitCode {
    padnorm_gui::launch()
}
