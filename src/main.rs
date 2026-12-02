//! 应用程序入口。

fn main() -> std::process::ExitCode {
    match padnorm::app::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            padnorm::app::report_error(&error);
            std::process::ExitCode::FAILURE
        }
    }
}
