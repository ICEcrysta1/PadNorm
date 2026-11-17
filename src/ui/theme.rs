//! 公共排版、分组配色及插件覆盖；统一维护运行时颜色与缓存版本。

use std::{
    io,
    sync::{
        RwLock,
        atomic::{AtomicU64, Ordering},
    },
};

use iced::{Color, Font};
use padnorm_plugin_api::{ControlId, ThemeColors};

// 字体、字号与行高，尺寸单位为界面逻辑像素。
pub(super) const FONT: Font = Font::with_name("Noto Sans SC");
pub(super) const TEXT_SIZE: f32 = 14.0;
pub(super) const TEXT_LINE_HEIGHT: f32 = 20.0;
pub(super) const CAPTION_SIZE: f32 = 12.0;
pub(super) const CAPTION_LINE_HEIGHT: f32 = 17.0;
// 公共控件尺寸，单位为界面逻辑像素。
pub(super) const CONTROL_HEIGHT: f32 = 40.0;
pub(super) const PANEL_RADIUS: f32 = 10.0;
pub(super) const SCROLLBAR_WIDTH: f32 = 4.0;

// 默认值、Lua 字段和运行时读取使用同一份字段表，避免新增配色时漏接调用入口。
macro_rules! palette {
    ($($(#[$doc:meta])* $name:ident = $value:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub(in crate::ui) struct Palette {
            $($name: Color,)*
        }

        const DEFAULT: Palette = Palette {
            $($name: iced::color!($value),)*
        };
        static COLORS: RwLock<Palette> = RwLock::new(DEFAULT);

        impl Default for Palette {
            fn default() -> Self { DEFAULT }
        }

        $($(#[$doc])*
        pub(in crate::ui) fn $name() -> Color {
            COLORS.read().expect(i18n!(err_theme_access)).$name
        })*

        impl Palette {
            fn from_plugin(colors: ThemeColors) -> io::Result<Self> {
                let mut palette = DEFAULT;
                $(if let Some(rgb) = colors.$name {
                    if rgb > 0xffffff {
                        return Err(io::Error::other(i18n!(err_theme_color, stringify!($name))));
                    }
                    palette.$name = Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
                })*
                Ok(palette)
            }
        }
    };
}

palette! {
    // 窗口、面板与分区。
    /// 窗口、工作区、输入框及下拉菜单的基础背景。
    background = 0x14151b;
    /// 侧栏面板、标签栏及部分按钮的背景。
    panel = 0x1a1b23;
    /// 面板外框及控件悬停时的描边。
    outline = 0x4b4f63;
    /// 分区拖拽线与滚动条滑块共用的颜色，可独立于面板描边调整。
    drag_handle = 0x4b4f63;

    // 文字与辅助说明。
    /// 常规说明文字、次要标签与普通图标。
    text = 0xa7aaba;
    /// 弱化的辅助文字、占位提示与补充信息。
    text_tertiary = 0x85899c;
    /// 正文、输入内容与普通按钮文字。
    text_primary = 0xd4d6e1;
    /// 标题与重点文字。
    text_bright = 0xeeeef5;

    // 公共控件。
    /// 普通按钮、映射目标卡片及配置控件的背景。
    control = 0x232530;
    /// 普通按钮、选项及开关等控件悬停时的背景。
    control_hover = 0x2d303e;
    /// 控件默认描边及滑条未填充部分。
    control_outline = 0x373b4c;

    // 映射图、手柄与光晕。
    /// 未选中的映射连接线；默认与控件描边同色，主题可独立覆盖。
    mapping_line = 0x373b4c;
    /// 手柄、键盘、鼠标及系统按钮提示 SVG 的白色与近白色部分，保留彩色部分。
    mapping_icon_foreground = 0xffffff;
    /// 主手柄 SVG 底图的轮廓、填充与符号，独立于标题文字。
    controller_foreground = 0xffffff;
    /// 主手柄基础外发光，独立于动态流光、开关和选中高亮。
    controller_glow = 0x626eab;
    /// 主手柄内发光，独立于基础外发光。
    controller_inner_glow = 0x626eab;
    /// 主手柄动态流光，独立于基础外发光。
    controller_flow = 0xb8a6f0;

    // 强调、选中状态与曲线。
    /// 强调按钮、选中项摘要及输入框文字选择区域的背景。
    accent_background = 0x292e48;
    /// 开关启用状态的背景。
    accent_emphasis = 0x626eab;
    /// 当前导航项及插件列表选中项的背景。
    navigation_background = 0x252a3e;
    /// 通用强调色，用于选中高亮、焦点描边、选中的映射连接线及滑条已填充部分。
    blue = 0x919bcc;
    /// 强调按钮、选中项及参数数值的文字。
    blue_text = 0xb4bde5;
    /// 响应曲线、活动状态提示及部分功能图标。
    curve = 0xa5abdb;
    /// 未激活的轴与曲线图标。
    axis = 0x777d95;

    // 操作结果与状态提示。
    /// 确认、保存等成功色按钮的背景。
    success = 0x287f53;
    /// 成功状态图标与描边，以及成功色按钮悬停时的背景。
    success_outline = 0x4bb77d;
    /// 安装、确认与保存等实心按钮的文字和图标。
    success_foreground = 0xffffff;
    /// 保存完成等成功提示文字与确认图标。
    success_text = 0x9adeb8;
    /// 警告、未保存状态、进行中的操作及曲线死区提示。
    warning = 0xe0ac4f;
    /// 错误提示、删除操作与危险状态图标。
    danger = 0xe4777f;
}

static REVISION: AtomicU64 = AtomicU64::new(0);

pub(in crate::ui) fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

pub(in crate::ui) fn apply(palette: Palette) {
    let mut colors = COLORS.write().expect(i18n!(err_theme_access));
    if *colors != palette {
        *colors = palette;
        REVISION.fetch_add(1, Ordering::Release);
    }
}

pub(in crate::ui) fn available(selection: Option<&ControlId>) -> bool {
    selection.is_none_or(|selection| {
        crate::plugins::registry().is_ok_and(|registry| registry.theme_plugin(selection).is_some())
    })
}

pub(in crate::ui) fn load(
    selection: Option<&ControlId>,
    language: crate::settings::Language,
) -> io::Result<Palette> {
    match selection {
        None => Ok(DEFAULT),
        Some(selection) => Palette::from_plugin(crate::plugins::runtime::load_theme(
            crate::plugins::registry()?.as_ref(),
            selection,
            language,
        )?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需要GPU的光晕主题回归"]
    fn gpu_glow_refreshes_theme_colors() {
        use iced::advanced::Layout;
        use iced::advanced::renderer::Headless;
        use iced::advanced::{Renderer as _, layout, renderer, widget::Tree};
        use iced::{Element, Rectangle, Renderer, Size, Theme, mouse};
        use std::os::windows::process::CommandExt;
        const ISOLATED: &str = "PADNORM_TEST_GPU_THEME";
        if std::env::var_os(ISOLATED).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "ui::theme::tests::gpu_glow_refreshes_theme_colors",
                    "--include-ignored",
                    "--nocapture",
                ])
                .env(ISOLATED, "1")
                .creation_flags(0x08000000)
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let geometry = crate::ui::controls::svg_geometry::SvgGeometry::from_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path d="M10 10H90V90H10Z" fill="none" stroke="black"/></svg>"#,
        ).unwrap();
        let runtime = <iced::executor::Default as iced::executor::Executor>::new().unwrap();
        let mut renderer = runtime
            .block_on(<Renderer as Headless>::new(
                FONT,
                TEXT_SIZE.into(),
                Some("wgpu"),
            ))
            .unwrap();
        let size = Size::new(184.0, 184.0);
        let bounds = Rectangle::with_size(size);
        for color in [
            iced::Color::from_rgb8(0x45, 0x67, 0x89),
            iced::Color::from_rgb8(0xa0, 0x50, 0x30),
        ] {
            apply(Palette {
                controller_glow: color,
                controller_flow: color,
                ..Palette::default()
            });
            let mut view: Element<'_, ()> = geometry.view(Size::new(100.0, 100.0), None);
            let mut tree = Tree::new(&view);
            let node =
                view.as_widget_mut()
                    .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
            renderer.reset(bounds);
            view.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dark,
                &renderer::Style {
                    text_color: iced::Color::WHITE,
                },
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &bounds,
            );
            let pixels = Headless::screenshot(
                &mut renderer,
                Size::new(184, 184),
                1.0,
                iced::Color::TRANSPARENT,
            );
            let channels = color.into_rgba8();
            assert!(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| (20..=100).contains(&pixel[3])
                        && pixel[..3]
                            .iter()
                            .zip(channels)
                            .all(|(actual, expected)| (*actual as f32
                                - expected as f32 * pixel[3] as f32 / 255.0)
                                .abs()
                                <= 3.0)),
                "GPU外发光必须随主题刷新颜色"
            );
        }
    }

    #[test]
    fn theme_changes_refresh_controller_textures_and_restore_default_colors() {
        use std::os::windows::process::CommandExt;
        const ISOLATED: &str = "PADNORM_TEST_THEME_COLORS";
        if std::env::var_os(ISOLATED).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "ui::theme::tests::theme_changes_refresh_controller_textures_and_restore_default_colors", "--nocapture"])
                .env(ISOLATED, "1").creation_flags(0x08000000).status().unwrap();
            assert!(status.success());
            return;
        }
        let geometry = crate::ui::controls::svg_geometry::SvgGeometry::from_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path id="button" d="M10 10H90V90H10Z"/></svg>"#,
        ).unwrap();
        let shape = geometry
            .shape(&["button".into()], None, None)
            .unwrap()
            .unwrap();
        let original = geometry.image(100.0, None);
        let original_highlight = shape.handle(1.0);
        let dpad_icon = || {
            crate::ui::pages::button_mapping::selection::button_icon(
                crate::mapping::dualsense::Button::DpadUp.into(),
            )
        };
        let original_icon = dpad_icon();
        let root = std::env::temp_dir().join(format!("padnorm-theme-ui-{}", std::process::id()));
        let directory = root.join("offline/colors");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join("manifest.yaml"),
            r#"
