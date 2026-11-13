# 插件

本目录存放第三方插件 Git 子模块，以及主仓库维护的普通目录示例 [passthrough_example](./passthrough_example/README.md)。各插件放在 `plugins/<插件名>/`，源码保持独立，不与 `src/` 耦合。

插件以独立目录分发，主程序在启动和安装、卸载后发现并读取能力声明。插件管理页的“从文件安装”选择目录内的 `manifest.yaml`，仅将该声明和 `files` 清单中的文件复制到插件库，不复制未声明文件或递归展开目录；不覆盖相同 GUID 或同名目录，需先卸载。新安装项默认停用。

统一接口位于 `crates/padnorm-plugin-api/`，插件必须遵守[插件注册与适配规范](../docs/agents/plugins.md)，不得自定义宿主对接格式。

宿主已接入通用 LuaJIT 执行环境，直通示例可作为修改源码和测试按钮注册的起点。插件声明、脚本、模块与资源均为外置文件，不编译进主程序。

每个插件目录必须包含 UTF-8 的 `manifest.yaml` 和 `main.lua`。运行时本地安装目录为 `EXE同级/plugins/offline/<插件目录>/`，在线下载目录为 `EXE同级/plugins/online/<插件目录>/`，与当前工作目录无关，目录名不必等于声明 ID。只扫描这两个分类目录，旧的平铺路径不再读取，也不自动迁移。构建不会复制任何插件或官方示例；请通过界面安装，或手动将本地插件放入 `offline/`。没有插件目录或目录为空时按未安装插件处理。声明缺失、格式无效或 GUID 重复产生 error，只拒绝对应插件，不阻止其它插件和主程序加载。跨 `offline` 与 `online` 发现相同 GUID 时，首次加载拒绝双方；刷新已有注册表时保留原插件，拒绝新的重复项，原插件不会被停止或替换。图片缺失或无法解码产生 warning，使用通用图标并继续加载。缺少入口、初始化或执行错误只停用对应插件并撤销其贡献，实体手柄和其它插件继续工作。

能力声明作为外置文件随插件分发，不写入程序二进制。手动添加、移除或修改声明后重启程序即可，无须重新编译主程序。

```yaml
id: example
guid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e
default_language: en
name:
  en: Example Plugin
  zh-hans: 示例插件
version: "0.1.0"
author: 插件作者
description:
  en: Demonstrates plugin capabilities and provides editable input processing logic.
  zh-hans: 展示插件能力并提供可修改的输入处理入口。
logo: images/logo.png
files:
  - main.lua
  - images/logo.png
  - images/action.png
sticks:
  - id: assist
    name:
      en: Assist Stick
      zh-hans: 辅助摇杆
buttons:
  - id: action
    name:
      en: Custom Action
      zh-hans: 自定义动作
    icon: images/action.png
triggers:
  - id: trigger
    name:
      en: Custom Trigger
      zh-hans: 自定义扳机
```

`id` 是插件声明中的文本标识，`name` 是显示名称。插件按 GUID 检查重复，不检查插件 ID 是否重复；同一插件的各类控件 ID 不能重复；没有注册项的类别可以省略。能力声明统一使用 `padnorm-plugin-api::Manifest` 格式，不在 Rust 源码中重复维护另一份声明表。

插件的 `name`、`description` 以及 `sticks`、`buttons`、`triggers` 内的 `name` 统一使用语言代码到文字的映射，按官方示例的展开格式书写。只支持一种语言时，仅保留该语言对应的一项；旧的字符串格式不再接受，也不自动迁移。

显示文字按“当前界面语言 → `default_language`”选择，缺失或空白的译文直接使用插件默认语言，不额外优先选择英语。`default_language` 可省略，省略时为 `en`。名称必须包含默认语言对应的非空文字，以保证回退后仍有名称；简介可省略。示例按语言代码字母顺序排版，加载器接受任意键顺序，也允许各字段只提供部分语言。保存并应用宿主语言后，列表、详情和映射选项立即使用对应译文，插件 GUID、控件 ID 和已有绑定继续作为身份依据。

在线仓库清单中的 `name`、`description` 和 `default_language` 使用相同格式。Lua 的 `init(manifest, host)` 接收声明中的语言映射，插件可通过 `host.language` 和 `manifest.default_language` 选择自身使用的文字。

