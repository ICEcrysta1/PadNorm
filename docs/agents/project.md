# 工程与资源

路径相对仓库根目录。返回[项目目录](./index.md)。

本文件记录 `PadNorm` 的根目录结构、运行依赖和本地资源边界。

## 目录与职责

```text
Vision_output/
├── AGENTS.md                           智能体工作规则、代码准则与文档维护约定
├── .gitattributes                      Git 文本文件换行规则，统一使用 LF
├── .cargo/config.toml                  Cargo成品与编译缓存目录、LLVM-MinGW编译工具
├── rust-toolchain.toml                 固定GNULLVM Rust工具链
├── .gitignore                          本地环境、缓存、构建产物、本地图像与插件目录的忽略规则
├── Cargo.toml                          主程序版本及UI显示版本的唯一来源、接口workspace、Iced/HID、LuaJIT和异步管道及ureq在线清单依赖
├── Cargo.lock                          Rust 依赖版本锁定
├── clippy.toml                         文案、主题、公共控件、图像句柄、便携路径、文本读写、后台任务、通知、原生输入及抽象控件读写入口约束
├── deny.toml                           Rust 依赖的安全公告、版本、许可证和来源检查
├── build.rs                            按输入和产物复用UTF-8清单、raw后端与SDL准备结果，独立准备任务并行，缓存准备与向Cargo成品及测试目录增量部署资源和许可证共用路径检查
├── crates/
│   └── padnorm-plugin-api/             主程序和第三方插件共同依赖的独立对接契约，详见plugins.md
│       ├── Cargo.toml                  继承 workspace 的接口包版本、最低 Rust 版本与 Serde 依赖
│       └── src/lib.rs                  抽象控件、固定GUID、主题声明与含实心按钮及映射连接线和按钮提示图标及主手柄独立前景色及内外光晕与动态流光色的RGB颜色表、声明式配置控件与路径、统一语言映射的展示文字及默认语言回退、相对文件列表和图标、带插件GUID的诊断、输入输出帧与Processor契约
├── config/
│   └── settings.yaml                   编译时嵌入的设置模板，首次生成时写入系统显示语言，含默认开启的映射状态记忆、调试预览、在线仓库、窗口布局与设备目录，运行配置位于EXE同级config/
├── src/                                正式程序、界面、设备、映射与设置
│   ├── main.rs                         Windows无控制台的正式应用入口，仅调用app::run
│   ├── lib.rs                          导出app、mapping、messages、plugins与settings，内部声明i18n、共享素材入口、同步等待与Windows ui，合并操作和回滚错误
│   ├── wait.rs                         同步重试与就绪探测，可中断延时及事件等待，统一检查截止时间与停止标志
│   ├── paths.rs                        构建资源与插件共用的相对路径规则，逐段检查本地路径、拒绝链接及Windows重解析点并校验目录边界
│   ├── i18n/
│   │   ├── i18n.rs                     统一登记语言代码、显示名与编译期译文模块，维护当前语言并通知插件
│   │   ├── message.rs                  应用统一调用的文案函数及格式参数
│   │   ├── display.rs                  名称、数值、插件译文选择和运行时错误的显示格式
│   │   ├── path_error.rs               应用与 Cargo 共用的路径错误展示
│   │   ├── build.rs                    Cargo 构建时使用的共享路径错误文案入口
│   │   └── locales/
│   │       ├── zh-hans.rs              简体中文界面及宿主诊断，文案键按功能和手柄系列添加前缀并保留依赖错误原文
│   │       ├── zh-hant.rs              繁体中文界面及宿主诊断，与其他语言使用相同分组与格式参数
│   │       ├── en.rs                   英文界面及宿主诊断，与其他语言使用相同分组与格式参数
│   │       ├── ja.rs                   日文界面及宿主诊断，与其他语言使用相同分组与格式参数
│   │       ├── ko.rs                   韩文界面及宿主诊断，与其他语言使用相同分组与格式参数
│   │       ├── fr.rs                   法文界面及宿主诊断，与其他语言使用相同分组与格式参数
│   │       └── de.rs                   德文界面及宿主诊断，与其他语言使用相同分组与格式参数
│   ├── plugins.rs                      offline与online分类扫描及失败条目、GUID跨来源冲突与刷新归属、按当前语言选择插件条目名称、可发布注册快照及声明式配置校验、已启用主题枚举及解析、PNG与自持GUID和控件ID的引用、Load/Init/Input/Stop管道消息及静态配置快照
│   ├── plugins/
│   │   ├── manager.rs                  EXE同级config/plugins.yaml按GUID保存启停、使用时间及全局配置覆盖值并发布、损坏偏好抢救可识别条目（与settings/profile一视同仁、落盘失败重读区分并发修改与I/O故障并以磁盘真实内容为基线）、安装目录的配置仅提供声明及默认值、offline与online统一仅复制manifest及files清单、拒绝跨来源覆盖、分类卸载及更新回滚和列表刷新、停用或卸载后清理所选主题
│   │   ├── repository.rs               固定官方源与第三方源配置、第三方源按url三方合并（草稿改过优先、外部其它改动保留）、并行获取多语言YAML索引并记录独立错误和成功时间、逐项加载并复用已校验预览、按manifest相对files列表下载且不绑定服务器
│   │   ├── lua.rs                      可信LuaJIT、host.warn/error、模块加载、host.config全局值与逻辑控件config局部值、Init建立稳定host.curves函数、Process更新当前曲线数据、host.language与可选language_changed回调、独立theme回调、返回值转换与异步任务取消
│   │   ├── runtime.rs                  非阻塞会话、初始化状态及超时、按GUID和静态配置差异重用与原地重新Init、统一输入复位判定、管道分流警告与故障诊断、独立记录失败状态、有界贡献队列及Job回收
│   │   └── worker.rs                   隐藏工作进程、LocalSet会话、按Init时刻管理Lua就绪状态、语言更新与回调分派、独立主题求值、输出帧区分输入应答与主动重算
│   ├── messages/
│   │   └── mod.rs                      统一通知与报错管线：按来源分类（映射/设置/Hidhide/插件/设备/应用）与级别，唯一push入口去重入队（热路径无启动检查），独立线程聚合投递原生Windows弹窗，退出时排空待投递通知；应用致命错误共用同一原生窗口入口，子进程和清理诊断经diagnostic保留stderr。各域真实报错（配置操作与读监视、设置页、插件操作与仓库抓取、设备发现与会话失败、Hidhide）均已迁入，UI内联报错移除；连接状态/频率/脏/保存中等工作流状态及插件诊断详情（右侧栏内联分级渲染）不弹窗
│   ├── app.rs                          系统语言错误回退、隐藏任务分派、配置语言应用后校验插件声明、窗口及设备线程、配置监视与设备线程联合退出回执、结束前等待通知投递
│   ├── ui/                             Windows Iced窗口、左侧设备入口与公共控件
│   │   ├── mod.rs                      Iced三栏布局与设置页合并主区、保留侧栏宽度、关闭请求异步等待保存并回收设备与配置监视线程、最终布局复用后台保存后退出、按类型分发设备与插件状态更新、拦截全局设置变更同步侧栏debug预览并联动主页面选区
│   │   ├── left_sidebar.rs             实例选择、按实体USB或蓝牙显示连接状态、失败的已记忆映射仍可关闭、接管命令及唤醒、批量接收状态消息并按序更新设备、映射和插件导航及底部固定设置入口、全局debug热加载set_debug同步预览开关并清除失效预览选区
│   │   ├── main_page.rs                映射、全局插件与设置页面切换，协调共享Catalog与映射草稿工作区（配置操作脏守卫、基线刷新后按旧新基线同步草稿、仅为选中设备建页避免启动即为所有型号栅格化SVG），向映射页传递插件注册快照，分发任务和仓库及已记忆设备列表刷新与属性栏，持续显示当前型号配置列表及启动和插件变更后的主题重载
│   │   ├── right_sidebar.rs            当前页面属性栏的公共面板外壳
│   │   ├── catalog/                    共享配置目录，独立于页面生命周期
│   │   │   ├── mod.rs                  持各设备Snapshot内存基线、watch_directory目录通知与读失败退避重试（先武装通知再刷新、reload_at采纳磁盘设置、损坏用最后好版本修复、仅指纹变化发Synced（带读盘前基线代际和开始时间，代际落后不应用并立即重读补同步（防过期快照回退基线、pending已取空时不丢外部修改）、busy记入pending待操作完成后重读补同步以免文件对话框期间丢失外部修改，配置写入发起与完成各递增代际，映射保存完成后重读该型号）、读失败经messages原生弹窗（由映射管线监视统一投递避免重复）、首次读取或全局设置语言主题仓库恢复映射debug变化时发SettingsChanged交设置页并由Window同步侧栏debug、首载失败指数退避重试封顶）、配置列表视图与新建导入切换重命名复制导出重置删除操作、busy与profile_edit守卫（草稿脏守卫由main_page协调）
│   │   │   └── profile_menu.rs         左侧配置的新增导入菜单、重命名复制导出与分隔线及重置删除菜单、导入导出路径选择、默认配置保护及新建重命名共用输入勾叉行，复用面板四周及按钮左右10px内边距与公共按钮圆角
│   │   ├── pages/
│   │   │   ├── mod.rs                  功能页面入口
│   │   │   ├── plugin/
│   │   │   │   ├── mod.rs              仅offline插件分组及按ID和本地化名称搜索、最近使用排序、PNG logo和详情、后台安装启停卸载及在线安装更新分派、维护在线安装索引、配置草稿和当前连接型号
│   │   │   │   ├── configuration.rs    共用声明式配置表单，生成多语言开关、单独或并排滑块及指定型号的手柄按钮选择
│   │   │   │   └── online.rs           在线清单及仅online安装项展示、断网保留管理、按来源与GUID选择及安装后详情归属、搜索筛选、版本与检查时间及下载状态和详情
│   │   │   ├── setting/
│   │   │   │   └── mod.rs              在线仓库草稿增删启停、位于仓库和其他之间的持久映射分区及总开关、按名称显示自动记忆设备且仅允许移除、从磁盘重载及按改动保存（未编辑的语言、主题和恢复映射开关保留磁盘值，配色按合并结果在写盘前校验）、其他分组对齐的语言与主题选择、配色校验后保存应用与不可用主题回退默认及过期结果校验、统一保存重载及恢复默认（保存路径仓库按url三方合并保留外部改动）、外部全局设置变更经ExternalChanged应用语言主题并保留未保存草稿（仓库按url三方合并、保存或重载在途登记外部变更，操作完成后重新读盘并补应用）、后台列表刷新和旧结果归属
│   │   │   └── button_mapping/
│   │   │       ├── mod.rs              仅维护映射草稿与交互编辑、基线由共享Catalog经main_page传入、保存（进入Catalog操作生命周期，内容冲突三方合并草稿优先，按磁盘配置索引拒绝结构性冲突）与放弃草稿、按草稿原始基线saved判脏（连续外部修改不误判未脏）及外部修改冲突提示（配置列表与操作已迁至ui/catalog）
│   │   │       ├── workspace.rs        按型号保留草稿页、基线取自共享Catalog、首次基线加载补建草稿页、分发当前型号消息与基线刷新同步、配置操作在途禁映射编辑、主区无快照时显示加载错误而非误显加载中
│   │   │       ├── diagram.rs          内嵌型号布局、40px映射按钮的矮画布留白收缩、嵌套SVG轮廓命中、分档后台准备避障和纹理、只保留最新待处理请求
│   │   │       ├── properties.rs       型号属性、五类按钮目标及插件控件的本地化标签、滑条上限与步长、标签与数值格式、Shift切层后继续输入开关、曲线编辑预览及局部插件配置
│   │   │       └── selection.rs        协议输入项名称与说明、DS/Xbox及键盘鼠标与系统SVG按映射图标前景色缓存且保留原彩色、按传入注册快照与素材身份复用插件PNG句柄与图标回退
│   │   ├── assets/                     界面图标、输入图标及手柄轮廓和布局
│   │   │   ├── mod.rs                  声明素材分类模块，由库入口供设备与界面共用
│   │   │   ├── navigation/             页面入口、菜单与选择图标
│   │   │   │   ├── mod.rs               嵌入导航图标
│   │   │   │   └── Vector/              导航 SVG 素材
│   │   │   │       ├── arrow-down-wide-narrow.svg 从Pen导出的最近使用排序图标
│   │   │   │       ├── ellipsis.svg         更多操作菜单的横向三点图标
│   │   │   │       ├── file.svg             未激活映射配置的文件图标
│   │   │   │       ├── gamepad.svg          侧栏设备和映射页入口
│   │   │   │       ├── layers.svg           从Pen导出的全局配置图标
│   │   │   │       ├── plugin.svg           插件页入口和插件映射目标，支持按主题改色
│   │   │   │       ├── settings.svg         侧栏设置入口的齿轮图标
│   │   │   │       ├── sliders-horizontal.svg 映射属性栏的参数图标
│   │   │   │       └── triangle-down.svg    设置页选择器的紧贴视口下拉箭头
│   │   │   ├── action/                 操作图标
│   │   │   │   ├── mod.rs               嵌入操作图标
│   │   │   │   └── Vector/              操作 SVG 素材
│   │   │   │       ├── check.svg        从Pen导出的保存确认图标
│   │   │   │       ├── copy.svg         配置复制的白色叠页图标
│   │   │   │       ├── download.svg     在线插件下载及配置导入共用图标，与Pen使用同一Lucide轮廓
│   │   │   │       ├── export.svg       配置导出的向上箭头图标
│   │   │   │       ├── pencil.svg       配置重命名的白色编辑图标
│   │   │   │       ├── plus.svg         从Pen导出的安装与新建映射配置共用图标
│   │   │   │       ├── refresh-cw.svg   从Pen导出的仓库检查更新图标
│   │   │   │       ├── rotate-ccw.svg   从Pen导出的撤销重载图标
│   │   │   │       ├── trash.svg        配置删除、插件卸载与仓库移除共用的垃圾桶图标
│   │   │   │       └── x.svg            取消映射配置的创建或重命名
│   │   │   ├── gamepad/                 三个型号的手柄轮廓和映射布局
│   │   │   │   ├── PlayStation Series/  DualSense 5 和 DualSense Edge 的轮廓及布局
│   │   │   │   └── Xbox Series/         Xbox Series 轮廓及 Xbox 360 布局
│   │   │   ├── keys/                    映射项使用的按键图标
│   │   │   │   ├── mod.rs               声明四个按键图标子模块
│   │   │   │   ├── Keyboard & Mouse/    键盘和鼠标图标，mod.rs 嵌入 Vector/ 素材
│   │   │   │   ├── PlayStation Series/  PlayStation 按键图标，mod.rs 嵌入 Vector/ 素材
│   │   │   │   ├── System/              Shift0–Shift3 图标，mod.rs 嵌入 Vector/ 素材
│   │   │   │   └── Xbox Series/         Xbox 按键图标，mod.rs 嵌入 Vector/ 素材
│   │   │   └── status/                 状态与提示图标
│   │   │       ├── mod.rs               嵌入状态图标
│   │   │       └── Vector/              状态 SVG 素材
│   │   │           ├── circle-check.svg     从Pen导出的插件接入状态图标
│   │   │           ├── circle-dot.svg       当前映射配置的激活标记图标
│   │   │           ├── circle-x.svg         从Pen导出的插件单条错误诊断图标
│   │   │           ├── info.svg             从Pen导出的详情提示图标
│   │   │           ├── shield-alert.svg     从Pen导出的第三方仓库提示图标
│   │   │           └── shield-check.svg     从Pen导出的官方来源标记图标
│   │   ├── controls/                   按交互模式复用的公共控件模板，不持有业务状态
│   │   │   ├── mod.rs                  UI内部的控件入口与类型导出
│   │   │   ├── anchored.rs             菜单与选择器共用的展开状态、按需构建弹层内容、事件及绘制委托、外部点击和Esc关闭、操作后关闭及父滚动隔离，留白返回普通光标避免分栏穿透；调用方提供定位与快捷操作
│   │   │   ├── button.rs               原生色调按钮（默认按内容取宽）、共用圆角的菜单按钮、带选中和待应用及禁用状态的映射按钮
│   │   │   ├── gamepad_art.rs          按型号配对嵌入手柄大图与布局，由映射图加载
│   │   │   ├── graphic.rs              SVG与PNG共用的等比图像控件、栅格缓存与抗锯齿，统一缓存内置SVG和当前主题换色版，按素材身份复用插件PNG句柄，集中创建RGBA图片及手柄纹理句柄
│   │   │   ├── segmented.rs            任意数量选项、黑底紧凑筛选页签，单选或多选由调用方决定
│   │   │   ├── select.rs               文本与图标下拉共用选项行、滚动配置和锚定弹层，保留Ctrl滚轮及选项定位
│   │   │   ├── slider.rs               含数值编辑器的滑块及只读轨道，可指定两个滑块的并排间距
│   │   │   ├── curve_preview.rs        方形响应曲线、死区色带与可拖动的5px实心控制点，直接绘制曲线网格，拖出图框后松手删除
│   │   │   ├── reorder.rs              按稳定身份保留子项状态，鼠标松开后线性动画换位的公共列表
│   │   │   ├── toggle.rs               30×18受控开关，复用原生按钮事件
│   │   │   ├── input.rs                原生文本输入样式及滑块数值草稿和提交
│   │   │   ├── layout.rs               统一文字、字段和相对时间，公共面板滚动与固定页脚、分隔线及未保存提示
│   │   │   ├── popup.rs                三点菜单的10px内边距面板样式及内容对齐与优先向下且不足向上的定位，交互生命周期复用公共锚定弹层
│   │   │   ├── leader.rs               矩形与圆形避障、优先最大倒角并允许必要纵向绕行的0/45/90度引线路由
│   │   │   └── svg_geometry/           SVG几何显示、CPU光晕与GPU流光
│   │   │       ├── mod.rs              SVG几何类型、分区枚举与图片留白常量的统一导出入口
│   │   │       ├── svg.rs              SVG有效范围、显示线稿生成同尺寸外光晕蒙版并复用首份剪影生成流光相位、矢量描边和内光晕合成、分区裁剪与真实轮廓命中
│   │   │       ├── glow.rs             内光晕与流光相位参考场的三次盒式模糊、光晕指数衰减查表、滑动窗口闭合与行段泛洪、闭合等高线与累计弧长场及低分辨率相位扩散、16位归一化相位编码
│   │   │       └── flow.rs             流光与呼吸计时、按剪影缓存GPU共享邻域卷积的外光晕、按背景与光晕色更新衰减查表、复用最近两档底图与光晕纹理、底图光晕流光单通道合成及卷积数值回归
│   │   ├── titlebar/                   自定义左侧顶栏与Windows原生标题按钮
│   │   │   ├── mod.rs                  顶栏视图、显示与激活、拖动、双击与系统按钮占位尺寸
│   │   │   └── native.rs               原生边框、DWM按钮区域及底图擦除、客户区尺寸与窗口消息处理
│   │   └── theme.rs                    分组维护窗口与公共控件及映射连接线和按钮提示图标与主手柄独立前景色及内外光晕与动态流光色、插件颜色覆盖校验与运行时取色及主题变更版本、字体和基础排版尺寸
│   ├── mapping/                        抽象映射、实体输入与原生输出
│   │   ├── mod.rs                      映射入口、模块声明及结构化配置校验错误
│   │   ├── send_input.rs               键鼠共用的边沿同步、失败处理与 Win32 SendInput 调用
│   │   ├── gamepad/                    手柄接管及映射，设备边界详见devices.md
│   │   │   ├── mod.rs                  抽象手柄映射与原生协议模块入口
│   │   │   ├── target.rs               抽象按键与触摸板动作身份、来源表、绑定目标与原生输出能力校验
│   │   │   ├── mapper/
│   │   │   │   ├── mod.rs              按控件身份访问输入与输出、按轴统一合成、四层行为与 Shift、配置热替换与输入基线恢复
│   │   │   │   └── contributions.rs    以会话注册快照初始化输出、输出累加、实时插件帧、当前有效曲线与局部参数和插件贡献
│   │   │   ├── controls/
│   │   │   │   ├── mod.rs              控件处理入口、数值范围及写回规则
│   │   │   │   ├── axes.rs             摇杆和扳机的死区、预设曲线强度、控制点编辑排序及限斜率三次插值、内置处理与插件贡献
│   │   │   │   ├── buttons.rs          按键绑定、连发、切换及参数校验
│   │   │   │   └── touchpad.rs         触摸板分区轻触与按压的配置、互斥及按压定位
│   │   │   ├── device/
│   │   │   │   ├── mod.rs              设备运行入口、连接类型与共享 HID 回调
│   │   │   │   ├── models.rs           内置型号、运行时与离线共用的抽象输入能力、协议目标能力
│   │   │   │   ├── hiding.rs           HidHide 租约、实例隔离、设备暂停及重枚举恢复，定义设备任务错误类型，子进程参数只传设备任务数据
│   │   │   │   ├── sdl.rs              SDL3 运行库、标准手柄事件与震动
│   │   │   │   ├── sdl_hid/
│   │   │   │   │   ├── mod.rs          DualSense 的 SDL HID 句柄、原包与设备反馈
│   │   │   │   │   └── bluetooth.rs    蓝牙原包、Feature 帧与校验
│   │   │   │   ├── session.rs          实体输入、HidHide 租约和原生虚拟设备的共同生命周期
│   │   │   │   └── runtime/
│   │   │   │       ├── mod.rs          SDL 设备线程、配置更新、会话启停与转发统计
│   │   │   │       ├── active.rs       抽象输入经过映射和插件后提交到手柄或键鼠
│   │   │   │       └── status.rs       集中发布实体清单、单设备会话、已记忆设备和插件状态的变更
│   │   │   ├── discovery/              发现结果与系统实例查询
│   │   │   │   ├── mod.rs              实体发现结果、连接类型及 SDL 型号关联
│   │   │   │   └── windows.rs          Windows 实体分组、Xbox 接口关联、虚拟节点排除与 USB 集线器定位
│   │   │   ├── inputs/
│   │   │   │   ├── mod.rs              输入转换入口
│   │   │   │   ├── sdl.rs              SDL 按键、摇杆和扳机到统一 Input
│   │   │   │   └── dualsense.rs        DualSense USB 原包布局与字段读写，转换为统一 Input
│   │   │   └── outputs/                DualSense 原帧叠加、Xbox 360 报告编码与 VIIPER 提交
│   │   ├── keyboard/
│   │   │   ├── mod.rs                  键盘目标、显示名称与期望按键状态
│   │   │   └── outputs/mod.rs          物理扫描码与修饰键顺序，复用键鼠边沿同步
│   │   ├── mouse/
│   │   │   ├── mod.rs                  鼠标按钮、四向滚轮目标与期望状态
│   │   │   └── outputs/mod.rs          鼠标按键与滚轮上升沿编码，复用键鼠边沿同步
│   │   └── system/mod.rs               软件 Shift 层级捕获、优先级、放行和解除状态
│   └── settings/
│       ├── mod.rs                     EXE同级配置路径、全局设置加载修复、read_existing_at只读磁盘并校验归一化、事件热加载reload_at以磁盘为准并共用normalize完整性规则（补齐设备条目、IfUnchanged条件落盘不覆盖并发外部修改、真实I/O故障报错不静默）、区分读到损坏（条件恢复、修复失败报错）与读取失败（不覆盖）、保存update_at与profile/plugins统一（读磁盘合并+IfUnchanged原子写、与启动和热加载共用解析及恢复规则，磁盘缺失或损坏时优先保留最后好版本，无缓存时抢救或首次初始化）、apply_draft_diff供映射与仓库来源共用单项三方取舍、修复后采纳实际磁盘内容，真实读取故障上报并保留缓存、设备记忆及主题引用
│       ├── export.rs                  导出已校验的配置原文，复用冲突检查核对的激活配置
│       ├── file.rs                    配置与清单共用文本读取read_text/read_if_present并附带路径错误，设置、映射、插件配置共用save_config/repair_file，串行写入、排他新建与原文校验替换、后台保存与延时重读登记、失败入通知队列后注销任务
│       ├── import.rs                  外部映射按目标型号适配并序列化，激活时复用已校验配置
│       ├── profile.rs                 四层映射配置模型、设备身份标识、YAML、默认绑定、局部插件值、加载过滤与写盘校验共用型号能力、保存时按配置类型三方合并（独立改动逐项保留、约束冲突时采用合法草稿组合、局部参数跟随最终控件、写盘前完整校验）、损坏松散抢救repair（与settings一视同仁捡回可识别字段、复用SourceValue恢复无引号标量）
│       └── catalog.rs                 按型号加载、编辑与管理配置、快照结构性冲突检查、保存内容冲突三方字段合并（草稿优先、缺失CreateNew重建、读取失败不覆盖、磁盘损坏先抢救再与草稿合并）、损坏先抢救可识别字段再退最后好版本/默认（启动与热加载一致、真实I/O故障报错不静默）、指纹比对及watch_directory共用目录监视循环（先武装通知再刷新，读取失败退避重试，初始化失败重建监听，停止标志切片轮询）供热加载与界面Catalog共用
├── tests/                                     构建脚本资源同步测试与正式模块单元测试，文件名加_test后缀
│   ├── build_test.rs                          直接包含build.rs，验证原生准备缓存、资源增量同步、清单清理及路径与链接拒绝，由cargo test自动运行
│   └── src/                                   目录同src一一对应，测试用例与辅助实现经#[path]声明挂回所属模块，仅测试构建编译
│       ├── mapping/
│       │   ├── gamepad/
│       │   │   ├── mapper/mod_test.rs             插件绑定失效、贡献合并、多源目标与 Shift 混流
│       │   │   ├── controls/
│       │   │   │   ├── axes_test.rs               死区边界、数值精度、曲线与扳机阈值
│       │   │   │   └── buttons_test.rs            连发周期、抖动与参数钳制
│       │   │   ├── device/
│       │   │   │   ├── hiding_test.rs             隔离租约恢复与离线设备保留
│       │   │   │   ├── runtime/status_test.rs     实体重枚举与自动接管重试边界
│       │   │   │   ├── sdl_hid/bluetooth_test.rs  蓝牙报告转换、校验与描述符长度
│       │   │   │   ├── sdl_hid/mod_test.rs        DualSense USB 重连后打开重试与接管首帧重新采样
│       │   │   │   └── sdl_test.rs                SDL 热插拔、输入归一化、映射与 Xbox 输出报告
│       │   │   ├── discovery/windows_test.rs      HID/XUSB 接口实例标识解析
│       │   │   └── outputs/
│       │   │       ├── mod_test.rs                原生输出与映射断言共用的合成帧
│       │   │       ├── dualsense/mod_test.rs       原生报告字段保真、分区和跨设备输出
│       │   │       ├── xbox/mod_test.rs            Xbox 输出精度、独立扳机及热加载基线
│       │   │       └── viiper_test.rs             USB/IP 端口绑定与释放
│       │   ├── keyboard/
│       │   │   ├── mod_test.rs                    跨位集字的独立按键状态
│       │   │   └── outputs/mod_test.rs            Win32 扫描码与按键释放标志
│       │   └── mouse/outputs/mod_test.rs          鼠标按钮与有符号滚轮步长
│       ├── plugins/
│       │   ├── lua_test.rs                        外置JIT模块、FFI、异步任务与复位
│       │   ├── manager_test.rs                    本地安装、偏好刷新与卸载子进程
│       │   ├── repository_test.rs                 清单刷新与预览及加载辅助、任意服务器下载及路径拒绝、第三方源保存
│       │   └── runtime_test.rs                    主题回调、语言热更新、worker重用、进程回收及JIT超限与测试子进程启动配置
│       ├── ui/
│       │   ├── mod_test.rs                        最小宽度单行控件、侧栏与窗口尺寸恢复
│       │   ├── controls/
│       │   │   ├── svg_geometry/
│       │   │   │   ├── flow_test.rs               GPU模糊与CPU参考
│       │   │   │   ├── glow_test.rs               流光相位场像素采样的测试辅助
│       │   │   │   └── svg_test.rs                有效范围、选中轮廓、内发光、流光相位、命中与分区裁剪
│       │   │   ├── leader_test.rs                 折角路径、共享行及出发方向
│       │   │   └── select_test.rs                 图标菜单滚动穿透
│       │   ├── catalog/
│       │   │   ├── mod_test.rs                    基线加载与错误隔离、跨页后台同步、配置操作busy守卫与写回语义、改名保护与取消、过期Synced代际守门、busy期间外部修改暂存重读补同步、报错经messages原生通道断言
│       │   │   └── profile_menu_test.rs           菜单目标与关闭时机
│       │   ├── pages/
│       │   │   ├── button_mapping/
│       │   │   │   ├── diagram_test.rs            布局覆盖、外部路由与重排
│       │   │   │   ├── properties_test.rs         切换选区后的曲线属性栏首帧
│       │   │   │   └── workspace_test.rs          按型号建草稿与消息路由、基线刷新未脏跟随脏保留及外部修改冲突回归
│       │   │   ├── plugin/
│       │   │   │   ├── mod_test.rs                配置基线变化丢弃草稿
│       │   │   │   └── online_test.rs             数字版本比较不下调
│       │   │   └── setting/
│       │   │       └── mod_test.rs                过期主题结果、映射删除及晚到索引
│       │   ├── left_sidebar_test.rs               清单选择设备与调试预览
│       │   └── theme_test.rs                      主题刷新控制器纹理与GPU光晕
│       ├── plugins_test.rs                        声明本地化与顺序重读、稳定控件ID及引用查找辅助、PNG图标、不可用控件往返及三型号共用位置
│       └── settings/
│           ├── mod_test.rs                        已知字段修复、映射记忆、窗口布局及设备目录隔离
│           ├── export_test.rs                     原文导出、旧配置、冲突与跨设备导入
│           ├── file_test.rs                       排他新建与并发比较替换
│           ├── import_test.rs                     跨设备导入、重名保护与失败回滚
│           ├── profile_test.rs                    四层配置往返、能力与自身切层校验
│           └── catalog_test.rs                    配置编辑、冲突、回滚及热加载
├── plugins/                            第三方插件子模块；不自动复制到构建产物
│   └── README.md                       外置声明和Lua入口、输入输出及绑定、异步生命周期、模块ABI与恢复、官方直通示例链接
├── scripts/                            本地工具脚本
│   ├── build_viiper_raw.ps1            LLVM-MinGW原生构建、固定源码与Go版本、缓存与产物目录检查、运行资源发布及build.sha256缓存状态
│   ├── runtime_paths.ps1               原生构建脚本共用的路径及缓存目录树重解析点检查
│   └── prepare_sdl.ps1                下载、校验并提取 SDL3 Windows DLL 与许可
├── docs/
│   └── agents/                         面向智能体的分类文档
│       ├── index.md                    分类索引
│       ├── project.md                  根目录、依赖与本地资源边界
│       ├── devices.md                  DS与Xbox设备、报告推进与公共输出、独立素材及共用隔离生命周期
│       └── plugins.md                  外置能力声明、插件注册、接口契约与宿主接入职责
├── assets/                             根目录本地测试图像、SVG与UI设计稿，整个目录不入库
├── third_party/                        第三方分发依赖及其原始许可证
│   ├── THIRD_PARTY_NOTICES.md          组件和素材上游链接、锁定Rust依赖及去重许可附录，构建同步到主程序输出目录
│   ├── viiper/                         libVIIPER 0.9.0 原始分发文件，raw扩展单独构建
│   │   ├── libVIIPER.dll               Windows x64 动态库
│   │   ├── libVIIPER.h                 原始 C 接口头文件
│   │   ├── libVIIPER.def               DLL 导出符号定义
│   │   ├── LICENSE.txt                 与官方0.9.0分发包逐字节一致的组件及依赖声明
│   │   └── COPYING.txt                 raw后端固定源码版本的GPL v3全文
│   ├── hidhide/                        HidHide实体HID隔离驱动安装包与许可证
│   │   ├── HidHide_1.5.230_x64.exe     Windows x64 安装包
│   │   └── LICENSE.txt                 项目许可证
│   └── usbip-win2/                     USBip 0.9.8.1 驱动安装包与许可证
│       ├── USBip-0.9.8.1-x64.exe       Windows x64 安装包
│       └── LICENSE.txt                 项目许可证
├── .venv/                              本地 Python 虚拟环境，不入库
├── target/                             Cargo产物、viiper_raw/runtime资源及EXE同级运行库清单，不入库
│   └── <profile>/                      debug或release构建产物；构建不复制插件
│       └── plugins/                    仅由安装操作创建，不读取或迁移旧平铺插件目录
│           ├── offline/                本地安装插件，专属本地管理列表
│           └── online/                 在线下载插件，专属在线管理列表
└── .tmp/                               本地临时文件，不入库
```

只允许修改目录树
