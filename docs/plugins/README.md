# 插件开发

插件需要在 `manifest.yaml` 中声明如下 YAML 格式，文件使用 UTF-8 编码：

```yaml
id: passthrough_example
guid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e
version: "0.1.0"
license: MIT
files:
  - main.lua
  - config.yaml
  - icon.png
logo: icon.png
config: config.yaml
default_language: en
name:
  en: Passthrough Example
  zh-hans: 直通示例
description:
  en: Forwards abstract input unchanged. Modify the source code to add processing logic.
  zh-hans: 原样传递抽象输入，可修改源码添加处理逻辑。
sticks:
  - id: stick
    name:
      en: Passthrough Stick
      zh-hans: 直通摇杆
buttons:
  - id: passthrough
    icon: icon.png
    name:
      en: Passthrough Button
      zh-hans: 直通按钮
triggers:
  - id: trigger
    name:
      en: Passthrough Trigger
      zh-hans: 直通扳机
```

完整示例见[官方直通插件](https://github.com/ICEcrysta1/padnorm_plugins/tree/main/plugins/ICE_crystal/passthrough_example)。

[声明字段](#声明字段) · [多语言](#多语言) · [配置项](#配置项) · [主题配色](#主题配色) · [Lua 入口](#lua-入口) · [host 接口](#host-接口) · [输入输出](#输入输出) · [在线发布](#在线发布) · [调试与运行限制](#调试与运行限制)

## 声明字段

| 字段 | 类型 | 必填 / 默认值 | 说明 |
| --- | --- | --- | --- |
| `id` | 字符串 | 必填 | 插件的文本标识，例如 `passthrough_example`。不同插件可以同名，宿主用 GUID 区分。 |
| `guid` | 字符串 | 必填 | 插件的唯一身份。新插件须生成自己的 GUID，发布后保持不变；不要复制示例的 GUID。格式为 `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`，使用十六进制，大小写等效。 |
| `name` | 语言表 | 必填 | 显示名称，必须提供默认语言的非空译文。 |
| `default_language` | 字符串 | `en` | 缺少当前语言译文时使用的语言。 |
| `version` | 字符串 | 空 | 展示版本。在线发布时须与仓库清单一致。 |
| `author` | 字符串 | 空 | 作者。在线插件未填写时，显示仓库清单中的作者。 |
| `license` | 字符串 | 空 | 许可证名称或表达式，例如 `MIT` 或 `GPLv3`。已安装插件的详情优先显示此值，在线安装的插件可回退到仓库索引。缺少声明时显示「保留所有权利」。宿主只读取声明字段。 |
| `description` | 语言表 | 空 | 插件简介，格式与 `name` 相同。 |
| `files` | 路径列表 | `[]` | 安装时必须列出 `main.lua` 和所有配置、图片、模块及依赖文件。只复制列出的文件；`manifest.yaml` 自动包含。 |
| `logo` | PNG 路径 | 不设置 | 插件列表图标，文件也须列入 `files`。 |
| `config` | YAML 路径 | 不设置 | 配置项声明文件，例如 `config.yaml`；文件也须列入 `files`。不设置则没有配置区。 |
| `sticks` | 控件列表 | `[]` | 注册的摇杆，可在摇杆属性的“附加插件”中选择。 |
| `buttons` | 控件列表 | `[]` | 注册的按钮，可在按钮映射的“插件”类型中选择。 |
| `triggers` | 控件列表 | `[]` | 注册的扳机，可在扳机属性的“附加插件”中选择。 |
| `themes` | 主题列表 | `[]` | 注册主题能力，每项填写 `id` 和多语言 `name`，在设置页选择。 |

`sticks`、`buttons`、`triggers` 中的每项使用相同字段：

| 字段 | 必填 / 默认值 | 说明 |
| --- | --- | --- |
| `id` | 必填 | 控件的固定标识。三个类别之间也不能重复；映射和 Lua 脚本都用这个 ID。 |
| `name` | 必填 | 控件名称，使用语言表，必须提供默认语言的非空译文。 |
| `icon` | 不设置 | PNG 图标路径，文件须列入 `files`。 |

路径均相对插件目录，使用 `/`，例如 `images/icon.png`。只填写文件，不支持目录、通配符、绝对路径或 `..`。PNG 缺失或无法读取时使用通用图标。

## 多语言

所有 `name` 和 `description` 都按上例展开填写语言表，配置项和在线清单也使用同一格式。

| 项目 | 规则 |
| --- | --- |
| 宿主语言代码 | `de`、`en`、`fr`、`ja`、`ko`、`zh-hans`、`zh-hant`。 |
| 显示顺序 | 当前界面语言 → 插件的 `default_language`；没有额外的英语回退。 |
| 必需译文 | 名称必须有默认语言的非空译文；简介和说明可省略。 |
| 单语言插件 | 只填写对应的一项，仍使用语言表。 |
| 缺少译文 | 省略该语言键；不要写只有键、没有文字的 `en:`。空白文字也视为缺少译文。 |
| 排列顺序 | 建议按语言代码字母排序，加载器不要求顺序。 |
| 切换语言 | 宿主直接更新列表、详情和配置项文字，无须重新下载清单。 |
| Lua 中的文案 | `manifest.name` 等字段是原始语言表，可按 `host.language` 和 `manifest.default_language` 取值；默认语言未填写时按 `en` 处理。 |

切换显示语言不改变插件 GUID、控件 ID 或已有绑定。

## 配置项

用 `manifest.yaml` 的 `config` 指定只读声明文件。全局字段按 `fields` 的顺序显示在插件配置区：

```yaml
fields:
  - id: enabled
    type: toggle
    scope: global
    value: true
    name:
      en: Enable processing
      zh-hans: 启用处理
    description:
      en: When disabled, this plugin produces no output.
      zh-hans: 关闭后，插件不再提交输出。
  - id: trigger_strength
    type: slider
    min: 0
    max: 100
    step: 1
    unit: "%"
    value: 100
    name:
      en: Trigger output strength
      zh-hans: 扳机输出强度
  - id: offset_x
    type: slider
    pair_with_next: true
    min: -100
    max: 100
    step: 1
    value: 0
    name: {en: X offset, zh-hans: X 偏移}
  - id: offset_y
    type: slider
    min: -100
    max: 100
    step: 1
    value: 0
    name: {en: Y offset, zh-hans: Y 偏移}
  - id: activation_button
    type: button
    value:
      button: south
    name:
      en: Activation button
      zh-hans: 启用按钮
```

| 字段 | 类型 | 必填 / 默认值 | 说明 |
| --- | --- | --- | --- |
| `id` | 字符串 | 必填 | 配置内唯一。Lua 通过 `host.config.<id>` 读取全局字段的当前值。 |
| `type` | 字符串 | 必填 | `toggle`、`slider` 或 `button`，见下表。 |
| `scope` | `global` / `binding` | `global` | `global` 为插件全局值，在插件管理页编辑。`binding` 为每条映射独立的局部值，在映射右栏的「插件配置」分组编辑。 |
| `name` | 语言表 | 必填 | 配置项名称，须有默认语言译文；默认语言沿用插件声明。 |
| `description` | 语言表 | 空 | 配置项说明。当前语言和默认语言均无译文时不显示。 |
| `value` | 由控件决定 | 见下表 | 默认值。字段的具体作用由插件脚本实现。 |
| `min` / `max` | 数字 | 滑块必填 | 滑块范围，要求 `min < max`，且 `value` 在范围内。 |
| `step` | 数字 | 滑块必填 | 大于零，且不超过 `max - min`。 |
| `unit` | 字符串 | 空 | 滑块显示单位，例如 `%` 或 `ms`。 |
| `pair_with_next` | 布尔值 | `false` | 仅滑块支持。设为 `true` 后，与当前作用域中紧随其后的普通滑块并排显示，间距为 20 px。 |

| `type` | 控件 | `value` 格式 |
| --- | --- | --- |
| `toggle` | 开关 | 必填，`true` 或 `false`。 |
| `slider` | 滑块 | 必填，范围内的有限数字；`min`、`max` 和 `step` 也须为有限数字。 |
| `button` | 手柄按钮选择 | 实体按钮或扳机，例如上例的 `button: south`；扳机使用 `trigger: left`。未设置时为 `null`，不接受摇杆、插件控件、键鼠或系统 Shift。 |

按钮候选来自当前连接手柄，保存的是 `south` 等通用身份。Lua 收到的值例如 `{button = "south"}`，可用来读取 `input.raw.buttons.south`。

并排滑块各自拥有字段 ID、范围和当前值。上例在 Lua 中仍通过 `host.config.offset_x` 和 `host.config.offset_y` 分别读取。滑块右侧的数字可点击编辑，按回车应用。

保存时，宿主在 EXE 同级 `config/plugins.yaml` 的插件 GUID 条目下按字段 ID 写入 `config` 覆盖值，并应用到对应插件会话。重新设为声明默认值时会删除该字段的覆盖值。更新与同 GUID 重装会保留覆盖值。覆盖值在当前声明下类型或范围不匹配时，使用当前默认值。

`scope: binding` 的覆盖值保存在映射档对应层的 `plugin_config` 中。Lua 在 `process` 中读取当前控件的 `config`，例如 `input.controls.sticks.right_stick.config`。`right_stick` 对应 manifest 里的控件 ID；在右栏绑定该控件并保存后，宿主会把局部值与默认值一起传入。切层、停用或卸载时保留覆盖值，改绑目标或重置该映射时清理。

## 主题配色

在 `manifest.yaml` 的能力声明中注册主题，可与按钮、摇杆及扳机能力组合使用。纯主题插件可以使用以下完整声明，发布时请替换为自己的 GUID。

```yaml
id: violet_theme
guid: 4d6a812c-2fc9-48e5-9084-7288db269218
name:
  en: Violet Theme
  zh-hans: 蓝紫主题
files:
  - main.lua
themes:
  - id: violet
    name:
      en: Violet
      zh-hans: 蓝紫
```

对应的 `main.lua` 返回主题回调，颜色使用 `0xRRGGBB` 整数。每次都以宿主默认配色为基础覆盖，省略的字段继承默认值。未知字段或超出 RGB 范围的值会使本次加载失败。

```lua
return {
    theme = function(id, host)
        return {
            background = 0x14151b,
            panel = 0x1a1b23,
            blue = 0x919bcc,
            blue_text = 0xb4bde5,
            mapping_line = 0x373b4c,
            mapping_icon_foreground = 0xffffff,
            controller_foreground = 0xffffff,
            controller_glow = 0x626eab,
            controller_inner_glow = 0x626eab,
            controller_flow = 0x7869b5,
            curve = 0xa5abdb,
            success_foreground = 0xffffff,
        }
    end,
}
```

| 回调 | 参数与结果 |
| --- | --- |
| `theme(id, host)` | `id` 为声明中的主题 ID，返回颜色表。可读取 `host.config`、`host.language` 和 `host.directory`，也可通过 `host.sleep` 等待异步计算。 |

宿主在启动、保存或重新加载主题设置，以及插件安装、启停、更新、卸载或配置保存完成后，使用独立工作进程重新计算配色。回调返回后结束该工作进程，窗口负责显示返回的颜色。计算沿用插件初始化超时和进程回收机制，输入处理与主题计算各自运行。纯主题插件仅需提供 `theme` 回调，启用插件后即可选择主题，无须连接手柄。

设置页“其他”分组只列出已启用插件声明的主题，保存后应用并记住选择。配置中的默认值为 `theme: default`，插件主题保存为 `theme: {plugin: 插件GUID, id: 主题ID}`。保存时先验证主题，求值失败时保留当前配色和设置。停用或卸载当前主题所属插件时，界面恢复默认配色，同时将 `settings.yaml` 中的主题写回 `default`；重新启用或安装后需重新选择。启动时也会清理已不可用的主题引用。手柄映射中的插件引用仍按原有规则保留。

| 颜色字段 | 用途 |
| --- | --- |
| `background` | 窗口、工作区、输入框与菜单背景。 |
| `panel` | 侧栏面板与标签栏背景。 |
| `outline` | 面板外框与悬停描边。 |
| `drag_handle` | 分区拖拽线与滚动条滑块。轨道保持透明。 |
| `text` | 常规说明文字与图标。 |
| `text_tertiary` | 辅助文字与占位提示。 |
| `control` | 按钮与配置控件背景。 |
| `control_hover` | 控件悬停背景。 |
| `control_outline` | 控件默认描边与滑条未填充部分。 |
| `text_primary` | 正文、输入内容与按钮文字。 |
| `text_bright` | 标题与重点文字。 |
| `mapping_line` | 未选中的映射连接线，独立于控件描边；默认 `0x373b4c`，与默认控件描边同色。选中连接线使用 `blue`。 |
| `mapping_icon_foreground` | 手柄、键盘、鼠标及系统按钮提示 SVG 的白色与近白色部分，包含下拉选项和选中项摘要；保留彩色部分与插件 PNG 原色。默认白色。 |
| `controller_foreground` | 主手柄 SVG 底图的轮廓、填充与符号；独立于标题文字。默认白色，选中轮廓仍使用 `blue`。 |
| `controller_glow` | 主手柄基础外发光颜色，独立于内发光、动态流光和开关；默认 `0x626eab`。 |
| `controller_inner_glow` | 主手柄选中按钮的内发光颜色，独立于基础外发光；默认 `0x626eab`。 |
| `controller_flow` | 主手柄动态流光颜色，独立于基础外发光；默认稍偏紫的 `0x7869b5`。 |
| `accent_background` | 强调按钮、摘要与文字选择背景。 |
| `accent_emphasis` | 开关启用背景。 |
| `navigation_background` | 当前导航项与插件列表选中背景。 |
| `blue` | 通用强调色、选中轮廓、选中连接线、焦点描边与滑条填充。 |
| `blue_text` | 强调文字与参数数值。 |
| `curve` | 响应曲线、活动提示与功能图标。 |
| `axis` | 未激活的轴与曲线图标。 |
| `success` | 安装、确认与保存按钮背景。 |
| `success_outline` | 成功图标、描边与成功按钮悬停背景。 |
| `success_foreground` | 安装、确认与保存等实心按钮的文字和图标；省略时默认白色。 |
| `success_text` | 成功提示文字与确认图标。 |
| `warning` | 警告、未保存状态与进行中的操作。 |
| `danger` | 错误、删除操作与危险状态图标。 |

## Lua 入口

`main.lua` 返回一个函数表。以下生命周期回调供输入处理会话使用，纯主题插件提供上一节的 `theme` 回调即可。下面以直通按钮为例：

```lua
local config

return {
    init = function(manifest, host)
        config = host.config
    end,
    reset = function(baseline, host, reason)
        -- 在这里重建状态；需要后台任务时也在这里启动。
    end,
    process = function(input, now_ms)
        if not config.enabled then
            return {}
        end
        return { buttons = input.controls.buttons }
    end,
    shutdown = function()
        -- 释放插件持有的资源。
    end,
}
```

| 回调 | 必填 | 调用时机与用途 |
| --- | --- | --- |
| `init(manifest, host)` | 是 | 会话初始化。读取声明、`host.config` 和当前语言，可等待异步操作。 |
| `reset(baseline, host, reason)` | 是 | 首次输入或输入状态变化时调用。`baseline` 与 `input` 格式相同；按下表处理状态。 |
| `process(input, now_ms)` | 是 | 计算当前输出。`now_ms` 是会话开始后的毫秒数；此函数同步执行，不能等待。 |
| `shutdown()` | 是 | 停用、断开或退出时尝试清理资源。 |
| `language_changed(language, host)` | 否 | 宿主切换语言时调用；`host.language` 已更新，可等待异步操作。不会重启会话，也不要求先收到手柄输入。 |

| `reset` 的 `reason` | 触发条件 | 状态与输出处理 |
| --- | --- | --- |
| `"session"` | 首次输入、切层或配置基线变化。 | 宿主清空旧输出；插件按 `baseline` 重建状态。 |
| `"input_changed"` | 按钮或扳机的 `pressed` 变化，或控件的局部配置来源变化。来源相同的连续模拟采样沿用原代次。 | 宿主撤销旧按钮和扳机输出，连续摇杆贡献保留到新结果到达。 |

每次 `reset` 前都会取消旧后台任务，并丢弃旧输入对应的迟到结果。需要持续运行的任务，应在 `reset` 中重新通过 `host.spawn` 启动。

## host 接口

| 字段 / 方法 | 说明 |
| --- | --- |
| `host.config` | 全局字段的生效值，按字段 ID 访问，例如 `host.config.trigger_strength`。 |
| `host.language` | 当前显示语言代码，`init` 前已提供；切换语言时在同一张 `host` 表中更新。 |
| `host.directory` | 插件实际目录，可用于读取资源或加载本地库。 |
| `host.spawn(function)` | 启动本会话的异步任务；`reset`、停用和关闭时取消。 |
| `host.sleep(ms)` | 异步等待指定毫秒数，可在后台任务和异步回调中使用，不能在 `process` 中使用。 |
| `host.request_update()` | 使用最近一次输入重新调用 `process`，无须等待新手柄报告。 |
| `host.warn(message)` | 显示警告，插件继续运行。 |
| `host.error(message)` | 抛出错误，初始化失败或停止当前插件会话，并清除该插件的输出。Lua 抛出的其他错误同样处理。 |

异步任务与回调共用会话线程。阻塞的文件、网络或 FFI 调用会阻塞该线程；`host.spawn` 不会把这些调用变成异步操作。

## 输入输出

### 输入

| 字段 | 键 | 内容 |
| --- | --- | --- |
| `input.raw.buttons` | 通用按钮名 | 原始按钮状态。例如 `north` 对应三角或 Y，`west` 对应方块或 X。 |
| `input.raw.sticks` | `left` / `right` | 原始左右摇杆位置。 |
| `input.raw.triggers` | `left` / `right` | 原始左右扳机状态。 |
| `input.controls.buttons` | 插件注册的按钮 ID | 当前映射层送给插件的逻辑按钮状态。多个绑定源先按 OR / 最大行程合并。 |
| `input.controls.sticks` | 插件注册的摇杆 ID | 当前映射层所绑定摇杆的归一化位置，位于宿主死区和曲线之前。 |
| `input.controls.triggers` | 插件注册的扳机 ID | 当前映射层所绑定扳机的实体状态，位于宿主死区、曲线和触发设置之前。 |

`input.controls.buttons[id]`、`input.controls.sticks[id]` 和 `input.controls.triggers[id]` 可附带 `config` 与 `binding_source`。`config[字段 ID]` 是当前绑定的生效局部值，`binding_source` 标识当前绑定。当前没有选中绑定时，这两个字段缺失。此结构同样用于 `reset` 的 `baseline`。

| 状态 | Lua 格式 | 取值规则 |
| --- | --- | --- |
| 按钮 / 扳机 | `{pressed = false, value = 0}` | `pressed` 是是否按下，`value` 为 `0..255` 的模拟行程；两者独立，不要用行程代替按下状态。 |
| 摇杆 | `{position = {x, y}}` | 双精度坐标，每轴 `-1..1`；X 向右为正，Y 向上为正。方形角落的长度可超过 1，不要提前裁成单位圆。 |

不支持的实体控件、未绑定的逻辑轴不会出现在表中。Lua 数组从 1 开始，例如 X 坐标是 `position[1]`。

被 Shift 消费的扳机在 `input.controls` 中为释放状态和零行程，`input.raw` 仍保留原始状态。映射开启“切层后继续输入”且目标层生效时，触发输入继续传给插件。

同一层内，每个插件摇杆或扳机轴控件只允许绑定一个实体轴，目标以插件 GUID 和控件 ID 标识。含局部字段的插件按钮由最早触发且仍有效的绑定控制，同一帧按物理输入顺序决胜，释放后交给下一条仍有效的绑定。扳机的非零模拟行程视为有效输入，即使 `pressed` 为 `false`，同样适用于扳机映射到插件按钮的情况。

### 输出

`process` 返回本次完整输出，以插件注册的 ID 为键：

| 类别 | Lua 格式 | 合并规则 |
| --- | --- | --- |
| 按钮 | `buttons = {passthrough = {pressed = true, value = 255}}` | 与正常映射输出按 OR / 最大行程合并；含局部字段的插件仅将贡献回填到当前控制绑定。 |
| 摇杆叠加 | `sticks = {stick = {position = {dx, dy}, mix = "add"}}` | 只返回插件的增量。宿主把增量加到实体坐标后应用当前层的摇杆设置。省略 `mix` 表示叠加。 |
| 摇杆替换 | `sticks = {stick = {position = {x, y}, mix = "replace"}}` | 以插件提供的完整坐标作为宿主摇杆处理的输入，适合滤波。新结果到达前保留上次提供的坐标。 |
| 扳机 | `triggers = {trigger = {delta = 20}}` | 常规叠加只返回行程增量。宿主合并后将行程限制到 `0..255`，再应用当前层的扳机设置。插件主动生成行程时可提供 `value` 作为叠加前的最小行程，独立的 `pressed` 按 OR 合并。 |

只处理已绑定的控件。未返回的项会撤销该项插件输出，返回 `{}` 撤销全部插件输出。插件输出不会写回 `input`，普通按钮也不会因此自动生成扳机行程。

摇杆边界和整数编码由宿主完成，DualSense 使用 8 位、Xbox 保留 16 位精度。

## 在线发布

在 `online_repo.yaml` 中添加一项。名称、简介和默认语言的写法与插件声明相同：

```yaml
- id: passthrough_example
  guid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e
  version: "0.1.0"
  author: author
  default_language: en
  license: MIT
  name:
    en: Passthrough Example
    zh-hans: 直通示例
  description:
    en: Forwards abstract input unchanged. Modify the source code to add processing logic.
    zh-hans: 原样传递抽象输入，可修改源码添加处理逻辑。
  download_url: https://example.com/passthrough_example/manifest.yaml
```

| 字段 / 项目 | 规则 |
| --- | --- |
| 必填字段 | `id`、`guid`、`name`、`version`、`download_url`。`default_language` 默认 `en`，`author` 和 `description` 可省略。 |
| `license` | 可选字符串。未安装插件的详情优先显示此值，缺失时使用已读取的 `manifest.yaml` 声明。 |
| `guid` / `version` | 必须与下载到的 `manifest.yaml` 一致；GUID 不区分大小写，版本文本须完全一致。 |
| `download_url` | 指向 `manifest.yaml` 的 HTTP(S) 地址。其他文件按 `files` 列表，从同一 URL 目录下载。 |
| 在线预览 | 清单返回后立即显示列表和简介，再逐项补齐 `download_url` 指向的声明能力及可选 `logo`。预览最多并发 8 个请求，能力请求优先排队，单个插件的图标在其能力返回后加载；会话内按 GUID、版本和声明地址复用成功预览。PNG 使用声明中的相对路径，从同一 URL 目录读取，最大宽高为 4096 像素；缺失或读取失败时显示通用图标。预览只读取声明和 PNG，不下载配置、脚本或原生库，不注册或运行插件。 |
| 文件清单 | 安装只复制 `manifest.yaml` 和 `files` 中的文件，不递归复制目录。缺少清单中的文件会使安装失败。 |
| 更新 | 保持 GUID 不变，修改版本并同步清单。更新失败会恢复旧目录；在线更新不覆盖本地安装的同一 GUID。 |

## 调试与运行限制

| 项目 | 说明 |
| --- | --- |
| 本地测试 | 将插件放在 `EXE同级/plugins/offline/<插件目录>/`，或在插件管理页选择 `manifest.yaml` 安装。在线安装使用 `plugins/online/`。新安装插件默认停用。 |
| 绑定方式 | 按钮映射选择插件按钮；摇杆、扳机在“附加插件”中选择。宿主保存插件 GUID 和控件 ID。 |
| 修改生效 | 修改声明后重启宿主；修改脚本后停用再启用。配置通过界面保存后直接生效。 |
| Lua 版本 | LuaJIT 2.1 / Lua 5.1，默认开启 JIT。 |
| 模块与依赖 | 支持 `require`、FFI 和本地 C 模块。Lua 模块使用插件目录内的 `?.lua`、`?/init.lua`，C 模块使用 `?.dll`；依赖均须列入 `files`。 |
| DLL | 使用 Windows x64 和宿主 LuaJIT ABI。宿主静态集成 LuaJIT，不提供独立 `lua51.dll`。 |
| 会话 | 每个活动设备的每个插件有独立进程和 Lua VM；同一插件注册的控件共用会话。插件与宿主权限相同，独立进程用于回收和故障隔离。 |
| 时间限制 | 初始化最多 60 秒，运行中的处理和管道操作限时 2 秒；退出宽限为 200 毫秒。 |
| 空闲更新 | 无实体报告且没有待处理请求时，宿主约每 100 毫秒请求处理。需要更短间隔时使用 `host.sleep` 和 `host.request_update`。 |
| 故障处理 | 出错或无响应时停止该插件会话并清除其输出，其他插件和正常映射输出继续工作。失败会话不会逐帧自动重启，可重新接管设备或重启宿主。 |

数据类型的完整定义见 [padnorm-plugin-api](../../crates/padnorm-plugin-api/src/lib.rs)。