`guid` 为必填的固定 GUID，格式为 `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`（十六进制），由插件作者定义并在后续版本中保持不变，用于对应在线仓库清单中的 `guid`。上例沿用官方插件示例的 GUID，新插件应生成自己的 GUID。注册和安装均按 GUID 检查重复，比较时忽略十六进制字母大小写；宿主使用小写 GUID 作为身份；安装目录冲突检查保持不变。GUID 缺失、格式无效或重复时只拒绝对应插件。

`version`、`author` 和 `description` 是可选的展示信息，省略时为空；版本文本不参与兼容性检查。详情卡片显示文本 ID，信息区显示来源、作者和完整 GUID；作者优先读取声明，在线插件未填写时使用仓库清单中的作者，均未填写时显示“未提供”。来源显示“本地”“官方”或“第三方”，已安装在线插件无法对应仓库时显示“在线”。宿主的本地列表按实际目录保留全部条目：声明缺失或损坏时仍保留目录和错误，并用目录名展示；能解析但注册失败时保留声明信息供查看。目录条目与已成功注册的能力分开枚举，注册成功不代表脚本已经运行或全局启用。运行诊断携带插件 GUID，可归入对应已注册插件，声明诊断则直接归属于目录条目。

本地和在线安装都必须在 `files` 中声明 `main.lua` 以及配置、图片、模块等所需文件；未声明的文件不会安装。每项只填写以 `/` 分隔的插件内相对文件路径，目录和通配符不会展开，不填写服务器、仓库、分支或平台信息。`manifest.yaml` 自身自动保存，无须列入 `files`；声明文件缺失或不是普通文件时安装失败并清理本次目录。本地安装不会复制指向插件目录之外的文件。在线安装读取清单里的 `download_url` 获取 manifest.yaml，再以该 URL 所在目录为根请求文件。下载仅依赖 HTTP(S)，不调用 GitHub、GitLab 或 Gitea API。绝对路径、上级目录和 Windows 路径语法会在写入前被拒绝。

在线仓库的 `online_repo.yaml` 是列表，字段使用小写；`author` 和 `description` 可以省略。例如：

```yaml
- id: example
  guid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e
  default_language: en
  name:
    en: Example Plugin
    zh-hans: 示例插件
  version: "0.1.0"
  author: 插件作者
  description:
    en: Demonstrates plugin capabilities and provides editable input processing logic.
    zh-hans: 展示插件能力并提供可修改的输入处理入口。
  download_url: https://example.com/plugins/example/manifest.yaml
```

下载的声明必须与清单中的 `guid` 和 `version` 一致，GUID 比较忽略大小写，版本文本精确匹配。更新只替换已在线安装的同一 GUID，失败时恢复旧目录和注册快照；在线库不会覆盖本地安装的同一 GUID。官方源固定启用，第三方源可在设置页添加、移除和启停，支持直接索引地址或 GitHub 仓库根链接；断网或移除来源后，已在线安装的插件仍可启停和卸载。

`logo` 是插件列表使用的 PNG 图片，控件中的 `icon` 是该控件的 PNG 图标，路径均相对插件目录。两项都可以省略；方形和矩形图片均保持宽高比，在现有图标框内居中显示，不改变按钮尺寸、命中范围或选中及待应用状态。PNG 保留原有颜色与透明度。图片在发现插件时读取一次，修改后重启生效；没有声明或图片不可用时使用通用插件图标。

按钮映射中的“插件”类型只枚举 `buttons` 声明项，显示“插件名称 / 按钮名称”。配置使用插件 GUID 和控件 ID，而非插件文本 ID、显示名称或注册顺序：

```yaml
target:
  plugin:
    plugin: 019b6bae-8fc4-49c9-aef2-2e392d022e7e
    id: action
```

未加载的插件控件不出现在可选列表中；已有配置中的按钮、摇杆和扳机引用仍按原 ID 读取和保存，仅跳过该引用的插件处理，其它映射和插件继续执行。界面将这些引用标记为“未加载”，不会删除绑定或改写成其它目标。摇杆和扳机的属性页分别从对应声明类别选择“附加插件”，不混入普通按钮列表。例如摇杆配置在原有字段旁增加：

```yaml
left_stick:
  plugin: {plugin: 019b6bae-8fc4-49c9-aef2-2e392d022e7e, id: assist}
left_trigger:
  plugin: {plugin: 019b6bae-8fc4-49c9-aef2-2e392d022e7e, id: trigger}
```

