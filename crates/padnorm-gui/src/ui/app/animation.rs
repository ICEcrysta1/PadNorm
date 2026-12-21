//! 订阅窗口后台状态，向 SVG 动画提供暂停与缩放状态。

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use iced_controls::runtime::Subscription;
use iced_controls::runtime::futures::SinkExt;

// 后台态（最小化或前台全屏）由轮询更新，流光据此停表；并排可见失焦不算后台。
// 奇偶即后台态（偶前台/奇后台），数值本身是翻转代数；标志与代数同在一个原子量，
// 绘制线程一次读取即得一致快照，不会撞上「标志已翻转、代数尚未递增」的中间态。
static BACKGROUND: AtomicU64 = AtomicU64::new(0);

/// 移动窗口与进入后台共用暂停计时，缩放时继续绘制。
pub(in crate::ui) fn svg_animation_status() -> iced_controls::graphics::AnimationStatus {
    let background = BACKGROUND.load(Ordering::Relaxed);
    let (movement, moving) = padnorm_platform::window::move_state();
    // 任一来源的切换都要留下记录，即使暂停和恢复之间没有重绘。
    iced_controls::graphics::AnimationStatus {
        background: (
            background.wrapping_add(movement),
            background & 1 == 1 || moving,
        ),
        resizing: padnorm_platform::window::resize_state(),
    }
}

fn set_background(paused: bool) {
    // 单写者（轮询）；仅实际翻转时递增，奇偶随之切到目标态。
    let current = BACKGROUND.load(Ordering::Relaxed) & 1 == 1;
    if current != paused {
        BACKGROUND.fetch_add(1, Ordering::Relaxed);
    }
}

/// 轮询后台态，仅在翻转时发消息触发重绘。
pub(in crate::ui) fn background_subscription() -> Subscription<()> {
    Subscription::run(|| {
        iced_controls::runtime::stream::channel(1, async move |mut output| {
            // 窗口最小化或系统报告前台忙碌时暂停动画，仅失焦时继续渲染。
            let background = || {
                padnorm_platform::window::minimized().is_some_and(|minimized| {
                    minimized || padnorm_platform::window::foreground_busy()
                })
            };
            let mut paused = background();
            set_background(paused);
            loop {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let current = background();
                if current != paused {
                    paused = current;
                    set_background(current);
                    let _ = output.send(()).await;
                }
            }
        })
    })
}
