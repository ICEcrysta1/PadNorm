//! 窗口、任务、订阅和应用运行入口。

pub use iced::Subscription;
pub use iced::Task;
#[cfg(any(test, feature = "test-support"))]
pub use iced::advanced::subscription::into_recipes;
pub use iced::application;
pub use iced::event;
#[cfg(any(test, feature = "test-support"))]
pub use iced::executor;
pub use iced::exit;
pub use iced::futures;
pub use iced::stream;
pub use iced::time;
pub use iced::window;