旧版按插件文本 ID 保存的绑定会保留为“未加载”，需要重新绑定为 GUID；旧版按文本 ID 保存的启停及使用时间不自动迁移。

省略 `plugin` 或设置为 `null` 表示不绑定。声明修改后重启程序；脚本修改后可停用再启用，或重启程序；宿主不会在执行中直接替换 Lua VM 内的脚本。映射配置仍沿用已有保存和热加载流程。

全局启停和最近使用时间按插件 GUID 保存在 EXE 同级的 `config/plugins.yaml`，不随手柄或映射配置切换。沿用现有目录中的插件默认启用；新安装插件默认停用。启用表示允许设备会话加载，未接管手柄时显示等待状态；最近使用时间在成功初始化会话后记录。停用立即撤销该插件贡献，保留其它插件的工作进程与状态。卸载先停止并等待对应进程回收，再删除本地副本；原始安装目录和配置中的 GUID 和控件 ID 引用保留，重新安装同一 GUID 后可恢复绑定。

## Lua 入口与异步

语言基线是 LuaJIT 2.1 / Lua 5.1，默认开启 JIT；不保证 Lua 5.4 语法兼容。支持纯 Lua `require`、FFI 和符合宿主 ABI 的 C 模块。Windows 10 1903 及以上通过程序自身 UTF-8 代码页支持中文插件路径，不修改系统区域设置。

`main.lua` 返回包含四个函数的表：

```lua
return {
    init = function(manifest, host)
        -- 初始化可等待异步宿主函数；每个活动设备的本插件只初始化一次。
    end,
    reset = function(baseline, host, reason)
        -- 旧任务已取消；按 reason 处理状态，并启动所需任务。
        -- session 重建基线；input_changed 可保留连续滤波等历史。
        host.spawn(function()
            host.sleep(100)
            host.request_update()
        end)
    end,
    process = function(input, now_ms)
        -- 只做短时计算；数组从 1 开始，返回当前全部贡献，缺失项不会沿用旧值。
        return {
            sticks = { assist = { position = {0.0, 0.0}, mix = "add" } },
            buttons = { action = { pressed = false, value = 0 } },
            triggers = { trigger = { pressed = false, value = 0, delta = 0.0 } },
        }
    end,
    shutdown = function()
        -- 尝试清理自身资源；宿主不依赖本函数成功才能回收进程。
    end,
}
```

`host.spawn(function)` 在本会话所属线程创建异步任务，`host.sleep(ms)` 在其中或异步入口中让出执行器；`host.request_update()` 使用最近输入重新调用 `process`，不必等下一份实体报告。`host.directory` 是实际插件目录，可用于定位资源及 `ffi.load(host.directory .. '/native.dll')`。`process` 是同步入口，不能在里面等待 `host.sleep`；普通阻塞文件、网络或 FFI 调用也不会因为宿主支持异步而自动变成非阻塞。

`host.warn("说明")` 报告 warning，初始化、异步任务和后续输出继续执行。`host.error("原因")` 抛出错误：初始化时拒绝加载，会话运行中撤销该插件贡献并停止会话。Lua 自身抛出的错误采用相同的 error 处理。警告和错误通过工作进程管道保留级别，界面分别显示。

`host.language` 是宿主当前实际显示的语言代码：`zh-hans`、`zh-hant`、`en`、`ja`、`ko`、`fr` 或 `de`，在 `init` 前已提供。宿主应用语言变化时，会通过现有管道更新同一张 `host` 表，并调用入口表中可选的 `language_changed(language, host)`；此时 `host.language` 已是新值。插件可在此刷新自身界面文字，不必重启会话或等待手柄输入；未提供回调时仍会更新字段。回调支持与 `init` 相同的异步宿主函数，错误沿用现有会话错误处理。

```lua
-- 可加入 main.lua 返回的入口表；初始化时仍在 init 中读取 host.language。
language_changed = function(language, host)
    -- 按 language 切换插件自身文案。
end,
```

语言来源于宿主统一配置路径应用的显示语言。在设置页“其他”分组选择界面语言并点击“保存并应用”后，宿主即时切换语言，现有插件会话也会收到更新。输入帧不重复携带语言字段。

`reset(baseline, host, reason)` 的第三个参数是共享契约 `ResetReason` 对应的字符串：

