//! 窗口外观与设计稿共用的颜色。

use iced::{Color, Font};

pub(super) const FONT: Font = Font::with_name("Noto Sans SC");
pub(super) const TEXT_SIZE: f32 = 14.0;
pub(super) const TEXT_LINE_HEIGHT: f32 = 20.0;
pub(super) const CAPTION_SIZE: f32 = 12.0;
pub(super) const CAPTION_LINE_HEIGHT: f32 = 17.0;
pub(super) const CONTROL_HEIGHT: f32 = 40.0;
pub(super) const PANEL_RADIUS: f32 = 10.0;
pub(super) const SCROLLBAR_WIDTH: f32 = 4.0;

/// 窗口、工作区、输入框及下拉菜单的基础背景。
pub(super) const BACKGROUND: Color = iced::color!(0x111718);
/// 侧栏面板、标签栏及部分按钮的背景。
pub(super) const PANEL: Color = iced::color!(0x171f21);
/// 面板外框及控件悬停时的描边。
pub(super) const OUTLINE: Color = iced::color!(0x50646a);
/// 分区拖拽线与滚动条滑块共用的颜色，可独立于面板描边调整。
pub(super) const DRAG_HANDLE: Color = iced::color!(0x50646a);
/// 常规说明文字、次要标签与普通图标。
pub(super) const TEXT: Color = iced::color!(0xa6b8bc);
/// 弱化的辅助文字、占位提示与补充信息。
pub(super) const TEXT_TERTIARY: Color = iced::color!(0x82989e);
/// 普通按钮、映射目标卡片及配置控件的背景。
pub(super) const CONTROL: Color = iced::color!(0x202b2e);
/// 普通按钮、选项及开关等控件悬停时的背景。
pub(super) const CONTROL_HOVER: Color = iced::color!(0x2b393d);
/// 控件默认描边、未选中的映射引线及滑条未填充部分。
pub(super) const CONTROL_OUTLINE: Color = iced::color!(0x36494e);
/// 正文、输入内容与普通按钮文字。
pub(super) const TEXT_PRIMARY: Color = iced::color!(0xd2dfe2);
/// 标题、重点文字与手柄底图的轮廓和符号。
pub(super) const TEXT_BRIGHT: Color = iced::color!(0xedf5f4);
/// 强调按钮、选中项摘要及输入框文字选择区域的背景。
pub(super) const ACCENT_BACKGROUND: Color = iced::color!(0x173b37);
/// 开关启用状态的背景。
pub(super) const ACCENT_EMPHASIS: Color = iced::color!(0x2b9e8c);
/// 当前导航项及插件列表选中项的背景。
pub(super) const NAVIGATION_BACKGROUND: Color = iced::color!(0x1d3431);
/// 通用强调色，用于选中高亮、焦点描边、映射引线及滑条已填充部分。
pub(super) const BLUE: Color = iced::color!(0x5bd4ba);
/// 强调按钮、选中项及参数数值的文字。
pub(super) const BLUE_TEXT: Color = iced::color!(0x92e6d3);
/// 响应曲线、活动状态提示及部分功能图标。
pub(super) const CURVE: Color = iced::color!(0x6fdcc4);
/// 未激活的轴与曲线图标。
pub(super) const AXIS: Color = iced::color!(0x738c92);
/// 确认、保存等成功色按钮的背景。
pub(super) const SUCCESS: Color = iced::color!(0x37845c);
/// 成功状态图标与描边，以及成功色按钮悬停时的背景。
pub(super) const SUCCESS_OUTLINE: Color = iced::color!(0x7cc98b);
/// 保存完成等成功提示文字与确认图标。
pub(super) const SUCCESS_TEXT: Color = iced::color!(0xb4e5bc);
/// 警告、未保存状态、进行中的操作及曲线死区提示。
pub(super) const WARNING: Color = iced::color!(0xe8bc72);
/// 错误提示、删除操作与危险状态图标。
pub(super) const DANGER: Color = iced::color!(0xe98585);
