//! VIIPER USB/IP、设备状态和反馈回调错误。

use std::fmt;

#[derive(Debug)]
pub enum Error {
    UsbIpPort,
    UsbIpStart(String),
    BusCreate,
    FeedbackLock,
    XboxAttach,
    XboxFeedback,
    XboxSubmit,
    DualSenseAttach,
    DualSenseFeedback,
    DualSenseSubmit,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::UsbIpPort => "USB/IP 端口必须为 0 或至少 1024",
            Self::UsbIpStart(address) => {
                return write!(formatter, "启动 USB/IP 服务失败（{address}）");
            }
            Self::BusCreate => "创建 USB/IP 总线失败",
            Self::FeedbackLock => "读取设备反馈失败",
            Self::XboxAttach => "挂接虚拟 Xbox 360 失败",
            Self::XboxFeedback => "注册虚拟 Xbox 360 反馈失败",
            Self::XboxSubmit => "提交 Xbox 360 状态失败",
            Self::DualSenseAttach => "挂接虚拟 DualSense 失败",
            Self::DualSenseFeedback => "注册虚拟 DualSense 反馈失败",
            Self::DualSenseSubmit => "提交 DualSense 状态失败",
        })
    }
}

impl std::error::Error for Error {}