| `reason` | 触发条件与贡献处理 | 插件状态处理 |
| --- | --- | --- |
| `"session"` | 首份有效输入、切层或配置替换；清空旧贡献。新工作进程首次输入始终使用此原因，即使同时出现按键边沿 | 按 `baseline` 重建会话基线 |
| `"input_changed"` | 按钮或扳机的 `pressed` 状态变化；撤销旧按钮和扳机贡献，保留摇杆贡献直到下一份有效结果到达。仅摇杆位置或模拟行程变化不触发此复位 | 按新输入处理按下、释放等状态，可保留连续滤波等历史 |

两种复位都会作废此前代次的迟到结果，并在调用 `reset` 前取消旧异步任务。需要持续运行的后台任务应在每次 `reset` 中重新启动；保留滤波历史不代表保留旧任务。已有只声明两个参数的 Lua 函数仍可接收调用，多余参数由 Lua 忽略。停用、断开或关闭会撤销贡献、取消任务并尝试 `shutdown`。

## 输入与合并

`input.raw` 是原始抽象快照，包含 `buttons`、`sticks`、`triggers` 三张表。例如 `input.raw.buttons.north` 同时代表三角与 Y，`west` 同时代表方块与 X；缺失表示当前手柄不支持。插件不接触设备型号、原始报告和设备句柄。

`input.controls` 是当前层送给本插件的状态，用自身声明 ID 作为键。例如 `input.controls.buttons.action` 是多个绑定源经过连发、切换等行为后的 OR / 最大行程归并；摇杆和扳机使用当前层校准后的值，被 Shift 消费的扳机向逻辑输入提供释放状态和零行程。Shift 绑定启用 `pass_through_shift`（界面“切层后继续输入”，默认关闭）且其目标层当前生效时，触发输入继续交给目标层映射及对应插件。`input.raw` 仍保留原始状态。未绑定的逻辑轴不出现在输入中。插件贡献不会反灌这些逻辑输入。

- 按钮与扳机的输入是 `{pressed = bool, value = 0..255}`，两个字段相互独立。
- 摇杆是 `{position = {x, y}}`，保留双精度，X 向右、Y 向上；方形角落不提前裁为单位圆。
- 输出摇杆是 `{position = {x, y}, mix = "add" | "replace"}`。`mix` 省略时默认为 `"add"`：`position` 表示叠加到当前主体校准结果的增量；直通示例返回零增量，原行为保持不变。
- `mix = "replace"` 时，`position` 表示插件计算后的目标位置，直接替换主体摇杆位置。滤波等输入变换应返回处理后的坐标并使用此模式，避免将基于旧输入计算的差值叠加到新输入。新输入到达、插件尚未回复时保持上一份有效替换位置；量化方式由替换后的坐标及边界决定，不继承实体输入的量化方式。
- 两种摇杆模式均由宿主统一限制边界、量化；DualSense 使用 8 位，Xbox 保留 16 位精度。缺失的摇杆输出项会撤销该项贡献，恢复主体输出；`"replace"` 模式返回 `{0.0, 0.0}` 表示输出中心位置。
- 输出按钮与绑定源的正常输出按 OR / 最大行程合并，贡献作用于绑定的原始按键位置。一个注册按钮绑定多个源时，输入先归并，贡献分别返回这些源位置。
- 输出扳机的 `value` 与主体取最大值，然后加 `delta` 并限制到 0..255，`pressed` 按 OR 合并。普通按钮不可借此隐式生成数字触发行程。
- 仅已绑定的声明项参与实际输出；每次结果是完整帧，返回 `{}` 即撤销全部贡献。Lua 返回类型在转换处处理一次，数值范围由最终轴编码处理。

## 声明式配置

插件在 `manifest.yaml` 中用 `config: config.yaml` 指定配置文件，也可以使用 `config: settings/options.yaml` 等插件目录内相对路径。本地和在线安装都须把该文件加入 `files`。宿主不推测文件名，不读取第三方插件的私有配置格式；未声明 `config` 时不显示配置区。旧格式的适配由插件作者负责，宿主不提供迁移。

配置文件同时声明控件及当前值，字段顺序就是右侧栏的展示顺序：

```yaml
fields:
  - id: enabled
    name:
      en: Enable processing
      zh-hans: 启用处理
    description:
      en: When disabled, this plugin produces no output.
      zh-hans: 关闭后，插件不再提交输出。
    type: toggle
    value: true
  - id: strength
    name:
      en: Strength
      zh-hans: 强度
    type: slider
    min: 0
    max: 100
    step: 1
    unit: "%"
    value: 5
  - id: activation
    name:
      en: Activation button
      zh-hans: 启用按钮
    type: button
    value: {button: south}
```

