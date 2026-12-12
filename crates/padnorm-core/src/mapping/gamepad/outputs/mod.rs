//! 连接虚拟输出与宿主会话。

#[cfg(padnorm_desktop)]
mod viiper;

#[cfg(padnorm_desktop)]
pub(super) use viiper::device_error;
#[cfg(padnorm_desktop)]
pub(super) use viiper::open;

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/outputs/mod_test.rs"]
pub(crate) mod tests;
