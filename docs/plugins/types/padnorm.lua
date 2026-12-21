---@meta

---@alias PadNorm.Language "de" | "en" | "fr" | "ja" | "ko" | "zh-hans" | "zh-hant"
---@alias PadNorm.ResetReason "session" | "binding_source_changed"
---@alias PadNorm.LocalizedText table<string, string>

--- 普通按钮和触摸板动作使用 button，扳机使用 axis。未选择时读取配置项得到 nil。
---@alias PadNorm.ConfigValue boolean | number | { button: string } | { axis: "left_trigger" | "right_trigger" }
---@alias PadNorm.Config table<string, PadNorm.ConfigValue?>

---@class PadNorm.ControlDeclaration
---@field id string
---@field name PadNorm.LocalizedText
---@field icon? string 相对插件目录的 PNG 路径。

---@class PadNorm.ThemeDeclaration
---@field id string
---@field name PadNorm.LocalizedText

---@class PadNorm.Manifest
---@field id string
---@field guid string
---@field name PadNorm.LocalizedText
---@field default_language? string
---@field version? string
---@field author? string
---@field license? string
---@field description? PadNorm.LocalizedText
---@field readme? PadNorm.LocalizedText 各语言的 Markdown 文件路径，相对于插件目录。
---@field files? string[]
---@field logo? string
---@field config_file? string 配置声明文件相对插件目录的路径。
---@field buttons PadNorm.ControlDeclaration[]
---@field sticks PadNorm.ControlDeclaration[]
---@field triggers PadNorm.ControlDeclaration[]
---@field themes? PadNorm.ThemeDeclaration[]

---@class PadNorm.Host
---@field config PadNorm.Config 全局配置的生效值。
---@field language PadNorm.Language
---@field directory string 插件目录。
---@field spawn fun(task: fun()) 启动后台任务，复位或停止时取消。
---@field sleep fun(ms: integer) 异步等待，供异步回调和后台任务使用。
---@field error fun(message: string) 抛出错误。

---@class PadNorm.InputHost: PadNorm.Host
---@field warn fun(message: string) 提交警告并继续执行。
---@field request_update fun() 用最近的输入重跑 process。
---@field curves table<string, (fun(strength: number): number)?> 按已声明的轴 ID 索引，使用当前输入帧的曲线求值。

---@class PadNorm.ThemeHost: PadNorm.Host
---@field request_theme_update fun() 通知宿主在当前主题会话中重新调用 theme，连续通知可合并。

---@class PadNorm.ButtonState
---@field pressed boolean
---@field value integer 行程，范围 0..255。

---@class PadNorm.StickInput
---@field position number[] 两项，X 向右，Y 向上。每轴范围 -1..1。

---@class PadNorm.RawButtons
---@field south? PadNorm.ButtonState
---@field east? PadNorm.ButtonState
---@field west? PadNorm.ButtonState
---@field north? PadNorm.ButtonState
---@field dpad_up? PadNorm.ButtonState
---@field dpad_right? PadNorm.ButtonState
---@field dpad_down? PadNorm.ButtonState
---@field dpad_left? PadNorm.ButtonState
---@field left_shoulder? PadNorm.ButtonState
---@field right_shoulder? PadNorm.ButtonState
---@field left_stick? PadNorm.ButtonState
---@field right_stick? PadNorm.ButtonState
---@field back? PadNorm.ButtonState
---@field start? PadNorm.ButtonState
---@field guide? PadNorm.ButtonState
---@field misc1? PadNorm.ButtonState
---@field misc2? PadNorm.ButtonState
---@field misc3? PadNorm.ButtonState
---@field misc4? PadNorm.ButtonState
---@field misc5? PadNorm.ButtonState
---@field misc6? PadNorm.ButtonState
---@field touchpad? PadNorm.ButtonState
---@field left_paddle1? PadNorm.ButtonState
---@field right_paddle1? PadNorm.ButtonState
---@field left_paddle2? PadNorm.ButtonState
---@field right_paddle2? PadNorm.ButtonState
---@field touchpad_first_whole_touch? PadNorm.ButtonState
---@field touchpad_first_whole_press? PadNorm.ButtonState
---@field touchpad_first_left_touch? PadNorm.ButtonState
---@field touchpad_first_left_press? PadNorm.ButtonState
---@field touchpad_first_right_touch? PadNorm.ButtonState
---@field touchpad_first_right_press? PadNorm.ButtonState
---@field touchpad_second_whole_touch? PadNorm.ButtonState
---@field touchpad_second_whole_press? PadNorm.ButtonState
---@field touchpad_second_left_touch? PadNorm.ButtonState
---@field touchpad_second_left_press? PadNorm.ButtonState
---@field touchpad_second_right_touch? PadNorm.ButtonState
---@field touchpad_second_right_press? PadNorm.ButtonState

