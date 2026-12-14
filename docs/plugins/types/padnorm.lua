---@meta

---@alias PadNorm.Language "de" | "en" | "fr" | "ja" | "ko" | "zh-hans" | "zh-hant"
---@alias PadNorm.ResetReason "session" | "input_changed"
---@alias PadNorm.LocalizedText table<string, string>

--- 普通按钮和触摸板动作使用 button，扳机使用 axis。未选择时先用 type(v) == "table" 判断。
---@alias PadNorm.ConfigValue boolean | number | { button: string } | { axis: "left_trigger" | "right_trigger" } | userdata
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
---@field files string[]
---@field logo? string
---@field config? string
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
---@field request_update fun() 用最近的输入重跑 process。
---@field warn fun(message: string) 提交警告。
---@field error fun(message: string) 抛出错误并终止会话。

---@class PadNorm.InputHost: PadNorm.Host
---@field curves table<string, (fun(strength: number): number)?> 按已声明的轴 ID 索引，使用当前输入帧的曲线求值。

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

---@class PadNorm.RawInput
---@field buttons PadNorm.RawButtons
---@field axes PadNorm.RawAxes
---@field touchpads table<integer, PadNorm.TouchpadState> 物理板从 1 开始，不支持的索引为 nil。
---@field gyro? number[] 三轴角速度，单位 rad/s。
---@field accel? number[] 三轴加速度，单位 m/s²。

---@class PadNorm.ActiveBinding
---@field config? PadNorm.Config 当前绑定的局部配置。
---@field binding_source? string 当前采用的映射来源。

---@class PadNorm.LogicalButton: PadNorm.ButtonState, PadNorm.ActiveBinding

---@class PadNorm.LogicalStick: PadNorm.StickInput, PadNorm.ActiveBinding

---@class PadNorm.Controls
---@field buttons table<string, PadNorm.LogicalButton?>
---@field sticks table<string, PadNorm.LogicalStick?>
---@field triggers table<string, PadNorm.LogicalButton?>

---@class PadNorm.TouchpadState
---@field fingers integer 原生手指槽位数量。
---@field pressed? boolean 当前按压状态，不支持按压时为 nil。
---@field contacts table<integer, PadNorm.TouchpadContact> 按原生槽位 1..fingers 索引，空槽为 nil。

---@class PadNorm.TouchpadContact
---@field id integer 在一次接触期间不变。
---@field pressure number SDL 报告值，部分设备只报告接触。
---@field x number 整板归一化坐标，向右为正，范围 0..1。
---@field y number 整板归一化坐标，向下为正，范围 0..1。

---@class PadNorm.InputFrame
---@field raw PadNorm.RawInput 曲线处理前的实体输入。
---@field controls PadNorm.Controls 当前映射层绑定给插件的逻辑控件。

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
---@field control? number
---@field card? number
---@field panel? number
---@field segment_option? number
---@field select_option? number
---@field toggle? number
---@field track? number

--- 颜色格式为 0xRRGGBB。各项可省略，沿用宿主默认值。
---@class PadNorm.ThemeAppearance
---@field background? integer
---@field panel? integer
---@field outline? integer
---@field drag_handle? integer
---@field text? integer
---@field text_tertiary? integer
---@field text_primary? integer
---@field text_bright? integer
---@field control? integer
---@field control_hover? integer
---@field control_outline? integer
---@field mapping_line? integer
---@field mapping_icon_foreground? integer
---@field controller_foreground? integer
---@field controller_glow? integer
---@field controller_inner_glow? integer
---@field controller_fill? integer 选区静态填充色。
---@field controller_flow? integer
---@field accent_background? integer
---@field accent_emphasis? integer
---@field active_thumb? integer 开关开启且可操作时的滑块颜色。
---@field navigation_background? integer
---@field blue? integer
---@field blue_text? integer
---@field curve? integer
---@field axis? integer
---@field success? integer
---@field success_outline? integer
---@field success_foreground? integer
---@field success_text? integer
---@field warning? integer
---@field warning_text? integer
---@field danger? integer
---@field danger_text? integer
---@field radii? PadNorm.ThemeRadii

---@class PadNorm.ThemePlugin
---@field theme fun(id: string, host: PadNorm.Host): PadNorm.ThemeAppearance 可异步。

---@class PadNorm.InputPlugin
---@field init fun(manifest: PadNorm.Manifest, host: PadNorm.InputHost) 首次运行或全局配置变化时初始化，可异步。
---@field reset fun(baseline: PadNorm.InputFrame, host: PadNorm.InputHost, reason: PadNorm.ResetReason) 清理运行状态，可异步。
---@field process fun(input: PadNorm.InputFrame, now_ms: integer): PadNorm.OutputFrame 同步处理。时间从最近一次 Init 完成起计算。
---@field shutdown fun() 释放资源，可异步。
---@field language_changed? fun(language: PadNorm.Language, host: PadNorm.InputHost) 可异步。
---@field theme? fun(id: string, host: PadNorm.Host): PadNorm.ThemeAppearance 可异步。
