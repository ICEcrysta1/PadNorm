# 插件注册与适配

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

`plugins/` 存放独立的第三方 Git 子模块及主仓库维护的普通目录示例；`crates/padnorm-plugin-api/` 提供统一对接契约。插件不得依赖 `padnorm`、引用 `src/` 文件或自行复制接口类型。设备报告、映射目标、Shift 层、输出归并和设备资源仍归核心管理。

根 Cargo workspace 包含主程序和接口包，排除整个 `plugins/` 目录。接口包只依赖 Serde。主程序启动时读取 EXE 同级插件目录的声明，会话运行时加载外置 `main.lua`；修改插件后重启生效，无须重新编译。接口与使用说明见 `plugins/README.md`。

```text
Vision_output/
├── Cargo.toml                         主程序与共享接口包的workspace及依赖、ureq在线清单请求
├── config/
│   └── settings.yaml                  全局设置模板，包含第三方在线仓库地址和启停配置
├── crates/
│   └── padnorm-plugin-api/            主程序与第三方插件共同依赖的独立接口包
│       ├── Cargo.toml                 接口包元信息与Serde依赖
│       └── src/
│           └── lib.rs                 抽象控件、主题能力声明及含实心按钮及映射连接线和按钮提示图标及主手柄独立前景色及内外光晕与动态流光色的RGB颜色表、必填固定GUID及可选版本作者简介、统一语言映射的名称与简介及默认语言回退、服务器无关的files相对文件列表及配置路径和开关滑块与手柄按钮声明、PNG图标声明、带插件GUID的分级诊断、输入输出帧与内置Processor契约
├── src/
│   ├── lib.rs                         导出宿主plugins模块
│   ├── settings.rs                    全局设置及主题引用的内存合并保存、清除不可用主题且保留其它配置、插件与映射配置共用save_file写盘入口且串行完成原文校验和替换
│   ├── app.rs                         系统语言错误回退、隐藏插件工作进程分派、应用配置语言后加载声明与窗口
│   ├── plugins.rs                     offline与online分类扫描及失败条目、独立声明及相对文件路径校验、GUID校验及跨来源冲突与刷新归属、可发布注册快照与已启用主题枚举及解析、按当前界面语言选择插件及控件文字、按目录读取声明式配置与logo及共用PNG像素转换、GUID与控件ID引用及失效引用及管道消息
│   ├── plugins/
│   │   ├── manager.rs                 EXE同级config/plugins.yaml按GUID保存启停、使用时间及全局配置覆盖值并发布、安装目录的配置仅提供声明及默认值、offline与online统一仅复制manifest及files清单、拒绝跨来源覆盖、分类卸载及更新回滚和列表刷新、停用或卸载后清理所选主题
│   │   ├── repository.rs              固定官方源与第三方源配置、GitHub链接转换、并行获取并逐源发布YAML清单及保留结果和错误、分阶段限并发补齐声明能力和PNG的只读预览及按版本复用成功结果且不注册或执行插件、按manifest相对files列表下载且不绑定服务器
│   │   ├── lua.rs                     可信LuaJIT、host.warn/error、私有模块路径、host.config当前值、host.language与可选language_changed回调、独立theme回调、返回值转换与异步任务取消
│   │   ├── runtime.rs                 非阻塞会话及运行状态、按GUID和配置值重用工作进程、订阅宿主显示语言并通过管道推送、初始化60秒及就绪后投递最新快照、独立启停与等待回收、主题求值复用工作进程与超时回收、分级诊断和运行超时撤销
│   │   └── worker.rs                  同EXE隐藏入口、Tokio LocalSet会话、显示及宿主诊断语言同步与回调分派、依赖错误原样转发、独立主题求值与异步重算
│   ├── devices/
│   │   └── gamepad/
│   │       └── mod.rs                 型号能力注册表与实体控件的抽象身份枚举
│   ├── ui/
│   │   ├── assets/
│   │   │   ├── plus.svg               安装图标，直接取自Pen
│   │   │   ├── check.svg              设置保存图标，直接取自Pen
│   │   │   ├── rotate-ccw.svg         设置撤销重载图标，直接取自Pen
│   │   │   ├── layers.svg             全局配置图标，直接取自Pen
│   │   │   ├── shield-check.svg       官方来源标记图标，直接取自Pen
│   │   │   ├── shield-alert.svg       第三方仓库提示图标，直接取自Pen
│   │   │   ├── download.svg           在线插件下载图标，与Pen使用同一Lucide轮廓
│   │   │   ├── refresh-cw.svg         仓库检查更新图标，直接取自Pen
│   │   │   ├── circle-x.svg           错误诊断图标，直接取自Pen
│   │   │   ├── circle-check.svg       接入状态图标，直接取自Pen
│   │   │   ├── info.svg               详情提示图标，直接取自Pen
│   │   │   ├── trash.svg              配置删除、插件卸载与仓库移除共用的垃圾桶图标
│   │   │   ├── arrow-down-wide-narrow.svg  最近使用排序图标，直接取自Pen
│   │   │   └── plugin.svg             通用插件类型图标
│   │   └── pages/
│   │       ├── plugin/
│   │       │   ├── mod.rs             仅offline插件分组及筛选、按ID和本地化名称搜索、共用本地与在线搜索控件和匹配规则、最近使用排序、共用PNG logo及ID卡片和能力详情布局、在线预览图标缓存、来源作者GUID及主题能力详情、后台安装启停卸载及在线安装更新分派、维护配置草稿和当前连接型号
│   │       │   ├── configuration.rs   共用声明式配置表单，按多语言字段声明生成开关、滑块和指定型号的手柄按钮选择
│   │       │   └── online.rs          在线清单及仅online安装项展示、断网保留管理、按来源与GUID选择及安装后详情归属、未安装插件声明图标与能力预览及读取失败提示、搜索筛选、版本与检查时间及下载状态和详情
│   │       ├── setting/
│   │       │   └── mod.rs             在线仓库与界面语言及主题草稿、增删启停、统一保存应用及撤销重载和恢复默认、保存后即时语言及配色切换、不可用主题回退默认及过期结果校验与插件语言通知、后台流式刷新清单及逐项预览与来源状态
│   │       └── button_mapping/
│   │           ├── properties.rs      五类按钮目标、随注册快照刷新的按钮及摇杆和扳机插件选项、复用声明式表单的局部插件配置
│   │           └── selection.rs       插件按钮显示名称、随注册快照失效的PNG图标缓存、内置SVG中性前景随主题刷新且保留彩色与通用SVG回退
│   └── mapping/
│       ├── mod.rs                     五类目标、失效插件绑定跳过、按Shift生成逻辑输入、切层复位、局部插件按键优先权与摇杆原始向量合并及参数迟滞、插件贡献重新合并
│       ├── profile.rs                 统一四层配置解析与读写、按协议分发编辑访问、按映射位置合并局部插件覆盖值
│       ├── config.rs                  按型号配置快照、保存冲突检查、配置管理及热加载
│       ├── axes.rs                    共用坐标解码、轴插件绑定、摇杆叠加或替换、替换坐标独立量化与最终协议编码
│       ├── dualsense/
│       │   └── buttons.rs             DS与Edge按键身份转换、型号能力过滤与输入快照适配
│       └── xbox/
│           └── buttons.rs             Xbox按键身份转换、原生16位摇杆与扳机状态适配
└── plugins/                           第三方子模块和独立示例，不承载宿主注册逻辑
    ├── README.md                      插件约定与接口文档入口
    ├── passthrough_example/           主仓库维护的普通Lua直通示例，不使用子模块
    │   ├── manifest.yaml              在线仓库对应的固定GUID、默认英语及七种语言的名称与简介、直通控件、PNG logo及控件图标的外置声明
    │   ├── config.yaml                声明式开关、百分比滑块和抽象手柄按钮选择及默认值，名称和说明提供七种语言
    │   ├── icon.png                   从现有plugin.svg导出的独立PNG示例，供logo及按钮共用
    │   ├── main.lua                   抽象输入直通，process_button/stick/trigger为源码修改入口
    │   └── README.md                  安装、绑定和扩展示例说明
    └── <插件目录>/                     外置插件子模块；目录名不参与身份
        ├── manifest.yaml              必填插件GUID、插件及控件ID和名称、可选展示版本作者及简介、PNG logo及控件图标路径
        ├── README.md                  插件声明项、输入输出、参数与使用说明
        └── main.lua                   外置入口；按需随附Lua模块、原生库与资源

EXE同级/
└── plugins/                           运行时插件库，仅扫描两个分类，不读取或迁移旧平铺路径
    ├── offline/                       本地文件安装及手动放入的插件，由本地插件库管理
    │   └── <插件目录>/                 manifest.yaml、main.lua及随附配置和图片
    └── online/                        在线下载安装及更新的插件，由在线插件库管理
        └── <插件目录>/                 完整下载目录；移除来源或断网后仍可启停和卸载
```

只允许修改目录树