---@class PadNorm.RawStick: PadNorm.StickInput
---@field kind "stick"

---@class PadNorm.RawTrigger: PadNorm.ButtonState
---@field kind "trigger"

---@class PadNorm.RawAxes
---@field left_stick? PadNorm.RawStick
---@field right_stick? PadNorm.RawStick
---@field left_trigger? PadNorm.RawTrigger
---@field right_trigger? PadNorm.RawTrigger

---@class PadNorm.RawInputSnapshot
---@field buttons PadNorm.RawButtons
---@field axes PadNorm.RawAxes
---@field touchpads table<integer, PadNorm.TouchpadState?> 物理板从 1 开始，不支持的索引为 nil。
---@field gyro? number[] 三轴角速度，单位 rad/s。
---@field accel? number[] 三轴加速度，单位 m/s²。

---@class PadNorm.InputControls
---@field buttons table<string, PadNorm.ButtonState?>
---@field sticks table<string, PadNorm.StickInput?>
---@field triggers table<string, PadNorm.ButtonState?>

---@class PadNorm.ActiveBinding
---@field source string 当前采用的映射来源。
---@field config PadNorm.Config 当前绑定的局部配置。

---@class PadNorm.TouchpadState
---@field fingers integer 原生手指槽位数量。
---@field pressed? boolean 当前按压状态，不支持按压时为 nil。
---@field contacts table<integer, PadNorm.TouchpadContact?> 按原生槽位 1..fingers 索引，空槽为 nil。

---@class PadNorm.TouchpadContact
---@field id integer 在一次接触期间不变。
---@field pressure number SDL 报告值，部分设备只报告接触。
---@field x number 整板归一化坐标，向右为正，范围 0..1。
---@field y number 整板归一化坐标，向下为正，范围 0..1。

---@class PadNorm.InputFrame
---@field raw PadNorm.RawInputSnapshot 曲线处理前的实体输入。
---@field controls PadNorm.InputControls 当前映射层的逻辑控件状态。
---@field bindings table<string, PadNorm.ActiveBinding?> 按控件 ID 索引，仅包含当前生效的局部绑定。

---@class PadNorm.StickContribution
---@field position? number[] 两项，默认 {0, 0}。
---@field mix? "add" | "replace" 默认 add。

---@class PadNorm.TriggerContribution
---@field delta? number 行程增量，可为负数，默认 0。
---@field value? integer 叠加前的最小行程，范围 0..255，默认 0。
---@field pressed? boolean 独立按下贡献，默认 false。

--- 一帧完整的输出。省略的控件撤销该项贡献。
---@class PadNorm.OutputFrame
---@field buttons? table<string, PadNorm.ButtonState>
---@field sticks? table<string, PadNorm.StickContribution>
---@field triggers? table<string, PadNorm.TriggerContribution>

--- 主题圆角，单位为逻辑像素。各项可省略，沿用宿主默认值。
---@class PadNorm.ThemeRadii
---@field control? number 控件和面板外框，默认 12。
---@field segment? number 分段控件内的选项，默认 12。

---@alias PadNorm.Easing "linear" | "ease_in_out" | "ease_out_cubic"

