# 插件注册与适配

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

只允许修改目录树

```text
PadNorm/
├── Cargo.toml                         工作区成员与公共依赖，含 ureq 在线清单请求
├── crates/
│   ├── fs-kit/                       文件读写、条件替换、目录替换与中断恢复、目录边界检查、监视与同步等待
│   ├── padnorm-gamepad/src/
│   │   ├── controls.rs                普通按钮、扳机和触摸板动作与插件控件身份的对应关系
│   │   ├── inputs.rs                  映射与插件原始帧共用的实体按键和触摸板动作判定
│   │   └── models.rs                  由实体输入能力枚举插件原始帧与配置表单共用的按键来源
│   ├── padnorm-message/               宿主内核、私有工作进程协议与显示出口共用的消息标识和参数
│   ├── padnorm-i18n/                  前端的插件界面文案与结构化诊断渲染
│   ├── padnorm-theme/src/lib.rs        共享默认配色、圆角、动效与排版，合并插件提供的颜色、圆角、动效与字体族
│   ├── padnorm-platform/             编译期选择宿主需要的原生服务
│   ├── padnorm-windows-support/src/
│   │   ├── process.rs               工作进程命名管道、后台启动和退出回收，测试进程探测由对应 tests/src/process_test.rs 提供
│   │   └── wait.rs                  设备及插件共用的原生唤醒事件
│   ├── padnorm-gui/src/ui/
│   │   ├── configuration.rs            从 EXE 同级 config/gui.yaml 读取和保存所选插件主题等界面设置
│   │   ├── dialog.rs                  平台文件选择的本地化选项，含本地插件清单入口
│   │   ├── display.rs                 从统一出口接收插件状态、诊断及通知，按当前语言选择插件声明译文与通知文案
│   │   ├── theme.rs                   加载主题并订阅 Lua 会话的刷新通知，区分主题切换和内容更新，将完整主题映射到 Iced 控件和 SVG 样式
│   │   ├── assets/
│   │   │   ├── action/Vector/
│   │   │   │   ├── plus.svg           安装图标，直接取自Pen
│   │   │   │   ├── check.svg          设置保存图标，直接取自Pen
│   │   │   │   ├── rotate-ccw.svg     设置撤销重载图标，直接取自Pen
│   │   │   │   ├── download.svg       在线插件下载图标，与Pen使用同一Lucide轮廓
│   │   │   │   ├── refresh-cw.svg     仓库检查更新图标，直接取自Pen
│   │   │   │   └── trash.svg          配置删除、插件卸载与仓库移除共用的垃圾桶图标
│   │   │   ├── navigation/Vector/
│   │   │   │   ├── layers.svg         全局配置图标，直接取自Pen
│   │   │   │   ├── arrow-down-wide-narrow.svg  插件排序图标，直接取自Pen
│   │   │   │   └── plugin.svg         通用插件类型图标
│   │   │   └── status/Vector/
│   │   │       ├── shield-check.svg   官方来源标记图标，直接取自Pen
│   │   │       ├── shield-alert.svg   第三方仓库提示图标，直接取自Pen
│   │   │       ├── circle-x.svg       错误诊断图标，直接取自Pen
│   │   │       ├── circle-check.svg   接入状态图标，直接取自Pen
│   │   │       └── info.svg           详情提示图标，直接取自Pen
│   │   └── pages/
│   │       ├── main.rs                校验在线预览图标的 PNG 格式与尺寸，解码并缓存可显示结果，过滤过期结果
│   │       ├── plugin/
│   │       │   ├── mod.rs             插件页面与配置表单的模块声明及导出
│   │       │   ├── configuration.rs   全局与局部共用的多语言配置表单，含开关、单独或并排滑块及按实机或预览能力选择和清空按钮、扳机与触摸板动作
│   │       │   ├── images.rs          校验本地图片路径，读取插件 PNG 并调用通用控件包解码、复用图片句柄并记录图标警告
│   │       │   ├── state/
│   │       │   │   ├── mod.rs          状态与消息模块声明及导出
│   │       │   │   ├── message.rs      页面事件与后台任务结果
│   │       │   │   └── page.rs         注册快照、控件图标、当前设备、配置草稿、安装启停卸载及升级
│   │       │   └── view/
│   │       │       ├── mod.rs          插件视图模块声明
│   │       │       ├── layout.rs       插件页切换与页面布局
│   │       │       ├── local.rs        本地安装项展示、分组与排序
│   │       │       ├── online.rs       在线库、断网管理、安装更新操作与预览详情
│   │       │       ├── properties.rs   本地详情、配置和诊断信息，按核心提供的控件、主题能力和会话状态渲染
│   │       │       └── components.rs   共用搜索、排序、分组标题、PNG 图标和能力控件
│   │       ├── setting/
│   │       │   ├── mod.rs             设置页模块声明与导出
│   │       │   ├── state/page.rs      仓库草稿与来源保存、主题校验和应用、宿主刷新通知合并、失败回退与外部变更合并
│   │       │   ├── view/repositories.rs 在线仓库及来源刷新状态
│   │       │   └── view/appearance.rs  界面语言、插件主题及跟随主题或指定系统字体的选择
│   │       └── mapping/
│   │           ├── view/properties.rs 五类按钮目标、使用传入注册快照生成按钮及摇杆和扳机选项的本地化标签与未加载提示、复用声明式表单的局部插件配置
│   │           └── view/icons.rs      使用传入的插件PNG句柄、内置SVG中性前景随主题刷新且保留彩色与通用SVG回退
│   ├── padnorm-plugin-api/            插件声明和宿主与 Lua 交换的数据契约
│   │   ├── Cargo.toml                 接口包元信息与Serde依赖
│   │   └── src/
│   │       ├── lib.rs                 接口模块声明和公开类型导出
│   │       ├── manifest.rs            GUID 与展示信息、多语言回退、files 与 config_file 路径、PNG 图标、控件和主题声明及控件枚举
│   │       ├── config.rs              全局和绑定配置表单、开关滑块与实体按钮选择、值校验和按字段 ID 索引的配置值
│   │       ├── input.rs               实体控件与轴身份、控件状态、按物理板和手指槽组织的触点、压力、按压和体感快照
│   │       ├── frame.rs               插件输入帧的 raw、controls 和 bindings、复位原因及按钮、摇杆和扳机的输出贡献
│   │       └── theme.rs               主题回调的可选 RGB、字体族、圆角、动效时长、周期及缓动曲线覆盖，含状态色、映射连接线、提示图标和主手柄前景、光晕、选区填充与流光色
│   └── padnorm-core/                  核心库包的宿主插件实现
│       └── src/
│           ├── lib.rs                         导出宿主plugins模块
│           ├── integrations/
│           │   ├── mod.rs                     宿主适配模块的声明
│           │   ├── errors.rs                  将文件、路径和其他 I/O 错误转换为结构化诊断
│           │   └── output.rs                  对前端 crate 公开插件状态和结构化诊断，由调用方传入事件出口
│           ├── settings/
│           │   ├── mod.rs                     设置与映射配置模型的声明和导出
│           │   ├── configuration.rs           核心设置的 YAML 模型和校验、系统语言和插件语言切换通知
│           │   └── profile.rs                 各型号共用的四层映射 YAML、插件轴唯一性校验与局部插件配置逐项恢复
│           ├── files/
│           │   ├── mod.rs                     核心配置持久化入口，文件读写直接调用 fs-kit 包
│           │   ├── background.rs              管理后台保存生命周期，将失败投递给调用方提供的出口
│           │   ├── store.rs                   核心设置的合并保存与缓存刷新
│           │   ├── catalog.rs                 按型号管理配置快照、导入导出与保存冲突检查
│           │   └── catalog/
│           │       └── watch.rs               从 fs-kit 接收目录通知，经统一显示出口发布已应用的核心配置快照
│           ├── app.rs                         隐藏插件工作进程分派，向前端回调提供核心会话和退出回执
│           ├── plugins/
│           │   ├── mod.rs                      插件模块声明与统一入口
│           │   ├── registry.rs                 扫描前恢复未完成的目录替换、阻止处于替换或回滚中的插件启动、报告已提交目录的清理警告、分类扫描、按来源与 GUID 定位安装项、保留未替换目录的 GUID 归属、复用未变清单实例、按目录保存分级诊断、构建注册快照和控件索引、判定启用与输入会话需求、解析全局配置、统一校验控件和主题引用 PluginItemRef 并将 GUID 转为小写
│           │   ├── preferences.rs              按 GUID 读取启用状态和使用时间，逐项修复全局与局部配置值
│           │   ├── manifest.rs                 本地与在线清单的映射和主题能力、设备会话需求、声明校验的字段诊断及相对路径校验
│           │   ├── protocol.rs                 宿主和工作进程间的输入帧、曲线、主题刷新与求值结果、全局配置值与结构化错误，复位判断使用的来源表仅留在宿主
│           │   ├── manager.rs                 EXE同级config/plugins.yaml按GUID保存启停、使用时间及全局配置覆盖值并发布、安装目录的配置仅提供声明及默认值、offline与online统一仅复制manifest及files清单、覆盖时核对来源、GUID和插件ID，本地允许任意版本、调用 fs-kit 暂存后停止输入和主题进程、校验注册和保存偏好、提交后报告清理警告、回滚失败时暂停对应插件并在恢复后发布快照、分类卸载
│           │   ├── repository.rs              固定官方源与第三方源配置、GitHub链接转换、并行获取并逐源发布含可选插件更新时间的YAML索引及保留结果和错误、按GUID、版本及声明地址复用已校验清单、获取预览图标的原始字节、比较点分数字版本、按清单下载资源，经 fs-kit 包写入安装前暂存目录
│           │   ├── lua.rs                     可信 LuaJIT、输入会话的 host.warn 与通用 host.error、插件模块搜索路径和按 DLL_EXTENSION 选择本地库后缀、host.config 全局值与 input.bindings 局部绑定、稳定的 host.curves 函数和当前曲线、语言变化回调、主题求值和 host.request_theme_update 通知、返回值转换与异步任务取消
│           │   ├── runtime.rs                 按清单实例保留输入会话与输出并跟随索引变动，通知映射器撤销已退出的会话，替换目录后重建会话，仅对全局配置变化的插件原地重新 Init，分开处理主题刷新通知与输入会话的设备唤醒、警告和语言订阅，维护超时、输入调度、复位、诊断、工作进程连接与回收
│           │   └── worker.rs                  同EXE隐藏入口，通过平台端点连接宿主，在LocalSet执行Lua回调并在常驻主题会话中重复求值，记录Lua计时起点，按序应答输入及转发主动重算通知
│           └── mapping/
│               └── gamepad/
│                   ├── target.rs                  五类绑定目标与抽象按键身份
│                   ├── mapper/
│                   │   ├── mod.rs                 手柄映射模块声明与导出
│                   │   ├── mapping.rs             抽象输入、Shift 与插件映射结果合并、按物理板及活动区域决定触点直通
│                   │   └── contributions.rs       按层预解析插件绑定与按键分组，输入帧与异步贡献共用绑定，按采样共享含触点和体感的原始输入，提供曲线前的轴输入、曲线、按键归属与局部参数
│                   └── controls/axes.rs           摇杆和扳机校验、响应预览、轴插件绑定与贡献处理
├── docs/plugins/                      LuaJIT SDK 的可分发内容
│   ├── README.md                      开发、调试与发布说明
│   ├── .luarc.json                    LuaLS 的 LuaJIT 运行时配置
│   ├── types/padnorm.lua              Lua 插件契约的编辑器类型声明
│   └── example/                      包含清单、配置和入口的摇杆缩放模板
└── plugins/                           第三方子模块，不承载宿主注册逻辑
    └── <插件目录>/                     外置插件子模块；目录名不参与身份
        ├── manifest.yaml              必填插件GUID、插件及控件ID和名称、可选展示版本作者许可证及简介、PNG logo及控件图标路径
        ├── README.md                  插件声明项、输入输出、参数与使用说明
        └── main.lua                   外置入口；按需随附Lua模块、原生库与资源

EXE同级/
└── plugins/                           运行时插件库，仅扫描 offline 和 online 的直属插件目录
    ├── .fs-kit/<来源>/                分来源保存替换锁、暂存目录、原名备份和提交标记，不参与注册
    ├── offline/                       本地文件安装及手动放入的插件，由本地插件库管理
    │   └── <插件目录>/                 manifest.yaml、main.lua及随附配置和图片
    └── online/                        在线下载安装及更新的插件，由在线插件库管理
        └── <插件目录>/                 完整下载目录；移除来源或断网后仍可启停和卸载
```

只允许修改目录树
