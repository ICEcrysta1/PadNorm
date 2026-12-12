//! VIIPER USB/IP、设备状态和反馈回调错误。

use std::fmt;

use padnorm_gamepad::models::OutputKind;

#[derive(Debug)]
pub enum Error {
    UsbIpPort,
    UsbIpStart(String),
    BusCreate,
    FeedbackLock,
    Attach(OutputKind),
    Feedback(OutputKind),
    Submit(OutputKind),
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
            Self::Attach(kind) => return write!(formatter, "挂接虚拟 {} 失败", kind.name()),
            Self::Feedback(kind) => return write!(formatter, "注册虚拟 {} 反馈失败", kind.name()),
            Self::Submit(kind) => return write!(formatter, "提交虚拟 {} 状态失败", kind.name()),
        })
    }
}

impl std::error::Error for Error {}
