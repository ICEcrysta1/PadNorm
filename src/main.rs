//! 应用程序入口。

#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> std::io::Result<()> {
    padnorm::app::run()
}
