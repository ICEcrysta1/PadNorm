# 插件注册与适配

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

`plugins/` 存放独立的第三方 Git 子模块及主仓库维护的普通目录示例；`crates/padnorm-plugin-api/` 提供统一对接契约。插件不得依赖 `padnorm`、引用 `src/` 文件或自行复制接口类型。设备报告、映射目标、Shift 层、输出归并和设备资源仍归核心管理。

根 Cargo workspace 包含主程序和接口包，排除整个 `plugins/` 目录。接口包只依赖 Serde。主程序启动时读取 EXE 同级插件目录的声明，会话运行时加载外置 `main.lua`；修改插件后重启生效，无须重新编译。接口与使用说明见 `docs/plugins/README.md`。

```text
Vision_output/
├── Cargo.toml                         主程序与共享接口包的workspace及依赖、ureq在线清单请求
├── config/
│   └── settings.yaml                  全局设置模板，包含第三方在线仓库地址和启停配置
├── crates/
│   └── padnorm-plugin-api/            主程序与第三方插件共同依赖的独立接口包
│       ├── Cargo.toml                 接口包元信息与Serde依赖
│       └── src/
│           └── lib.rs                 抽象控件、摇杆与扳机共用的轴身份及按轴组织的原始输入帧、主题能力声明及含成功警告危险的背景描边前景及文字色、映射连接线和按钮提示图标及主手柄独立前景色及内外光晕与动态流光色的RGB颜色表、必填固定GUID及可选版本作者许可证简介、统一语言映射的插件名称与简介及默认语言回退、服务器无关的files相对文件列表及配置路径和开关滑块与手柄按钮声明、PNG图标声明、带插件GUID的分级诊断、逻辑输入和输出贡献共用的控件表、输入帧与内置Processor的配置校验、处理及复位契约
├── src/
│   ├── lib.rs                         导出宿主plugins模块
│   ├── paths.rs                       构建与宿主共用相对路径检查，线上声明验语法，本地操作逐段拒绝链接及Windows重解析点并校验目录边界
│   ├── settings/
│   │   ├── mod.rs                     全局设置及主题引用的合并保存与清理
│   │   ├── file.rs                    插件、全局设置与映射共用的写盘入口
│   │   ├── profile.rs                 四层映射 YAML、校验插件轴唯一性与局部插件配置
│   │   └── catalog.rs                 按型号管理配置快照、保存冲突检查、设备与界面共用的目录监视
│   ├── app.rs                         系统语言错误回退、隐藏插件工作进程分派、应用配置语言后启动窗口及后台加载插件声明
│   ├── plugins.rs                     offline与online分类扫描及失败条目、独立声明及相对文件路径校验、GUID校验及跨来源冲突与刷新归属、目录条目、后台扫描及发布不可变注册快照、会话共享清单、已启用主题枚举及解析、按当前界面语言选择插件条目名称、按目录读取声明式配置与logo及共用PNG像素转换、自持GUID与控件ID的引用及显式注册快照查询、宿主与子进程之间的启动、重配、输入、重算通知和关闭消息
│   ├── plugins/
│   │   ├── manager.rs                 EXE同级config/plugins.yaml按GUID保存启停、使用时间及全局配置覆盖值并发布、安装目录的配置仅提供声明及默认值、offline与online统一仅复制manifest及files清单、拒绝跨来源覆盖、分类卸载及更新回滚和列表刷新、停用或卸载后清理所选主题
│   │   ├── repository.rs              固定官方源与第三方源配置、GitHub链接转换、并行获取并逐源发布YAML索引及保留结果和错误、分阶段加载独立的声明能力与PNG只读预览且不注册或执行插件、按GUID、版本及声明地址复用已校验预览、按manifest相对files列表下载且不绑定服务器
│   │   ├── lua.rs                     可信LuaJIT、host.warn/error、私有模块路径、host.config全局值与逻辑控件config局部值、Init建立稳定host.curves函数、Process更新当前曲线数据、host.language与可选language_changed回调、独立theme回调、返回值转换与异步任务取消
│   │   ├── runtime.rs                 维护插件会话相位、超时、待处理输入与输出有效期，按GUID与静态配置重用或重新Init，统一判定复位及调度定时和主动重算，分流诊断并回收进程
│   │   └── worker.rs                  同EXE隐藏入口，在LocalSet执行Lua回调与独立主题求值，记录Lua计时起点，按序应答输入及转发主动重算通知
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
│   │       │   ├── mod.rs             仅offline插件分组及筛选、按ID和本地化名称搜索、共用本地与在线搜索控件和匹配规则、最近使用排序、共用PNG logo及ID卡片、来源作者许可证GUID及能力详情布局、按注册快照维护映射按钮图标、缓存在线预览图标、后台安装启停卸载及在线安装更新分派、维护配置草稿和当前连接型号
│   │       │   ├── configuration.rs   共用声明式配置表单，按多语言字段声明生成开关、单独或并排滑块和指定型号的手柄按钮选择
│   │       │   └── online.rs          在线清单及仅online安装项展示、断网保留管理、按来源与GUID选择及安装后详情归属、未安装插件声明图标与能力预览及读取失败提示、搜索筛选、版本与检查时间及下载状态和详情
│   │       ├── setting/
│   │       │   └── mod.rs             在线仓库与界面语言及主题草稿、增删启停、统一保存应用及撤销重载和恢复默认、保存后即时语言及配色切换、不可用主题回退默认及过期结果校验与插件语言通知、向共享在线目录提供已应用来源并展示目录及刷新状态
│   │       └── button_mapping/
│   │           ├── properties.rs      五类按钮目标、使用传入注册快照生成按钮及摇杆和扳机选项的本地化标签与未加载提示、复用声明式表单的局部插件配置
│   │           └── selection.rs       使用传入的插件PNG句柄、内置SVG中性前景随主题刷新且保留彩色与通用SVG回退
│   └── mapping/
│       └── gamepad/
│           ├── target.rs                  五类绑定目标与抽象按键身份
│           ├── mapper/
│           │   ├── mod.rs                 抽象输入、Shift 与插件映射结果合并
│           │   └── contributions.rs       会话共享的插件注册快照、按采样共享原始输入、按绑定共享预解析曲线与局部参数、曲线前的轴输入、按键归属及异步贡献
│           ├── device/models.rs           实体输入能力与插件抽象控件身份
│           └── controls/axes.rs           归一化摇杆和扳机处理及轴插件绑定
└── plugins/                           第三方子模块，不承载宿主注册逻辑
    ├── README.md                      插件约定与接口文档入口
    └── <插件目录>/                     外置插件子模块；目录名不参与身份
        ├── manifest.yaml              必填插件GUID、插件及控件ID和名称、可选展示版本作者许可证及简介、PNG logo及控件图标路径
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
