# 插件开发

`manifest.yaml`

```yaml
id: sdk_stick_scale
guid: 82af480a-490d-493b-81e5-5d63a3c12098
version: "0.1.0"
name: {en: Stick Scale, zh-hans: 摇杆缩放}
files: [main.lua, config.yaml]
config_file: config.yaml
sticks: [{id: scale, name: {en: Scale Stick, zh-hans: 缩放摇杆}}]
```

[声明字段](#声明字段) · [多语言](#多语言) · [配置项](#配置项) · [主题配色](#主题配色) · [主题圆角](#主题圆角) · [主题动效](#主题动效) · [运行时刷新主题](#运行时刷新主题) · [Lua 入口](#lua-入口) · [host 接口](#host-接口) · [输入输出](#输入输出) · [在线发布](#在线发布) · [调试与运行限制](#调试与运行限制)

## LuaJIT SDK

在启用了 [Lua Language Server](https://luals.github.io/) 的编辑器里打开 SDK 根目录。编辑器会读取 `.luarc.json`，为 LuaJIT 语法、`host`、输入输出表及插件回调提供类型提示和检查。

1. 用 [example/main.lua](./example/main.lua) 开始开发。示例用局部配置的强度缩放绑定摇杆的行程。
2. 在「插件管理」中点击「本地插件」旁的安装按钮，选择 [example/manifest.yaml](./example/manifest.yaml)。手动启用示例后，在映射页的摇杆属性里选中「缩放摇杆」。移动摇杆即可检查效果。
3. 调试时可直接编辑 `PadNorm.exe` 同级 `plugins/offline/` 中已安装的 `main.lua`，再停用并启用插件。用模板发布自己的插件时，修改 `id`、`name`，并生成新的 `guid`。

PadNorm 提供 LuaJIT 运行时。SDK 的 `.luarc.json` 和 `types/` 用于编辑器，插件发布文件由 `manifest.yaml` 的 `files` 声明。已有 Lua 工程可复制 [类型声明](./types/padnorm.lua)，并把 `runtime.version` 设为 `LuaJIT`。

## 声明字段

| 字段 | 类型 | 必填 / 默认 | 用途 |
| --- | --- | --- | --- |
| `id` | 字符串 | 必填 | 插件文本标识，区分大小写。更新时沿用原值。 |
| `guid` | 字符串 | 必填 | 唯一身份，格式 `8-4-4-4-12` 位十六进制。宿主统一转为小写。新插件生成自己的 GUID，更新时沿用。 |
| `name` | 语言表 | 必填 | 显示名称，默认语言译文必填。 |
| `default_language` | 字符串 | `en` | 缺少当前语言译文时使用。 |
| `version` | 字符串 | 空 | 插件自身的版本号。 |
| `author` | 字符串 | 空 | 作者。在线插件可回退到索引声明。 |
| `license` | 字符串 | 空 | 许可证，例如 `MIT`。在线插件可回退到索引声明。 |
| `description` | 语言表 | 空表 | 插件简介。 |
| `readme` | 语言表 | 空表 | 语言代码到 Markdown 文件相对路径的映射。 |
| `files` | 字符串列表 | `[]` | 安装文件清单，包含 `main.lua`、配置和依赖。`manifest.yaml` 自动包含。 |
| `logo` | PNG 路径 | 省略 | 插件列表图标。 |
| `config_file` | YAML 路径 | 省略 | 配置字段声明文件。 |
| `buttons` | 控件列表 | `[]` | 按钮映射的插件目标。 |
| `sticks` | 控件列表 | `[]` | 摇杆属性的附加插件。 |
| `triggers` | 控件列表 | `[]` | 扳机属性的附加插件。 |
| `themes` | 主题列表 | `[]` | 设置页可选主题。 |

上表列出宿主的默认值。Lua 的 `init` 收到的 `manifest` 中，未声明的 `default_language` 和内容为空的 `version`、`author`、`license`、`description`、`readme`、`files`、`themes` 均为 `nil`。

| 条目字段 | 适用 | 类型 | 必填 / 默认 | 用途 |
| --- | --- | --- | --- | --- |
| `id` | 控件、主题 | 字符串 | 必填 | 控件 ID 在三类控件间唯一，主题 ID 在主题列表内唯一。 |
| `name` | 控件、主题 | 语言表 | 必填 | 显示名称，默认语言译文必填。 |
| `icon` | 控件 | PNG 路径 | 省略 | 控件图标。缺失或无效时使用通用图标。 |

映射绑定、局部配置和主题选择均以 `{plugin: <GUID>, id: <控件或主题 ID>}` 引用插件。`plugin` 必须填写 GUID，控件和主题 ID 区分大小写。插件未安装时，格式有效的映射引用仍可保存在配置中。

路径使用相对插件目录的文件路径，例如 `images/icon.png`。安装时将 `logo`、`config_file`、各语言的 `readme` 和控件 `icon` 所指文件列入 `files`。

插件详情按界面语言选择 Markdown 文件，缺少对应路径时使用插件默认语言。已安装插件读取本地文件。

```yaml
readme:
  en: README_en.md
  zh-hans: README_zh-hans.md
files: [main.lua, README_en.md, README_zh-hans.md]
```

## 多语言

| 项目 | 规则 |
| --- | --- |
| 语言代码 | `de`、`en`、`fr`、`ja`、`ko`、`zh-hans`、`zh-hant` |
| 语言表 | `{en: Example, zh-hans: 示例}`。单语言也使用语言表。 |
| 显示回退 | 当前界面语言 → 插件默认语言。缺失或全空白的译文视为未填写，必填名称需要提供非空白的默认语言译文。 |
| Lua 读取 | `manifest.name`、非空的 `manifest.description` 和 `manifest.readme` 保留原始语言表，`host.language` 是当前语言。 |

## 配置项

`config.yaml`

```yaml
fields:
  - {id: enabled, type: toggle, value: true, name: {en: Enable, zh-hans: 启用}}
  - id: strength
    type: slider
    scope: binding
    min: 0
    max: 100
    step: 1
    unit: "%"
    value: 50
    name: {en: Strength, zh-hans: 强度}
```

| 字段 | 类型 | 必填 / 默认 | 用途 |
| --- | --- | --- | --- |
| `fields` | 列表 | 必填 | 配置项列表，按声明顺序显示。 |
| `fields[].id` | 字符串 | 必填 | 配置内唯一的字段 ID。 |
| `fields[].name` | 语言表 | 必填 | 字段名称，默认语言译文必填。 |
| `fields[].description` | 语言表 | 空表 | 字段说明。 |
| `fields[].scope` | `global` / `binding` | `global` | 全局或每条映射独立配置。 |
| `fields[].type` | `toggle` / `slider` / `button` | 必填 | 控件类型。 |
| `fields[].value` | 见下表 | 按类型 | 控件默认值。 |
| `fields[].min` | 数字 | 滑块必填 | 最小值，须小于 `max`。 |
| `fields[].max` | 数字 | 滑块必填 | 最大值。 |
| `fields[].step` | 数字 | 滑块必填 | 步长，`0 < step ≤ max - min`。 |
| `fields[].unit` | 字符串 | 空 | 滑块单位，如 `%` 或 `ms`。 |
| `fields[].pair_with_next` | 布尔值 | `false` | 与同作用域的下一项普通滑块并排。 |

| `type` | `value` | Lua 生效值 |
| --- | --- | --- |
| `toggle` | 必填，`true` / `false` | 布尔值 |
| `slider` | 必填，`min..max` 内的有限数字 | 数字 |
| `button` | `{button: south}`、`{button: touchpad_second_left_touch}`、`{axis: left_trigger}` 或 `null`，默认 `null` | 选中时为普通按钮、触摸板动作或扳机的表。未选择时全局和局部配置均返回 `nil`。 |

| 作用域 | 编辑位置 | Lua 读取 | 覆盖值 |
| --- | --- | --- | --- |
| `global` | 插件管理 | `host.config[字段ID]` | EXE 同级 `config/plugins.yaml`，按插件 GUID 保存。 |
| `binding` | 映射属性的「插件配置」 | 当前绑定生效时读取 `input.bindings[控件ID].config[字段ID]` | 当前映射层的 `plugin_config`，改绑或重置映射时清理。 |

全局与局部配置按当前手柄的实际输入能力列出选项，调试预览使用所选型号的默认能力。切换到不支持该输入的手柄时保留原选择。选择「未选择」会清空该项，无有效覆盖值时使用声明默认值。

普通按钮和触摸板动作共用同一读取方式。以下函数可传入全局或局部配置中的按钮值。

```lua
local function is_pressed(input, control)
    if type(control) ~= "table" then return false end
    local state = control.axis and input.raw.axes[control.axis]
        or input.raw.buttons[control.button]
    return state ~= nil and state.pressed
end
```

## 主题配色

`theme(id, host)` 返回主题表。颜色字段直接放在表中，值为 `0xRRGGBB` 整数。省略的字段使用下表默认色。返回未知字段会导致主题加载失败。

| 字段 | 默认值 | 用途 |
| --- | --- | --- |
| `background` | `0x14151b` | 窗口、工作区、输入框和菜单背景 |
| `panel` | `0x1a1b23` | 侧栏和内容面板背景 |
| `outline` | `0x4b4f63` | 面板外框、聚焦描边、分栏拖动线和滚动条滑块 |
| `outline_secondary` | `0x373b4c` | 控件默认描边、分隔线和滑条未填充部分 |
| `foreground` | `0xeeeef5` | 主要文字和高亮图标 |
| `foreground_secondary` | `0xa7aaba` | 辅助文字、占位提示、未选中项的文字和图标 |
| `control` | `0x232530` | 选中项背景，以及图标按钮和下拉框的悬浮背景 |
| `control_hover` | `0x1f202a` | 导航、折叠分组、列表项和可选择按钮的悬浮背景 |
| `accent` | `0x737fc7` | 开启时的开关轨道、滑条填充、响应曲线和选中的映射连接线 |
| `active_thumb` | `0xeeeef5` | 开关打开且可操作时的滑块颜色，独立于文字颜色 |
| `axis_inactive` | `0x777d95` | 手柄图中不可用的轴图标 |
| `success` | `0x287f53` | 可用的成功色按钮背景和高电量填充 |
| `success_inactive` | `0x214d3a` | 成功色按钮的未激活背景 |
| `success_icon` | `0x4bb77d` | 成功状态图标的描边 |
| `success_text` | `0x9adeb8` | 成功状态文字、电量与性能读数 |
| `danger` | `0xb8424a` | 危险操作按钮高亮描边、低电量填充和待删除曲线点 |
| `danger_inactive` | `0x5c343d` | 危险操作按钮的默认描边 |
| `danger_icon` | `0xe4777f` | 错误状态图标的描边 |
| `danger_text` | `0xf2a4aa` | 错误提示文字和危险菜单项文字 |
| `warning` | `0xe0b365` | 警告文字与图标、未保存标记和曲线死区提示 |
| `mapping_line` | `0x373b4c` | 未选中的映射连接线 |
| `mapping_icon_foreground` | `0xffffff` | 手柄图中映射图标的中性前景，下拉列表中的中性前景跟随文字 |
| `controller_foreground` | `0xffffff` | 主手柄 SVG 底图的轮廓、填充与符号 |
| `controller_glow` | `0x626eab` | 主手柄基础外发光 |
| `controller_inner_glow` | `0x626eab` | 主手柄内发光 |
| `controller_fill` | `0x626eab` | 手柄选区静态填充，绘制时使用 7.5% 不透明度 |
| `controller_flow` | `0xb8a6f0` | 主手柄动态流光 |

## 主题圆角

`radii` 是主题表中的可选字段。圆角单位为界面逻辑像素，接受有限的非负数，`0` 表示直角。省略 `radii` 或其中的字段时，使用对应控件的默认值。

```lua
return {
    theme = function(id, host)
        return {
            background = 0x14151b,
            radii = { control = 8, segment = 6 },
        }
    end,
}
```

| `radii` 字段 | 默认值 | 用途 |
| --- | --- | --- |
| `control` | `12` | 控件、面板、下拉菜单及其选项、开关轨道、滑条和滚动条。开关滑块的圆角扣除轨道内距后最小为 0，最大为滑块短边的一半。 |
| `segment` | `12` | 分段控件内的选项 |

各部件的实际圆角最多为短边的一半。下拉列表外框跟随触发控件的圆角。

## 主题动效

主题表的 `motion` 可按字段覆盖动效。时长和周期用整数毫秒，范围为 `0..4294967295`。时长为 `0` 时立即完成。缓动可选 `linear`、`ease_in_out`、`ease_out_cubic`。

| 动效 | 时长或周期字段 | 默认毫秒 | 缓动字段 | 默认缓动 |
| --- | --- | ---: | --- | --- |
| 切换主题时的全窗扩散 | `theme_duration_ms` | 460 | `theme_easing` | `ease_in_out` |
| 分组箭头旋转、内容滑动与渐隐共用同一进度，`0` 时立即切换 | `collapse_duration_ms` | 180 | `collapse_easing` | `ease_in_out` |
| 开关滑块移动与变色 | `toggle_duration_ms` | 150 | `toggle_easing` | `ease_out_cubic` |
| 操作菜单和下拉列表展开与收起 | `popup_duration_ms` | 150 | `popup_easing` | `ease_out_cubic` |
| 配置列表和曲线控制点换位 | `reorder_duration_ms` | 160 | `reorder_easing` | `linear` |
| 手柄流光一圈，`0` 固定在起点 | `controller_flow_period_ms` | 15000 | — | — |
| 手柄呼吸一次，`0` 保持恒定亮度 | `controller_breath_period_ms` | 4000 | — | — |

## 运行时刷新主题

宿主在独立的 Lua 会话中调用 `theme(id, host)`，无需连接手柄。同一会话内，脚本可以保留局部变量和后台任务。状态变化后调用 `host.request_theme_update()`，宿主会在这个会话中重新调用 `theme`。连续通知可合并。保存无关设置时保留会话。切换主题、手动重载设置、替换插件或更改该插件的全局配置生效值时会创建新会话，旧会话的任务随之结束。

每次返回一份完整的覆盖表。省略的字段恢复宿主默认值，包括 `radii` 和 `motion` 中的子项。顶层 `font_family` 可填写已安装的字体族名称，未找到时使用默认字体。用户在设置页选择的有效字体优先，选择“跟随主题”后使用主题字体。字号和行高由宿主决定。

下面的主题每两秒改变一次强调色、圆角和开关时长。后台任务只启动一次。在 `theme` 中无条件请求刷新会形成循环。

```lua
local started, fast = false, false

---@type PadNorm.ThemePlugin
local plugin = {
    theme = function(id, host)
        if not started then
            started = true
            host.spawn(function()
                while true do
                    host.sleep(2000)
                    fast = not fast
                    host.request_theme_update()
                end
            end)
        end
        return {
            accent = fast and 0x48b6ff or 0x737fc7,
            font_family = "Microsoft YaHei",
            radii = { control = fast and 4 or 8 },
            motion = {
                toggle_duration_ms = fast and 80 or 270,
                toggle_easing = fast and "linear" or "ease_out_cubic",
            },
        }
    end,
}

return plugin
```

同一主题刷新时直接应用新外观。只有切换主题才使用目标主题的扩散参数。控件交互本身不会触发 `theme` 回调。刷新时若回调报错或返回无效字段，界面保留上一次有效外观，后续通知仍可重试。

## Lua 入口

`main.lua`

```lua
local config

return {
    init = function(_, host)
        config = host.config
    end,
    reset = function() end,
    process = function(input)
        local stick = input.controls.sticks.scale
        local binding = input.bindings.scale
        if not config.enabled or not stick or not binding then return {} end
        local factor = binding.config.strength / 100
        local x, y = stick.position[1], stick.position[2]
        return { sticks = { scale = { mix = "replace", position = { x * factor, y * factor } } } }
    end,
    shutdown = function() end,
}
```

## 生命周期

| 阶段 | 触发 | 宿主行为 |
| --- | --- | --- |
| Load | 工作进程启动 | 创建 Lua 环境并加载 `main.lua`，不读取映射配置。 |
| Init | 输入会话首次启动，或全局配置生效值变化 | 首次建立 `host.config` 与稳定的 `host.curves` 函数。全局配置变化只对受影响的插件在原进程中重新 Init，撤销旧输出。 |
| Process | 每次实时输入 | 传入按钮、摇杆、扳机、时间，以及宿主解析出的当前有效局部参数。 |
| Reset | 首次输入、重连或有效绑定来源切换 | 清理滤波器、计时器等运行状态；普通按键边沿不触发 Reset。Shift 切层只对有效绑定来源确实变化的插件触发 Reset，不重新 Init。 |
| Shutdown | 停用、卸载或退出 | 取消任务并释放插件资源。 |

只声明主题、没有映射控件的插件在求值主题时独立运行，无需设备输入会话。既没有主题也没有映射控件的普通脚本仍会收到输入帧。

切换 Shift 层后，下一帧使用当前有效局部参数，不触发 Init。插件不需要读取层号。

| 回调 | 必填 | 参数 / 返回 |
| --- | --- | --- |
| `init(manifest, host)` | 输入插件 | 读取静态配置并建立缓存。静态配置变化时会对同一工作进程再次调用。可异步。 |
| `reset(baseline, host, reason)` | 输入插件 | 清理运行状态。`baseline` 与 `input` 同形，`reason` 见下表。可异步。 |
| `process(input, now_ms)` | 输入插件 | 同步返回完整输出表。`now_ms` 为本次 Init 完成后的毫秒数。 |
| `shutdown()` | 输入插件 | 停用、断开或退出时清理资源。可异步。 |
| `language_changed(language, host)` | 可选 | 界面语言变化时调用，`host.language` 已更新。可异步。 |
| `theme(id, host)` | 主题插件 | 返回指定主题的配色、`font_family`、`radii` 和 `motion`，均可省略。可异步。纯主题只需此回调。 |

| `reason` | 触发 | 旧输出 |
| --- | --- | --- |
| `session` | 每次 Init 后的首次输入，包括设备重连 | 清除全部 |
| `binding_source_changed` | 当前有效绑定来源变更 | 清除该插件的离散贡献，保留同一绑定下的连续摇杆贡献至新结果到达 |

`reset` 前宿主取消旧后台任务并丢弃过期结果。Init 也会取消旧任务，但不会重新加载脚本。

## host 接口

| 字段 / 方法 | 类型 / 参数 | 用途 |
| --- | --- | --- |
| `host.config` | 表 | 全局配置生效值，按字段 ID 索引。 |
| `host.curves` | 表 | 按声明的摇杆和扳机 ID 查找曲线函数。 |
| `host.language` | 字符串 | 当前界面语言。 |
| `host.directory` | 字符串 | 插件目录。 |
| `host.spawn(fn)` | 函数 | 启动本会话的后台任务，复位或停止时取消。 |
| `host.sleep(ms)` | 毫秒整数 | 异步等待，供异步回调和后台任务使用。 |
| `host.request_update()` | 无参数 | 输入会话中通知宿主用最近输入重跑 `process`。在途输入先按序处理，已覆盖的重算请求可合并。 |
| `host.request_theme_update()` | 无参数 | 仅主题会话提供。通知宿主重新调用当前主题的 `theme`，不写入用户设置。 |
| `host.warn(message)` | 字符串 | 仅输入会话提供。提交警告并继续执行。 |
| `host.error(message)` | 字符串 | 抛出错误。输入会话终止并撤销输出，主题回调失败时本次外观无效。 |

可在 `init` 中保存 `host.curves[id]` 的函数引用。宿主在 `reset` 和 `process` 前更新曲线数据。当前层未绑定该轴时，调用曲线函数会报错。

## 输入输出

### 输入

| 字段 | 键 | 内容 |
| --- | --- | --- |
| `input.raw` | 类别 | 曲线处理前的实体输入。 |
| `input.raw.buttons` | 实体按钮或触摸板动作 ID | 映射前的按下状态和行程。 |
| `input.raw.axes` | `left_stick`、`right_stick`、`left_trigger`、`right_trigger` | 与 Rust API 的 `Axis` 及宿主配置使用同一身份。 |
| `input.raw.touchpads` | 物理板索引，从 1 开始 | 不支持的板为 `nil`。每块板有 `fingers` 个手指槽、`contacts` 表及可选的 `pressed` 按压状态。 |
| `input.raw.gyro` | `[1..3]` | 实体 X、Y、Z 三轴角速度，单位 rad/s。无数据时为 `nil`。 |
| `input.raw.accel` | `[1..3]` | 实体 X、Y、Z 三轴加速度，单位 m/s²。无数据时为 `nil`。 |
| `input.controls` | 类别 | 当前映射层的逻辑控件状态。 |
| `input.controls.buttons` | 插件按钮 ID | 共享按钮合并所有来源，按下状态取 OR，行程取最大值。带局部配置的按钮只取当前生效来源的状态。 |
| `input.controls.sticks` | 插件摇杆 ID | 曲线处理前的摇杆坐标。 |
| `input.controls.triggers` | 插件扳机 ID | 曲线处理前的扳机状态。Shift 消费时为释放和零行程。 |
| `input.bindings` | 插件控件 ID | 当前生效的局部绑定。没有生效的局部绑定时为空表 `{}`。 |

| 单个控件的字段 | 适用 | 类型 / 取值 | 用途 |
| --- | --- | --- | --- |
| `kind` | `input.raw.axes` 中的轴 | `stick` / `trigger` | 表示轴值的结构。 |
| `pressed` | 按钮、扳机 | 布尔值 | 按下状态，与行程独立。 |
| `value` | 按钮、扳机 | 整数 `0..255` | 行程。 |
| `position` | 摇杆 | `{x, y}`，每轴 `-1..1` | X 向右，Y 向上。Lua 从 `1` 索引，方形角落的径向强度可超过 `1`。 |

只有插件声明了 `scope: binding` 字段，且该控件的局部绑定生效时，`input.bindings[id]` 才有值。`source` 是当前来源，如 `button_south`、`right_stick` 或 `left_trigger`，`config` 按字段 ID 提供局部配置。读取前先检查 `input.bindings[id]`，控件有状态时也可能没有生效的绑定。

插件直接从 `input.raw` 读取实体输入。只处理摇杆的插件只需声明和绑定摇杆，可在摇杆的局部配置中选择触摸区域。多个插件可以同时读取相同的实体输入，读取不会占用触摸板。启用的整板或半区映射决定逻辑按钮与触点直通，Shift 消费、点击和切层都不会改写原始触点。

PlayStation 的单板使用索引 1。Steam Controller 的左、右板依次使用索引 1、2。逻辑切半不改变物理板索引和坐标。各板无接触时仍有 `contacts` 表，空槽为 `nil`。按 `1..fingers` 访问，避免 `ipairs` 在空槽提前结束。支持按压时 `pressed` 为布尔值，否则为 `nil`。归属触摸板的原生按压键不会再以 `touchpad` 或 `misc2` 的身份重复出现。

触摸板动作使用 `touchpad_<first|second>_<whole|left|right>_<touch|press>`。插件可同时读取整板和左右半区，无需切换映射分区。例如触摸第二块板的左半区时，`touchpad_second_whole_touch` 和 `touchpad_second_left_touch` 同时生效。按压只抑制本板的轻触，抬指后按压沿用本板最近触摸的半区。没有区域历史时仅整板按压生效。不支持按压的板只提供轻触。

每个触点的 `x`、`y` 以本板左上角为原点，向右、向下递增，范围均为 `0..1`。中线 `x = 0.5` 属于右半区。`pressure` 保留 SDL 报告值，部分设备接触时恒为 1，不能据此判断硬件支持连续压力。`id` 在同次接触中保持稳定。计算速度或加速度时，抬指、换指、换板或切换区域都应重新采样。触摸板绑定的来源名包含物理板、分区和动作，例如 `touchpad_second_left_touch`。

```lua
-- region 取 -1、0、1，依次为左半区、整板、右半区。
local function first_contact(input, index, region)
    local pad = input.raw.touchpads[index]
    if not pad then return nil end
    for slot = 1, pad.fingers do
        local point = pad.contacts[slot]
        if point and (region == 0 or (point.x < 0.5) == (region < 0)) then
            return point
        end
    end
end
```

Shift 切层后，下一帧的 `input.bindings` 和 `host.curves` 按新层求值，不会重新 Init。宿主撤销受影响插件的旧层贡献，插件无需读取层号。

| 实体按钮组 | ID |
| --- | --- |
| 面键 | `south`、`east`、`west`、`north` |
| 十字键 | `dpad_up`、`dpad_right`、`dpad_down`、`dpad_left` |
| 肩键及摇杆按压 | `left_shoulder`、`right_shoulder`、`left_stick`、`right_stick` |
| 系统键 | `back`、`start`、`guide` |
| 扩展键 | `misc1`、`misc2`、`misc3`、`misc4`、`misc5`、`misc6` |
| 独立触摸板按钮（没有对应触点板时） | `touchpad` |
| 触摸板动作 | `touchpad_first_whole_touch`、`touchpad_second_right_press` 等，命名规则见上文 |
| 背键 | `left_paddle1`、`right_paddle1`、`left_paddle2`、`right_paddle2` |

| 绑定规则 | 行为 |
| --- | --- |
| 缺失控件 | 不支持的实体控件和未绑定的逻辑轴为 `nil`。 |
| 轴绑定 | 同一层的每个插件轴 ID 最多绑定一个实体轴。 |
| 局部按钮绑定 | 最早触发且仍有效的来源提供状态和配置，并接收输出。同帧按物理顺序决胜。扳机作为按钮来源时，行程非零即算有效。 |
| 局部摇杆绑定 | 绑定后始终生效，包括摇杆回中时。 |
| 局部扳机绑定 | 仅在按下或行程非零时生效。 |
| Shift 透传 | 开启「切层后继续输入」且目标层生效时，触发输入继续传给插件。 |

### 输出

`process` 返回以插件控件 ID 为键的完整输出。省略某项会撤销该项贡献，返回 `{}` 会撤销全部。

| 字段 | 类型 | 默认 | 合并 |
| --- | --- | --- | --- |
| `buttons` | 按钮 ID → 状态 | `{}` | 按下状态取 OR，行程取最大值。局部配置按钮回填到当前控制绑定。 |
| `sticks` | 摇杆 ID → 贡献 | `{}` | 合成坐标后应用当前层的摇杆设置。 |
| `triggers` | 扳机 ID → 贡献 | `{}` | 本轴行程取最大值后加 `delta`，再应用扳机设置。其他映射来源按各自设置处理后合并。 |

| 单项输出字段 | 类型 | 必填 / 默认 | 用途 |
| --- | --- | --- | --- |
| `buttons[id].pressed` | 布尔值 | 必填 | 按下贡献。 |
| `buttons[id].value` | 整数 `0..255` | 必填 | 行程贡献。 |
| `sticks[id].position` | `{x, y}` | `{0, 0}` | 叠加增量或替换坐标，由 `mix` 决定。 |
| `sticks[id].mix` | `add` / `replace` | `add` | `add` 叠加增量，`replace` 使用完整坐标。 |
| `triggers[id].delta` | 数字 | `0` | 行程增量，单位同 `0..255`，可为负数。 |
| `triggers[id].value` | 整数 `0..255` | `0` | 主动生成行程时提供叠加前的最小行程。 |
| `triggers[id].pressed` | 布尔值 | `false` | 行程处理后的独立按下贡献，按 OR 合并。 |

## 在线发布

`online_repo.yaml` 根节点为插件条目列表。

| 字段 | 类型 | 必填 / 默认 | 用途 |
| --- | --- | --- | --- |
| `id` | 字符串 | 必填 | 插件文本标识。 |
| `guid` | 字符串 | 必填 | 与插件声明一致，大小写等效。 |
| `version` | 字符串 | 必填 | 与插件声明完全一致。 |
| `name` | 语言表 | 必填 | 展示名称，默认语言译文必填。 |
| `default_language` | 字符串 | `en` | 缺少当前语言译文时使用。 |
| `author` | 字符串 | 空 | 作者。 |
| `license` | 字符串 | 空 | 索引展示的许可证。 |
| `description` | 语言表 | 空表 | 索引展示的简介。 |
| `readme` | 语言表 | 空表 | 各语言的 Markdown 文件路径，相对于 `download_url` 指向的清单。省略时使用清单中的 `readme`。 |
| `updated_at` | 非负整数 | 可选 | 当前版本的更新时间，以 Unix 秒数表示，供列表按时间排序。 |
| `download_url` | HTTP(S) URL | 必填 | 指向 `manifest.yaml`，其他安装文件按 `files` 从同一 URL 目录获取。 |

| 操作 | 规则 |
| --- | --- |
| 在线预览 | 读取索引、声明和可选 PNG。图标最大 `4096 × 4096`。清单校验通过后，仅在查看详情时获取所选语言的 README。 |
| 安装 | 只安装声明及其 `files`。缺少清单文件时安装失败。 |
| 更新 | 保留 `guid` 和 `id`，同步索引和清单的版本。在线插件与本地插件不能相互覆盖。 |

## 调试与运行限制

| 项目 | 规则 |
| --- | --- |
| 本地安装 | 点击「本地插件」旁的安装按钮，选择可信插件的 `manifest.yaml`。宿主只复制清单和 `files` 声明的文件，`files` 必须包含 `main.lua`。 |
| 本地发现 | 也可以直接将每个可信插件放在程序同级的 `plugins/offline/<目录>/` 下，目录根部应有 `manifest.yaml`。宿主在启动时和目录变化后自动刷新列表。 |
| 启停 | 本地和在线新插件默认停用，手动启用后才运行。已有插件按 GUID 读取 `config/plugins.yaml` 中的偏好。 |
| 本地与在线安装更新 | 用清单及 `files` 中的文件替换原安装目录，沿用启停状态、使用时间和用户配置。提交前若程序意外退出，下次启动会恢复旧版或撤销未完成的新装。回滚失败时，受影响的插件保持停止，启用偏好不变。重新启用它、安装或卸载插件、重启程序时会先尝试恢复目录。提交后若清理失败，程序会发出警告，新版仍生效。下次启动或同一来源再次安装前会重试清理，清理成功后才能继续安装。安装包顶层的 `.fs-kit-pending` 名称保留给安装流程。 |
| 偏好损坏 | 按字段保留有效配置。启停状态损坏时停用对应插件。加载时若整个偏好文件无法解析，已注册插件均停用，需要重新确认并启用。 |
| 修改生效 | 本地声明变更会自动刷新。替换本地脚本前请停用插件，替换后再启用。映射曲线和局部参数保存后由下一帧 Process 读取。 |
| 运行时更新 | 其它插件的安装或卸载改变列表顺序时，未替换且声明未变的输入插件保留会话和输出。在线更新替换目录后，即使 GUID 和声明内容都相同，也会重新加载该插件。 |
| Lua / 模块 | LuaJIT 2.1 / Lua 5.1，支持 `require`、FFI 和本地 C 模块。优先查找插件目录中的 `?.lua`、`?/init.lua` 和本地动态库。 |
| 本地动态库 | 扩展名取宿主目标平台的 `std::env::consts::DLL_EXTENSION`。Windows x86_64 使用 `?.dll`，需匹配宿主静态集成的 LuaJIT ABI。 |
| 输入会话 | 每个活动设备为每个已启用的输入插件单独启动进程和 Lua VM。阻塞调用会占用同一会话的执行线程。 |
| 主题会话 | 当前主题独立于输入会话，两者不共享 Lua 变量。主题后台任务可调用 `host.request_theme_update()`。 |
| 超时 | 初始化和首次主题求值 60 秒，运行、主题刷新和管道 2 秒，退出宽限 200 毫秒。 |
| 空闲更新 | 输入会话无待处理请求时按设备输入节奏续发最近帧。后台任务可主动调用 `host.request_update()`。 |
| 故障 | 输入会话出错或超时会停止并撤销输出。重新接管设备可重建会话。主题刷新超时或进程退出时保留已显示的外观，重新加载主题可重建会话。 |

[摇杆缩放示例](./example/main.lua) · [Rust 数据类型](../../crates/padnorm-plugin-api/src/lib.rs)
