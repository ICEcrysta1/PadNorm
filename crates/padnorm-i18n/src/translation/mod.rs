//! 文案生成、结构化消息渲染与显示格式。

#[expect(
    clippy::disallowed_macros,
    reason = "统一文案函数在此生成并检查各语言的格式参数"
)]
#[macro_use]
pub mod message;
pub mod display;
pub(super) mod render;