id: colors
guid: 4d6a812c-2fc9-48e5-9084-7288db269218
name: {en: Colors}
files: [main.lua]
themes: [{id: sample, name: {en: Sample}}]
"#,
        )
        .unwrap();
        std::fs::write(
            directory.join("main.lua"),
            "return {theme=function() return {text_bright=0xabcdef, control_outline=0x010203, mapping_line=0x789abc, mapping_icon_foreground=0x234567, controller_foreground=0x345678, controller_glow=0x456789, controller_inner_glow=0x789abc, controller_flow=0x9876ba, blue=0x123456, success_foreground=0x0a0c10} end}",
        )
        .unwrap();
        let registry = crate::plugins::Registry::load(&root).unwrap();
        let (manifest, declared) = registry.themes().next().unwrap();
        let selection = ControlId {
            plugin: manifest.guid.clone(),
            id: declared.id.clone(),
        };
        crate::plugins::publish(registry).unwrap();
        let palette = load(Some(&selection), crate::settings::Language::En).unwrap();
        assert_eq!(palette.background, DEFAULT.background);
        let previous_revision = revision();
        apply(palette);
        assert!(revision() > previous_revision);
        assert_eq!(text_bright().into_rgba8(), [0xab, 0xcd, 0xef, 255]);
        assert_eq!(control_outline().into_rgba8(), [0x01, 0x02, 0x03, 255]);
        assert_eq!(mapping_line().into_rgba8(), [0x78, 0x9a, 0xbc, 255]);
        assert_eq!(controller_glow().into_rgba8(), [0x45, 0x67, 0x89, 255]);
        assert_eq!(
            controller_inner_glow().into_rgba8(),
            [0x78, 0x9a, 0xbc, 255]
        );
        assert_eq!(controller_flow().into_rgba8(), [0x98, 0x76, 0xba, 255]);
        assert_eq!(blue().into_rgba8(), [0x12, 0x34, 0x56, 255]);
        assert_eq!(success_foreground().into_rgba8(), [0x0a, 0x0c, 0x10, 255]);
        let changed = geometry.image(100.0, None);
        assert_ne!(original.id(), changed.id());
        let changed_highlight = shape.handle(1.0);
        assert_ne!(original_highlight.id(), changed_highlight.id());
        let inner_geometry = crate::ui::controls::svg_geometry::SvgGeometry::from_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path id="button" d="M10 10H90V90H10Z" fill="none" stroke="black"/></svg>"#,
        ).unwrap();
        let inner_shape = inner_geometry
            .shape(&["button".into()], None, None)
            .unwrap()
            .unwrap();
        let inner = inner_geometry.image(100.0, Some(&inner_shape));
        let iced::advanced::image::Handle::Rgba { width, pixels, .. } = &inner else {
            panic!("预期 RGBA 纹理");
        };
        let scale = 100.0 / inner_geometry.bounds.width;
        let padding = crate::ui::controls::svg_geometry::IMAGE_PADDING;
        let x = ((padding + (14.0 - inner_geometry.bounds.x) * scale) * 2.0) as usize;
        let y = ((padding + (50.0 - inner_geometry.bounds.y) * scale) * 2.0) as usize;
        let pixel = &pixels[(y * *width as usize + x) * 4..][..4];
        assert!(pixel[3] > 0, "内发光必须可见");
        assert!((pixel[0] as i16 - 0x78).abs() <= 3);
        assert!((pixel[1] as i16 - 0x9a).abs() <= 3);
        assert!((pixel[2] as i16 - 0xbc).abs() <= 3);
        assert_eq!(changed.id(), geometry.image(100.0, None).id());
        let iced::advanced::image::Handle::Rgba { pixels, .. } = &changed else {
            panic!("预期 RGBA 纹理");
        };
        assert!(pixels.as_chunks::<4>().0.contains(&[0x34, 0x56, 0x78, 255]));
        let changed_icon = dpad_icon();
        assert_ne!(original_icon.id(), changed_icon.id());
        let iced::advanced::svg::Data::Bytes(bytes) = changed_icon.data() else {
            panic!("按钮图标必须来自内存");
        };
        let tree = resvg::usvg::Tree::from_data(bytes, &Default::default()).unwrap();
        let mut pixmap = resvg::tiny_skia::Pixmap::new(64, 64).unwrap();
        resvg::render(&tree, Default::default(), &mut pixmap.as_mut());
        for color in [[0x23, 0x45, 0x67, 255], [0xe7, 0x32, 0x46, 255]] {
            assert!(pixmap.data().as_chunks::<4>().0.contains(&color));
        }
        let mut page = crate::ui::pages::setting::Page::new(
            root.join("settings.yaml"),
            Default::default(),
            true,
            Some(selection.clone()),
        );
        drop(page.load_theme());
        let mut disabled = (*crate::plugins::registry().unwrap()).clone();
        disabled.preferences.insert(
            selection.plugin.clone(),
            crate::plugins::manager::Preference {
                enabled: false,
                last_used: 0,
            },
        );
        crate::plugins::publish(disabled).unwrap();
        assert!(!available(Some(&selection)));
        drop(page.load_theme());
        assert_eq!(text_bright(), DEFAULT.text_bright);
        assert_eq!(success_foreground(), Color::WHITE);
        assert_eq!(controller_foreground(), DEFAULT.controller_foreground);
        assert_eq!(controller_glow(), DEFAULT.controller_glow);
        assert_eq!(
            controller_inner_glow().into_rgba8(),
            [0x62, 0x6e, 0xab, 255]
        );
        assert_eq!(controller_flow(), DEFAULT.controller_flow);
        assert_eq!(mapping_line(), DEFAULT.mapping_line);
        assert_eq!(DEFAULT.mapping_line, DEFAULT.control_outline);
        assert_eq!(mapping_icon_foreground(), Color::WHITE);
        let restored_icon = dpad_icon();
        assert_ne!(restored_icon.id(), changed_icon.id());
        let iced::advanced::svg::Data::Bytes(bytes) = restored_icon.data() else {
            panic!("按钮图标必须来自内存");
        };
        assert!(std::str::from_utf8(bytes).unwrap().contains("#ffffff"));
        // 旧请求及停用前已算完的配色都不能再次覆盖默认主题。
        for request in [1, 2] {
            drop(page.update(crate::ui::pages::setting::Message::ThemeLoaded(
                request,
                Ok((Some(selection.clone()), Box::new(palette))),
            )));
            assert_eq!(blue(), DEFAULT.blue);
        }
        let border_only = Palette::from_plugin(ThemeColors {
            control_outline: Some(0x010203),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(border_only.mapping_line, DEFAULT.mapping_line);
        let line_only = Palette::from_plugin(ThemeColors {
            mapping_line: Some(0x789abc),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(line_only.mapping_line.into_rgba8(), [0x78, 0x9a, 0xbc, 255]);
        assert_eq!(line_only.control_outline, DEFAULT.control_outline);
        assert_eq!(line_only.blue, DEFAULT.blue);
        assert!(
            Palette::from_plugin(ThemeColors {
                mapping_line: Some(0x1000000),
                ..Default::default()
            })
            .is_err()
        );
        let outer_only = Palette::from_plugin(ThemeColors {
            controller_glow: Some(0x123456),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            outer_only.controller_glow.into_rgba8(),
            [0x12, 0x34, 0x56, 255]
        );
        assert_eq!(
            outer_only.controller_inner_glow,
            DEFAULT.controller_inner_glow
        );
        let inner_only = Palette::from_plugin(ThemeColors {
            controller_inner_glow: Some(0xabcdef),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            inner_only.controller_inner_glow.into_rgba8(),
            [0xab, 0xcd, 0xef, 255]
        );
        assert_eq!(inner_only.controller_glow, DEFAULT.controller_glow);
        assert!(
            Palette::from_plugin(ThemeColors {
                controller_inner_glow: Some(0x1000000),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            Palette::from_plugin(ThemeColors {
                danger: Some(0x1000000),
                ..Default::default()
            })
            .is_err()
        );
        apply(DEFAULT);
        let restored = geometry.image(100.0, None);
        let (
            iced::advanced::image::Handle::Rgba {
                pixels: original, ..
            },
            iced::advanced::image::Handle::Rgba {
                pixels: restored, ..
            },
        ) = (original, restored)
        else {
            panic!("预期 RGBA 纹理");
        };
        assert_eq!(original, restored);
        crate::plugins::publish(crate::plugins::Registry::default()).unwrap();
        assert!(load(Some(&selection), crate::settings::Language::En).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