--- 时长和周期均为非负整数毫秒。时长为 0 时立即完成，周期为 0 时停用对应动画。
---@class PadNorm.ThemeMotion
---@field theme_duration_ms? integer 切换主题时的全窗扩散。
---@field theme_easing? PadNorm.Easing
---@field collapse_duration_ms? integer 分组箭头旋转与内容展开、收起共用同一进度，0 时立即切换。
---@field collapse_easing? PadNorm.Easing
---@field toggle_duration_ms? integer 开关切换。
---@field toggle_easing? PadNorm.Easing
---@field popup_duration_ms? integer 操作菜单和下拉列表展开与收起。
---@field popup_easing? PadNorm.Easing
---@field reorder_duration_ms? integer 配置列表和曲线控制点换位。
---@field reorder_easing? PadNorm.Easing
---@field controller_flow_period_ms? integer 手柄流光一圈。
---@field controller_breath_period_ms? integer 手柄呼吸一次。

--- 颜色格式为 0xRRGGBB。每次返回完整覆盖表，省略项恢复宿主默认值。
---@class PadNorm.ThemeAppearance
---@field background? integer 窗口、工作区、输入框和菜单背景。
---@field panel? integer 侧栏和内容面板背景。
---@field outline? integer 面板外框、聚焦描边、分栏拖动线和滚动条滑块。
---@field outline_secondary? integer 控件默认描边、分隔线和滑条未填充部分。
---@field foreground? integer 主要文字和高亮图标。
---@field foreground_secondary? integer 辅助文字、占位提示、未选中项的文字和图标。
---@field control? integer 选中项背景，以及图标按钮和下拉框的悬浮背景。
---@field control_hover? integer 导航、折叠分组、列表项和可选择按钮的悬浮背景。
---@field accent? integer 开启时的开关轨道、滑条填充、响应曲线和选中的映射连接线。
---@field active_thumb? integer 开关打开且可操作时的滑块颜色，独立于文字颜色。
---@field axis_inactive? integer 手柄图中不可用的轴图标。
---@field success? integer 可用的成功色按钮背景和高电量填充。
---@field success_inactive? integer 成功色按钮的未激活背景。
---@field success_icon? integer 成功状态图标的描边。
---@field success_text? integer 成功状态文字、电量与性能读数。
---@field danger? integer 危险操作按钮高亮描边、低电量填充和待删除曲线点。
---@field danger_inactive? integer 危险操作按钮的默认描边。
---@field danger_icon? integer 错误状态图标的描边。
---@field danger_text? integer 错误提示文字和危险菜单项文字。
---@field warning? integer 警告文字与图标、未保存标记和曲线死区提示。
---@field mapping_line? integer 未选中的映射连接线。
---@field mapping_icon_foreground? integer 手柄图中映射图标的中性前景，下拉列表中的中性前景跟随文字。
---@field controller_foreground? integer 主手柄 SVG 底图的轮廓、填充与符号。
---@field controller_glow? integer 主手柄基础外发光。
---@field controller_inner_glow? integer 主手柄内发光。
---@field controller_fill? integer 手柄选区静态填充，透明度由绘制层控制。
---@field controller_flow? integer 主手柄动态流光。
---@field font_family? string 已安装字体族，用户设置优先。
---@field radii? PadNorm.ThemeRadii
---@field motion? PadNorm.ThemeMotion

---@class PadNorm.ThemePlugin
---@field theme fun(id: string, host: PadNorm.ThemeHost): PadNorm.ThemeAppearance 可异步。

---@class PadNorm.InputPlugin
---@field init fun(manifest: PadNorm.Manifest, host: PadNorm.InputHost) 首次运行或全局配置变化时初始化，可异步。
---@field reset fun(baseline: PadNorm.InputFrame, host: PadNorm.InputHost, reason: PadNorm.ResetReason) 清理运行状态，可异步。
---@field process fun(input: PadNorm.InputFrame, now_ms: integer): PadNorm.OutputFrame 同步处理。时间从最近一次 Init 完成起计算。
---@field shutdown fun() 释放资源，可异步。
---@field language_changed? fun(language: PadNorm.Language, host: PadNorm.InputHost) 可异步。
---@field theme? fun(id: string, host: PadNorm.ThemeHost): PadNorm.ThemeAppearance 可异步，使用独立主题会话。