配置项的 `name` 和 `description` 与插件展示文字使用相同的语言映射格式，默认语言沿用 `manifest.yaml` 的 `default_language`，无需在配置文件中重复声明。例如：

```yaml
fields:
  - id: enabled
    type: toggle
    value: true
    name:
      en: Enable processing
      zh-hans: 启用处理
    description:
      en: When disabled, this plugin produces no output.
      zh-hans: 关闭后，插件不再提交输出。
```

显示时同样按“当前界面语言 → 插件默认语言”回退，名称须提供默认语言的非空译文；当前语言和默认语言均无说明时不显示说明。切换宿主语言立即更新配置项文案，未保存的值仍保留；保存配置会保留全部译文。语言键顺序任意，译文必须填写字符串，暂未翻译的语言直接省略，不要留空键（如 `en:`，YAML 会将其解析为 `null`）。

`id` 在配置内唯一，始终作为传给 Lua 的字段键，不随语言变化；`description` 可以省略。滑块 `min < max`，`step` 为范围内正数，`value` 在范围内，`unit` 可省略。按钮值使用共享 `Control` 身份，例如 `{button: north}` 或 `{trigger: left}`，未设置时为 `null`。只允许实体手柄按钮和扳机，不接受摇杆、插件控件、键鼠或系统 Shift。候选来自当前选中且实际连接手柄的能力表，名称和图标使用该型号的素材，保存的值仍与品牌无关。不支持的既有按钮保留并提示，不自动替换。

在插件详情中编辑后点击“保存配置”，宿主更新声明文件中的当前值并重建对应插件会话；其他插件保持运行。保存会重新序列化 YAML，不保留注释和原排版；检测到外部修改时拒绝覆盖。插件在 `init(manifest, host)` 中读取 `host.config.enabled`、`host.config.strength` 等字段值；按钮值为 `{button = "south"}` 或 `{trigger = "left"}`，可用来索引 `input.raw.buttons` 或 `input.raw.triggers`。宿主只负责通用编辑及传值，参数的处理语义由插件实现。

完整可运行示例见 [passthrough_example/config.yaml](passthrough_example/config.yaml) 和 [main.lua](passthrough_example/main.lua)。

## 工作进程与恢复

每个活动设备的每个插件拥有独立工作进程和 VM，插件内的多个注册控件共用会话。进程复用当前 EXE 的隐藏入口，不启动 GUI、不接管设备，使用私有有界管道传递数据；插件 `print` 和标准输出不会污染通信。

工作进程启动及初始化使用 60 秒截止时间，管道连接和运行中的单次处理仍使用 2 秒截止时间。初始化期间只保留最新输入快照，不向插件积压报告；就绪后立即以最新快照进行会话复位并开始处理，初始化前的按下/释放不重放。物理报告暂停时，各插件在自己没有待处理请求且距上次投递满 100ms 后独立请求处理，不等待其它插件。异步结果、界面停用及应用退出均使用同一事件唤醒设备线程。输入或结果过载、Lua 错误、进程退出及无响应会撤销该插件贡献，保留主体输入和其它有效插件；运行中的入口仍应保持简短。退出先尝试正常停止，200ms 宽限后回收工作进程；宿主异常退出时 Windows Job 也会回收所属插件。失败会话不会逐帧自动重启，可重新接管设备或重启程序恢复。

插件是与宿主同权限的可信本地代码，开放标准库、FFI 和原生模块。独立进程用于回收 JIT 紧循环或阻塞原生调用，不是权限沙箱，也不能回滚脚本已产生的文件和网络副作用。

插件作者负责分发依赖。纯 Lua 模块从插件私有 `?.lua`、`?/init.lua` 查找，C 模块从插件 `?.dll` 查找；DLL 还需匹配 Windows x64、Lua 5.1 / 本宿主 LuaJIT ABI 和对应依赖。宿主静态集成通用 LuaJIT 引擎，不自带 `lua51.dll`，不能直接使用任意依赖另一套 Lua DLL 的预编译模块；优先使用纯 Lua 或 FFI，原生模块须针对分发环境构建和验证。不提供包管理或依赖下载。
