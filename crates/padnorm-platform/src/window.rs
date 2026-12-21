//! 窗口操作和需要由应用绘制的标题栏按钮。尺寸单位为逻辑像素。

use std::time::Duration;

pub use crate::backend::window::*;

pub struct CaptionButtons {
    pub font: &'static str,
    pub icon_size: f32,
    pub width: f32,
    pub inactive_alpha: f32,
    pub fade: Duration,
    pub controls: [CaptionButton; 3],
}

pub struct CaptionButton {
    pub action: CaptionAction,
    pub glyph: &'static str,
    pub highlight: Option<[u8; 3]>,
    pub hover_alpha: f32,
    pub pressed_alpha: f32,
}

pub enum CaptionAction {
    Minimize,
    Maximize { restore: &'static str },
    Close,
}

impl CaptionAction {
    /// 由系统捕获鼠标时，界面仍需呈现按下反馈。
    pub fn is_pressed(&self) -> bool {
        #[cfg(target_os = "windows")]
        return matches!(self, Self::Maximize { .. }) && maximize_pressed();
        #[cfg(target_os = "linux")]
        false
    }
}

#[cfg(target_os = "windows")]
pub fn caption_buttons(installed: impl Fn(&str) -> Option<&'static str>) -> Option<CaptionButtons> {
    // 系统图标字体的 ChromeMinimize、ChromeMaximize、ChromeRestore 和 ChromeClose。
    let (font, close_hover) = match installed("Segoe Fluent Icons") {
        Some(fluent) => (fluent, [0xc4, 0x2b, 0x1c]),
        None => ("Segoe MDL2 Assets", [0xe8, 0x11, 0x23]),
    };
    let regular = |action, glyph| CaptionButton {
        action,
        glyph,
        highlight: None,
        hover_alpha: 0.10,
        pressed_alpha: 0.20,
    };
    Some(CaptionButtons {
        font,
        icon_size: 10.0,
        width: 46.0,
        inactive_alpha: 0.50,
        fade: Duration::from_millis(100),
        controls: [
            regular(CaptionAction::Minimize, "\u{e921}"),
            regular(
                CaptionAction::Maximize {
                    restore: "\u{e923}",
                },
                "\u{e922}",
            ),
            CaptionButton {
                action: CaptionAction::Close,
                glyph: "\u{e8bb}",
                highlight: Some(close_hover),
                hover_alpha: 1.0,
                pressed_alpha: 0.60,
            },
        ],
    })
}

#[cfg(target_os = "linux")]
pub fn caption_buttons(_: impl Fn(&str) -> Option<&'static str>) -> Option<CaptionButtons> {
    // 桌面环境负责原生装饰和窗口操作。
    None
}
