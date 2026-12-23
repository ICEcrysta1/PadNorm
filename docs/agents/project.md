# 工程与资源

路径相对仓库根目录。返回[项目目录](./index.md)。

本文件记录 `PadNorm` 的根目录结构、运行依赖和本地资源边界。

## 目录与职责

```text
PadNorm/
├── AGENTS.md                           智能体工作规则、代码准则与文档维护约定
├── .gitattributes                      Git 文本文件换行规则，统一使用 LF
├── .cargo/config.toml                  LLVM-MinGW 的 CC、WINDRES、AR 和 Windows 下 LuaJIT 的 Make 环境
├── .github/workflows/ci.yml            GitHub Actions 工作区依赖边界、许可证与安全公告、Rustfmt、Ruff、LuaJIT SDK 和 Windows/Linux 构建、测试及 Clippy
├── rust-toolchain.toml                 固定本机 Rust 版本，Windows 构建命令通过 cargo +工具链选择 GNULLVM
├── rustfmt.toml                        Rust 格式与逐项导入，按标准库、外部依赖、项目内模块分组
├── .gitignore                          本地环境、缓存、构建产物、本地图像与插件目录的忽略规则
├── Cargo.toml                          虚拟 workspace 成员、共享依赖与 Clippy 规则，根目录默认构建全部成员
├── Cargo.lock                          Rust 依赖版本锁定
├── clippy.toml                         文案、主题、公共控件、图像句柄、便携路径、文本读写、后台任务、通知、原生输入及抽象控件读写入口约束
├── deny.toml                           Rust 依赖的安全公告、版本、许可证和来源检查
├── crates/
│   ├── padnorm-app/                    padnorm 可执行入口与编译时前端选择，详见下方目录树
│   ├── padnorm-build/                  应用、SDL、VIIPER 和 Windows 支持包共用的 Cargo 构建辅助
│   │   ├── Cargo.toml                  共享构建包元信息
│   │   ├── src/lib.rs                  定位输出目录及目标工具、编译 Windows 资源、运行 Python 脚本、追踪并按需部署各包指定的文件
│   │   └── scripts/path_safety.py      SDL、VIIPER 和发行打包共用的路径检查，逐级拒绝符号链接及重解析点
│   ├── padnorm-core/                   核心库包，Rust 导入名 padnorm_core，详见下方目录树
│   ├── padnorm-gui/                    Iced 桌面前端库及其素材与测试，使用 padnorm-core 和 padnorm-theme，详见下方目录树
│   ├── padnorm-theme/                  与 padnorm-core 并列的主题库，供 GUI、TUI 等前端复用，Rust 导入名 padnorm_theme
│   │   ├── Cargo.toml                  主题包元信息，仅依赖 padnorm-plugin-api
│   │   └── src/lib.rs                  RGB 通道配色、语义圆角、动效时长与缓动曲线、默认字号与行高及字体族名，合并插件配色、圆角、动效及字体族覆盖
│   ├── fs-kit/                         仅依赖标准库的文件、目录变更与等待工具，原生目录通知由调用方提供
│   │   ├── Cargo.toml                  独立包元信息
│   │   ├── src/lib.rs                  导出文件操作、目录替换、删除与恢复、监视、等待和结构化错误
│   │   ├── src/directory.rs            同卷目录替换与删除、核验移出的原目录、跨进程互斥、提交与中断回滚、删除后重试清理关联记录，区分目录回滚失败与提交后清理未完成
│   │   ├── src/io.rs                   文本与字节读取、缺失时排他创建默认文本、同目录替换、流式写入、配置原始字节快照、解码或解析失败时按哈希备份、按原始字节核对后写回与加载冲突重试、校验目标后按内容复制产物
│   │   ├── src/paths.rs                可移植相对路径、目录边界、链接及 Windows 重解析点校验
│   │   ├── src/wait.rs                 文件监视、SDL 与 Windows 支持包共用的限时重试、就绪探测、可中断延时和事件等待
│   │   ├── src/watch.rs                文件和多目录联合监视、按目录合并变更通知、字节快照比较、可中断等待及失败重试
│   │   └── tests/src/                  文件操作、目录替换与中断恢复、监视循环、探测间隔、截止时间、中断与错误返回测试
│   ├── iced-controls/                 独立的 Iced 控件、SVG 光效及引线路由包，调用方提供内容、样式、消息及可选动画状态
│   │   ├── src/
│   │   │   ├── lib.rs                声明职责模块并重导出公开接口
│   │   │   ├── buttons/
│   │   │   │   ├── mod.rs           按钮模块声明
│   │   │   │   ├── action.rs        图文操作按钮、菜单项与静态标记的布局和配色
│   │   │   │   ├── button.rs        共用按钮容器与声明入口，统一常规、选中、图标、危险和成功色样式，处理子操作优先命中、父行高亮、按下触发、松开确认与拖动起点判定
│   │   │   │   ├── icon.rs          紧凑图标按钮、窗口按钮的布局、悬停动画与按下反馈
│   │   │   │   ├── list_entry.rs    组合带开关、图标或行尾操作的列表项，分别控制内容透明度与悬浮、选中底色
│   │   │   │   ├── mapping.rs       手柄图上的映射按钮、选中状态和未保存标记
│   │   │   │   ├── navigation.rs    导航与折叠标题共用的图文及行尾操作布局
│   │   │   │   ├── section.rs       折叠分组的标题、箭头与可选的行尾操作
│   │   │   │   ├── segmented.rs     按文字宽度排列的横向分段按钮
│   │   │   │   └── toggle.rs        关闭时的悬浮描边、轨道填充过渡、滑块移动与变色
│   │   │   ├── components/
│   │   │   │   ├── mod.rs            布局、Markdown 与文本控件入口
│   │   │   │   ├── layout.rs         布局原语与字段、共用绘图层的控件和命中顺序、属性行与设置行、带下拉框的设置行、折叠分组与子项释放、列表与属性滚动区、固定头部与属性页脚、滚动条和分隔线的共用样式、面板滚动留白和上下渐变
│   │   │   │   ├── markdown.rs       使用 Iced 解析和排版 Markdown，统一文字、代码、任务框、分隔线和表格等内嵌控件的主题配色，转发链接消息
│   │   │   │   └── text.rs           标题、固定或继承父级前景的正文标签、辅助文字、富文本与横向裁剪入口
│   │   │   ├── fields/               mod.rs、原生单行编辑、带焦点图标和可选行尾操作的搜索框、数值草稿、滑块与曲线预览
│   │   │   ├── overlays/             mod.rs、操作菜单与下拉选择，操作菜单外框沿用面板圆角，下拉列表与触发器共用连续外框
│   │   │   │   ├── anchored.rs      锚定弹层生命周期、展开期间的触发器高亮与指针隔离、过渡进度同步、内容和滚动条绘制
│   │   │   │   ├── popup.rs         操作菜单定位，沿展开方向滑动并同步淡入淡出
│   │   │   │   ├── select.rs        文本与图标下拉、按指定区域与窗口的交集定位并限制列表尺寸、列表展开与收起动效、按原文或 Unicode 转写首字母定位、按选项值保持键盘焦点、滚动与确认
│   │   │   │   └── scrollbar.rs     滑块轨道、Iced 滚动状态同步、绘制和拖拽坐标转换
│   │   │   ├── interaction/          mod.rs、输入锁定与事件转发、悬停提示、复用行按钮按下结果的拖动排序与换位动画
│   │   │   ├── graphics/
│   │   │   │   ├── mod.rs            SVG、图像、光效与配色扩散的公开接口
│   │   │   │   ├── diagram/          SVG 几何、选区与光效
│   │   │   │   │   ├── mod.rs          图示模块声明与导出
│   │   │   │   │   ├── geometry.rs     SVG 解析、可见范围、错误类型和使用示例
│   │   │   │   │   ├── shape.rs        选区路径、半区与四向裁剪、命中蒙版及高亮
│   │   │   │   │   ├── hit.rs          选区指针命中与交互事件
│   │   │   │   │   ├── texture.rs      图示样式、原色与线稿纹理、合成缓存与回收
│   │   │   │   │   ├── glow.rs         内外发光卷积与衰减、流光轮廓及相位、衰减坐标与剪影的共用纹理
│   │   │   │   │   ├── leader.rs       引线折角、避障、共享路径与接入，按层缓存网格并绘制引线
│   │   │   │   │   └── flow.rs         SVG 外发光、轮廓流光与选区呼吸的共用计时、GPU 纹理和软件合成缓存
│   │   │   │   └── image/            图标、位图与配色扩散
│   │   │   │       ├── mod.rs          图标与位图模块声明和导出
│   │   │   │       ├── graphic.rs      图标布局、箭头旋转与像素对齐、SVG 句柄缓存、改色与栅格化
│   │   │   │       ├── raster.rs       共用采样倍率、位图句柄、PNG 解码及 RGBA 转换时的单色和白色前景替换
│   │   │   │       └── reveal.rs       配色生效时从首帧鼠标位置向窗口四角扩散，支持 GPU 和软件渲染
│   │   │   ├── render/
│   │   │   │   ├── mod.rs            渲染器、绘图和图像接口的统一导出
│   │   │   │   ├── backend.rs        窗口与无窗口渲染共用的 Iced 渲染器与合成器，统一提交矩形、传递父按钮底色并处理图层，按平台支持顺序逐个尝试图形后端并转换软件渲染轮廓
│   │   │   │   ├── glyphs.rs         文本绘制与横向裁剪，标题、列表、下拉选项和原生单行输入共用父视口纵向边界
│   │   │   │   ├── mesh_cache.rs     圆角与引线的局部多重采样和 GPU 纹理复用，按网格版本与物理像素范围更新
│   │   │   │   ├── pipeline.rs       包内共享 WGPU 纹理上传、网格绘制和纹理合成管线
│   │   │   │   └── corners.rs        G2 连续圆角轮廓、半径约束、填充与描边，按图层和变换分批缓存
│   │   │   └── support/
│   │   │       ├── mod.rs            运行接口和样式模块声明
│   │   │       ├── runtime.rs        应用启动、窗口、任务与订阅接口
│   │   │       └── style.rs          Iced 控件样式、渲染器可用的系统字体族、控件固有尺寸、默认零间距与零圆角、过渡动效
│   │   └── tests/src/                 镜像源码职责目录，验证控件样式与交互、SVG 几何、独立光效及引线路由
│   │       ├── buttons/button_test.rs 描边、图标和危险色按钮的状态样式
│   │       ├── buttons/mapping_test.rs 映射图标尺寸与禁用透明度
│   │       ├── fields/input_test.rs   输入焦点、描边，以及输入框、折叠标题和导航在两种渲染器下的多缩放字形对比
│   │       ├── components/layout_test.rs           子按钮和开关的独立点击、松手取消、悬浮与菜单展开时的整行底色、弱化图标行的交互三态，折叠高度、中途反向与重绘请求，滚动到首尾时的滑块留白
│   │       ├── components/markdown_test.rs         验证切换主题时 Markdown 缓存内容、横向滚动条与内嵌控件的实际配色
│   │       ├── graphics/diagram/flow_test.rs       流光计时、GPU 轮廓纹理复用与外发光合成
│   │       ├── graphics/diagram/glow_test.rs       光效模糊、衰减与相位场
│   │       ├── graphics/diagram/leader_test.rs     折角路径、共享行及出发方向
│   │       ├── graphics/diagram/shape_test.rs      图示路径、裁剪与选区命中
│   │       ├── graphics/diagram/texture_test.rs    纹理缓存、光效合成与显示范围
│   │       ├── graphics/image/graphic_test.rs      图标改色、缓存和像素对齐
│   │       ├── graphics/image/reveal_test.rs       验证高缩放下两种渲染器的扩散圆心、半径、终帧与截图释放
│   │       └── render/corners_test.rs  圆角的切线与曲率连续性、描边、图层顺序与缓存刷新
│   ├── padnorm-message/                核心与显示出口共用的语言代码、消息标识和原始字段
│   │   ├── Cargo.toml                 消息包元信息与 Serde 依赖
│   │   └── src/
│   │       ├── lib.rs                 导出 Language、Text 和消息构造接口
│   │       ├── catalog.rs             统一声明消息标识与具名参数，供消息构造和译文格式检查使用
│   │       ├── language.rs            配置与进程通信共用的语言代码、显示名和译文模块登记
│   │       └── text.rs                可序列化的结构化消息、原始细节和错误来源包装
│   ├── padnorm-i18n/                   应用译文和显示格式，复用消息契约及插件译文回退规则
│   │   ├── Cargo.toml                 翻译包元信息及消息和插件契约依赖
│   │   └── src/
│   │       ├── lib.rs                 导出显示语言、文案、结构化消息渲染与显示格式
│   │       ├── translation/
│   │       │   ├── mod.rs             文案、显示格式与渲染模块入口
│   │       │   ├── message.rs         界面可直接调用的文案接口与编译期格式检查
│   │       │   ├── render.rs          按指定或当前语言渲染 Text 及嵌套字段
│   │       │   └── display.rs         单位、键帽、数值和其他共用显示格式
│   │       └── locales/
│   │           ├── mod.rs              按语言登记表组合译文模块
│   │           ├── language.rs          当前显示语言
│   │           ├── zh-hans.rs          简体中文界面及宿主诊断，文案键按功能和手柄系列添加前缀
│   │           ├── zh-hant.rs          繁体中文界面及宿主诊断
│   │           ├── en.rs               英文界面及宿主诊断
│   │           ├── ja.rs               日文界面及宿主诊断
│   │           ├── ko.rs               韩文界面及宿主诊断
│   │           ├── fr.rs               法文界面及宿主诊断
│   │           └── de.rs               德文界面及宿主诊断
│   ├── padnorm-gamepad/src/           手柄控件、输入与触点状态、统一输出帧、型号、设备能力、隔离约定，详见 devices.md
│   ├── padnorm-sdl/                    SDL3 手柄数据源
│   │   ├── build.rs                   选择目标平台的 SDL3 运行库和缓存目录，部署运行库与许可
│   │   ├── scripts/prepare_sdl.py     校验 Windows SDL3 DLL 归档或构建 Linux x86_64 SDL3 共享库，准备对应许可
│   │   ├── src/                       动态绑定、事件泵、设备识别、统一采样及反馈
│   │   └── tests/src/devices_test.rs  虚拟手柄事件和采样验证
│   ├── padnorm-platform/               按 Cargo 编译目标选择设备、窗口、目录通知、输入及子进程操作
│   │   ├── build.rs                   按目标系统将桌面和 uinput 能力传递给核心构建入口
│   │   ├── src/                       统一手柄接管、采样分派、系统服务、目录通知、目录身份识别和平台回退，window.rs 导出窗口操作并提供各平台的标题栏按钮样式
│   │   └── tests/src/gamepad_test.rs  设备清单变更和连接身份校验
│   ├── padnorm-linux-support/          Linux x86_64 原生实现
│   │   ├── build.rs                   检查 Linux 后端支持的架构
│   │   ├── src/                       Wayland 桌面进程环境与重启、渲染适配器兼容性判断、原生窗口装饰、默认浏览器跳转、zenity 文件选择及消息对话框、目录监视、系统语言、插件进程和唤醒、设备发现、polkit 临时授权与退出恢复及虚拟输入输出
│   │   └── tests/src/                 Linux 隔离租约的设备节点身份校验及插件进程退出探测等测试支持
│   ├── padnorm-windows-support/        Windows 原生实现，src/lib.rs 声明各职责模块
│   │   ├── build.rs                   检查 Windows 后端的架构和 GNULLVM 目标，部署 UTF-8 进程清单和 LLVM-MinGW 运行库
│   │   ├── padnorm.manifest            Windows 正式程序及 LuaJIT 测试可执行文件的 UTF-8 进程代码页
│   │   ├── src/                        桌面进程启动、渲染适配器兼容性判断、原生窗口图标、边框、贴靠布局命中与最大化按钮的鼠标捕获、移动与缩放状态、最小化及系统前台状态查询、弹窗、默认浏览器跳转、文件选择及监视、目录身份识别、文件系统与 LuaJIT UTF-8 路径、系统语言、子进程与设备平台实现
│   │   └── tests/src/                  对应原生模块的单元测试，test-support 提供主包测试所需的文件共享保护、目录链接和进程退出探测
│   ├── padnorm-viiper/                 VIIPER C ABI、USB/IP 服务、虚拟端点与反馈
│   │   ├── build.rs                   通过 padnorm-build 启动构建脚本并部署 Windows/Linux VIIPER 原生运行库
│   │   ├── patch/raw.patch            固定上游源码版本的补丁，统一手柄和键鼠的输入队列、停止时的队列清理与 USB/IP 写回
│   │   ├── src/                        lib.rs 统一手柄和键鼠虚拟端点、server.rs 服务、quantization.rs 量化、dualsense.rs、nintendo_switch_pro.rs、xbox.rs 编码与反馈、error.rs 错误
│   │   ├── tests/src/lib_test.rs       协议 ABI、摇杆精度与圆形边界、按键、触点、传感器及多通道反馈
│   │   ├── tests/src/server_test.rs    本地 USB/IP 服务的端口占用与释放、虚拟设备发布与枚举、各端点短按、模拟量合并、触点切换、媒体键报告、队列溢出及释放写回
│   │   └── scripts/                    构建说明和 Windows/Linux 共用的 build_viiper_raw.py，构建脚本复用 path_safety.py 检查路径
│   └── padnorm-plugin-api/             插件声明和宿主与 Lua 交换的数据契约，详见 plugins.md
│       ├── Cargo.toml                  继承 workspace 的接口包版本、最低 Rust 版本与 Serde 依赖
│       └── src/                        lib.rs 统一导出，manifest.rs 清单、安装文件枚举及多语言名称、简介和 README 路径、config.rs 配置表单与值、input.rs 实体输入快照、frame.rs 输入输出帧和复位原因、theme.rs 配色、字体族、圆角与动效覆盖
├── plugins/                            第三方插件子模块；不自动复制到构建产物
├── scripts/                            本地工具脚本
│   ├── check_dependencies.py           用 Cargo 元数据检查各包的常规、构建和测试依赖方向、原生接口归属、Iced 入口和间接 GUI 依赖
│   └── package_release.py             供 CI 从已有 Cargo 产物（含第三方许可清单）组装 Windows/Linux 发行目录，复用 path_safety.py 检查路径
├── docs/
│   ├── plugins/                        LuaJIT 插件 SDK
│   │   ├── README.md                   清单、绑定、会话回调、主题和发布说明
│   │   ├── .luarc.json                 编辑器类型检查配置
│   │   ├── example/                    示例清单、配置和 Lua 入口
│   │   └── types/padnorm.lua           开发期类型声明
│   └── agents/                         面向智能体的分类文档
│       ├── index.md                    分类索引
│       ├── project.md                  根目录、依赖与本地资源边界
│       ├── devices.md                  SDL 采样、设备隔离与重连、虚拟输出及反馈
│       └── plugins.md                  外置能力声明、插件注册、接口契约与宿主接入职责
├── assets/                             根目录本地测试图像、SVG与UI设计稿，整个目录不入库
├── branding/                           与前端无关的应用品牌素材
│   └── padnorm-logo.svg                Windows 应用图标与左侧栏共用的标志轮廓
├── third_party/                        第三方分发依赖及其原始许可证
│   ├── THIRD_PARTY_NOTICES.md          组件和素材上游链接、锁定Rust依赖及去重许可附录，构建时复制到主程序同级
│   ├── viiper/                         libVIIPER 0.10.0 原始分发文件，raw扩展单独构建
│   │   ├── libVIIPER.dll               Windows x86_64 动态库
│   │   ├── libVIIPER.h                 原始 C 接口头文件
│   │   ├── libVIIPER.def               DLL 导出符号定义
│   │   ├── LICENSE.txt                 与官方分发包 licenses.txt 逐字节一致的组件及依赖声明
│   │   └── COPYING.txt                 VIIPER 固定源码版本的 GPL v3 全文
│   ├── hidhide/                        HidHide实体HID隔离驱动安装包与许可证
│   │   ├── HidHide_1.5.230_x64.exe     Windows x86_64 安装包
│   │   └── LICENSE.txt                 项目许可证
│   └── usbip-win2/                     USBip 0.9.8.1 驱动安装包与许可证
│       ├── USBip-0.9.8.1-x64.exe       Windows x86_64 安装包
│       └── LICENSE.txt                 项目许可证
├── .venv/                              本地 Python 虚拟环境，不入库
├── target/                             Cargo 产物、组件独立构建输出和本地发行目录，不入库
│   ├── <profile>/                      可执行文件和各组件写入的同级运行库
│   │   ├── THIRD_PARTY_NOTICES.md      padnorm-app 部署的第三方许可清单，供发行脚本取用
│   │   └── licenses/SDL3/              对应平台的 SDL3 及其编译组件许可
│   ├── sdl3/、sdl3_linux/             SDL3 Windows DLL 或 Linux 共享库、许可、归档与构建缓存
│   ├── viiper_raw/、viiper_raw_linux/  VIIPER Windows DLL 或 Linux 共享库、头文件和缓存签名
│   └── dist/                           按发布命令示例组装的发行目录
│       └── plugins/                    运行时插件目录，按来源扫描直属插件目录
│           ├── .fs-kit/<来源>/         运行时目录变更与启动恢复工作区，不参与插件扫描
│           ├── offline/                存放从清单安装或直接放入的本地插件，自动发现，新插件默认停用
│           └── online/                 自动发现在线下载安装与更新的插件目录，与本地插件同列于“已安装”分组
└── .tmp/                               本地临时文件，不入库

crates/padnorm-core/
├── Cargo.toml                          核心库包 padnorm-core 的元信息与依赖，消费平台事件与统一输入，按桌面目标启用 VIIPER
├── build.rs                            按平台声明启用桌面和 uinput 能力
├── src/                                核心库、设备、映射与设置
│   ├── lib.rs                          导出应用运行、映射、插件和设置，声明统一显示出口，合并操作与回滚错误
│   ├── integrations/
│   │   ├── mod.rs                      宿主适配模块的声明
│   │   ├── app.rs                      分派隐藏任务，启动配置与本地插件共用的目录监视线程和设备线程，在当前线程运行前端回调，停设备前后等待后台保存
│   │   ├── errors.rs                   将 fs-kit 的文件和路径错误及其他 I/O 错误转换为结构化 Text，保留原始诊断
│   │   └── output.rs                   对前端 crate 公开事件及数据，由调用方将出口传给发布方
│   ├── plugins/
│   │   ├── mod.rs                      插件模块声明与统一入口
│   │   ├── local/                      注册快照、插件偏好及安装管理
│   │   │   ├── mod.rs                  注册快照、插件偏好及安装管理的模块声明与导出
│   │   │   ├── manager.rs              按清单实例记录输入会话与主题的使用时间，统一两种来源的插件发现、安装与卸载，核验清单身份，清单损坏时核对目录标识和原始字节。停机后及移出后复核目标，提交删除后清理偏好，回滚失败时暂停对应目录
│   │   │   ├── preferences.rs          在 config/plugins.yaml 按 GUID 保存清单 ID、相对安装目录、在线仓库网址、启停、使用时间及全局配置覆盖值，按目录和身份应用偏好并清理已卸载项，逐项恢复配置值，损坏条目默认停用，整份无法恢复时保留原文并报错
│   │   │   └── registry.rs             扫描前恢复目录变更和卸载清理，保留损坏清单原始字节及目录标识、阻止处于替换或回滚中的插件启动、报告已提交目录的清理警告、按来源扫描插件，以仓库网址、GUID 和插件 ID 关联在线插件、区分可展示目录名与内部 GUID、校验 GUID 和控件 ID、识别冲突、复用已验证的未变清单、生成分类索引，发布新快照并唤醒设备线程
│   │   ├── package/                    清单与在线仓库
│   │   │   ├── mod.rs                  清单与在线仓库的模块声明与导出
│   │   │   ├── manifest.rs             本地和在线清单解析、GUID 规范化、入口脚本与安装校验、设备会话需求、声明字段诊断及相对路径校验
│   │   │   └── repository.rs           固定官方源与第三方源配置、第三方源按url三方合并（草稿改过优先、外部其它改动保留）、并行获取多语言YAML索引并记录独立错误和成功时间、在单个仓库内按 GUID 和 ID 去重、按发布网址、GUID、插件 ID 和版本校验并复用清单、按清单相对路径获取预览图标与 README、比较点分数字版本、按manifest相对files列表下载且不绑定服务器
│   │   └── runtime/                    宿主、工作进程与 Lua 会话
│   │       ├── mod.rs                  宿主、工作进程与 Lua 会话的模块声明与导出
│   │       ├── host.rs                 依据已注册清单实例复用工作进程、输入、输出与失败状态，共用进程通信，分别管理主题刷新通知及输入会话的设备唤醒、警告和语言订阅，维护会话阶段、超时、重算、诊断和回收
│   │       ├── lua.rs                  可信LuaJIT、输入会话的host.warn及通用host.error、通过平台文件系统接口传递插件目录和模块搜索路径、host.config全局值与逻辑控件config局部值、Init建立稳定host.curves函数、Process更新当前曲线数据、host.language与可选language_changed回调、独立theme回调、host.request_theme_update通知及主题值反序列化、返回值转换与异步任务取消
│   │       ├── protocol.rs             共享输入快照、主题刷新请求和结果及宿主与子进程的消息收发，私有协议传递结构化宿主错误
│   │       └── worker.rs               同EXE隐藏入口，在LocalSet执行Lua回调并在常驻主题会话中重复求值，记录Lua计时起点，按序应答输入及转发主动重算通知
│   ├── mapping/                        抽象映射、实体输入与原生输出
│   │   ├── mod.rs                      映射模块声明与导出入口
│   │   ├── shared/
│   │   │   ├── mod.rs                  映射共用类型与输出同步模块声明
│   │   │   ├── injection.rs            Linux uinput 键鼠共用的边沿同步和失败处理
│   │   │   └── validation.rs           映射配置校验的结构化错误，曲线错误提示使用实际校验范围
│   │   ├── gamepad/                    手柄接管及映射，设备边界详见devices.md
│   │   │   ├── mod.rs                  抽象手柄映射、设备运行时和输出端点衔接入口
│   │   │   ├── mapper/
│   │   │   │   ├── mod.rs              手柄映射模块声明与导出
│   │   │   │   ├── mapping.rs          按实时输入能力启用绑定、按轴统一合成、四层行为与 Shift、热更新时重算输入基线并保留未变绑定的状态、按活动区域决定触点直通并合并体感
│   │   │   │   └── contributions.rs    插件输入与输出共用按层预解析的绑定、曲线及局部参数，处理按键分组与归属，同次采样共用含触点和体感的原始输入
│   │   │   ├── controls/
│   │   │   │   ├── mod.rs              控件处理模块声明与导出
│   │   │   │   ├── axes.rs             摇杆和扳机的死区、预设曲线强度、控制点编辑排序及限斜率三次插值、数字扳机按处理后行程判定触发、插件贡献和响应预览
│   │   │   │   ├── buttons.rs          按键绑定与校验、连发、切换及输入基线复位
│   │   │   │   ├── parameter.rs        数值参数的范围及写回规则
│   │   │   │   ├── target.rs           绑定目标与虚拟输出协议支持判断
│   │   │   │   └── touchpad.rs         单块物理板整板及左右分区的轻触和按压配置
│   │   │   ├── device/
│   │   │   │   ├── mod.rs              设备运行入口与隔离设置
│   │   │   │   ├── hiding.rs           复核自动接管意图，将设备隔离、租约与原生监护接到应用设置和诊断
│   │   │   │   ├── error.rs            设备运行、虚拟端点及原生协议错误
│   │   │   │   ├── session.rs          接收接管首帧、切换手柄、键鼠端点后台交接与回收、挂接期间的状态暂存与顺序提交、独立重试、失败回退与反馈
│   │   │   │   ├── worker.rs           消费平台设备事件与采样、按型号应用共享映射快照、会话启停、目录切换期间的插件暂停与转发统计
│   │   │   │   ├── active.rs           提交映射和插件处理后的手柄状态，每帧同步一次键鼠，切换虚拟手柄前临时释放键鼠输出
│   │   │   │   └── status.rs           经统一显示出口发布实体清单、单设备会话与电量、已记忆设备和插件状态的变更，保留结构化失败详情
│   │   │   └── outputs/                统一虚拟端点与宿主会话的衔接
│   │   │       ├── mod.rs              宿主输出模块声明与导出
│   │   │       └── viiper.rs           打开虚拟端点、转换 VIIPER 错误与重连清理诊断
│   │   ├── keyboard/
│   │   │   ├── mod.rs                  键盘模块声明与导出
│   │   │   ├── state.rs                键盘目标、键帽标识、期望按键状态与 HID 键位编码
│   │   │   └── native.rs               按修饰键顺序提交 Linux uinput 键盘边沿
│   │   ├── mouse/
│   │   │   ├── mod.rs                  鼠标模块声明与导出
│   │   │   ├── state.rs                鼠标按钮、四向滚轮目标与 HID 相对量编码
│   │   │   └── native.rs               提交 Linux uinput 鼠标按钮与滚轮边沿
│   │   └── system/
│   │       ├── mod.rs                  系统映射模块声明与导出
│   │       └── shift.rs                定义配置、映射和界面共用的 Shift 层列表，处理层级捕获、优先级、放行和按来源解除捕获
│   ├── files/
│   │   ├── mod.rs                     目录发现与核心配置持久化入口，底层文件操作直接使用 fs-kit 包
│   │   ├── background.rs              后台任务、保存登记、向传入的出口投递保存错误及退出等待
│   │   ├── store.rs                   EXE 同级配置路径、按类型默认值生成 settings.yaml、合并配置顺序、核对激活项、写锁外校验偏好并在并发修改时重新合并、有效设置缓存、热加载及原子保存、生效后同步插件语言
│   │   ├── catalog.rs                 枚举插件和映射文件，按统一的配置名规则为导入与复制避让重名，合并侧栏顺序，启动时补齐默认配置，激活文件缺失时回退、损坏且无法修复时备份后原地重置，统一加载和修复映射，分开核对激活路径与文件内容，处理导入导出和回滚
│   │   └── watch.rs                   统一监听 config 与 plugins（含 offline 和 online），按变化更新列表和偏好，向界面与设备分发映射快照
│   └── settings/
│       ├── mod.rs                     设置与映射配置模型的声明和导出
│       ├── configuration.rs           核心设置、设备记忆和配置顺序与激活项的 YAML 模型、三方冲突校验、配置名按 Unicode 小写去重、后缀识别与默认项置顶、按平台规则合并和更新设备记录、校验与字段修复、系统语言和插件语言切换通知
│       └── profile.rs                 各型号共用的四层按键与轴、触摸板和局部插件参数，解析默认输出并按输出能力生成映射快照，负责 YAML 编解码、层头恢复、拒绝层位不明的修复、损坏块隔离、逐项修复与三方合并
└── tests/                                     正式模块单元测试，文件名加_test后缀
    ├── build_test.rs                          验证 fs-kit 的原生产物复制和目录链接拒绝规则
    └── src/                                   目录同src一一对应，测试用例与辅助实现经#[path]声明挂回所属模块，仅测试构建编译
        ├── integrations/
        │   ├── app_test.rs                   验证设备退出前后等待已登记的后台保存
        │   ├── errors_test.rs                    结构化文件错误、路径上下文及清理失败诊断
        │   └── output_test.rs                    验证通知仅交给传入的接收方
        ├── mapping/
        │   ├── gamepad/
        │   │   ├── mapper/mapping_test.rs          直接用实体输入和映射输出验证重映射、连发与切换、触摸板、插件贡献、热重载与 Shift 切层
        │   │   ├── controls/
        │   │   │   ├── axes_test.rs               死区边界、数值精度、曲线与扳机阈值
        │   │   │   └── buttons_test.rs            连发周期、抖动与参数钳制
        │   │   └── device/
        │   │       ├── hiding_test.rs             取消自动接管后的记忆写入、隔离租约恢复与离线设备保留
        │   │       ├── session_test.rs            键鼠挂接期间的短按与滚轮、取消与失败重试、退出后端点回收、队列饱和与释放超时
        │   │       └── status_test.rs             实体重枚举与自动接管重试边界
        │   ├── keyboard/
        │   │   ├── state_test.rs                  跨位集字的独立按键状态
        │   │   └── native_test.rs                 Linux 键盘空同步、失败释放重试与修饰键失败中止
        │   └── mouse/native_test.rs               Linux 鼠标滚轮边沿清除与重复释放
        ├── plugins/
        │   ├── local/manager_test.rs         双来源自动发现与默认停用、清单选择与本地和在线安装、仓库归属、停机期间目录替换及回滚、强制终止子进程后的启动恢复、启用期间并发保存接管记录和加载主题、主题使用时间持久化、损坏清单卸载及偏好清理重试
        │   ├── local/preferences_test.rs     损坏偏好的可识别条目恢复
        │   ├── local/registry_test.rs        测试用内存注册、清单、控件索引、映射保留与资产路径
        │   ├── package/repository_test.rs    清单与预览 PNG 获取、数字版本比较、任意服务器下载及路径拒绝、第三方源保存
        │   ├── runtime/host_test.rs          SDK 示例清单、配置与摇杆缩放、主题回调与主动刷新、语言热更新、worker重用、进程回收及JIT超限，通过平台夹具独立确认进程退出
        │   └── runtime/lua_test.rs           外置JIT模块、FFI、异步任务与复位，提供模拟同步阻塞和获取子进程 PID 的 Lua 测试入口
        ├── files/
        │   ├── background_test.rs                应用后台保存任务排空与失败通知
        │   ├── store_test.rs                     核心偏好、映射记忆落盘与热加载
        │   ├── catalog_test.rs                   配置编辑、默认项置顶、缺层保护、编码损坏时切换与启动重置、跨型号目录隔离与导入导出、Unicode 重名处理、冲突及回滚
        │   └── watch_test.rs                     启动基线、目录热加载、记忆设备同步、修复及错误通知
        └── settings/
            ├── configuration_test.rs              默认值、已知字段修复及设备目录隔离
            └── profile_test.rs                    完整四层配置往返、各型号的默认输出与指定输出、绑定与自身切层校验

crates/padnorm-app/
├── Cargo.toml                          声明 padnorm 二进制，frontend 依赖当前选用 padnorm-gui
├── build.rs                            嵌入 Windows 图标和版本资源，将第三方许可清单复制到主程序同级
└── src/main.rs                         声明 Windows 图形子系统，调用选定前端的 launch

crates/padnorm-gui/
├── Cargo.toml                          桌面前端库及其 Iced 等依赖声明
├── src/
│   ├── ui/                             桌面会话、窗口、工作区与功能页面
│   │   ├── mod.rs                      界面模块声明与应用窗口入口
│   │   ├── app/                        桌面会话与界面共享服务
│   │   │   ├── mod.rs                  桌面会话与共享服务的模块声明及导出
│   │   │   ├── unavailable.rs          非桌面目标的启动错误提示与退出状态
│   │   │   ├── display.rs              启动桌面会话，初始化显示出口和语言，注册显卡兼容性检查，向窗口、终端与弹窗队列分发事件
│   │   │   ├── animation.rs            订阅窗口后台状态，向 SVG 动画提供暂停、移动与缩放状态
│   │   │   ├── configuration.rs        读取、修复和原子写入 EXE 同级 config/gui.yaml，管理主题、字体、调试预览、窗口尺寸、共享侧栏宽度和映射与插件页各自的分栏宽度
│   │   │   ├── dialog.rs               映射配置导入、导出及本地插件安装的文件选择，按当前语言提供选项，统一打开项目与 README 中的网页链接
│   │   │   ├── task.rs                 直接投递单次后台任务结果，仓库进度与 GUI 配置监视共用有界消息队列，管理操作状态与重试延时
│   │   │   └── theme.rs                维护主题会话、订阅、身份和内容版本，提供界面控件尺寸和间距，统一应用配色、圆角、动效和字体，优先使用用户选择的已安装字体，转换为 Iced 控件及 SVG 样式
│   │   ├── messages/
│   │   │   ├── mod.rs                  桌面前端通知模块声明与导出
│   │   │   ├── popup.rs                按当前语言组合通知分类与正文，将通知批次与致命错误渲染为系统弹窗
│   │   │   └── queue.rs                通知去重与批处理、独立消费线程和退出排空
│   │   ├── window/                     窗口生命周期与工作区布局
│   │   │   ├── mod.rs                  窗口模块声明与启动入口导出
│   │   │   ├── state.rs                订阅核心事件、主题通知、编辑结束事件与 gui.yaml 快照，应用插件主题时登记使用时间，更新窗口标题、主题过渡与连续刷新，退出时关闭刷新并保存布局
│   │   │   ├── layout.rs               管理共享侧栏收展与宽度，独立恢复各页分栏，缩放时优先调整映射页手柄图或插件页详情，约束拖动边界、最小尺寸、窄窗口横向滚动和下拉菜单范围
│   │   │   ├── view.rs                 组合标题栏、左栏、工作区和主题过渡画面，监听窗口尺寸变化
│   │   │   └── sidebar.rs              品牌与 GitHub 仓库入口、设备与工作空间分组折叠、设备选择与接管、连接及电量、调试预览、工作空间导航与固定设置入口
│   │   ├── workspace/                  各页面共用的工作区结构与控件
│   │   │   ├── mod.rs                  工作区视图、编辑历史和公共控件的模块声明及导出
│   │   │   ├── view.rs                 View 组合页头、正文与可选属性，将页面消息映射到调用方
│   │   │   ├── controls.rs             组合通栏页头、搜索框和草稿操作，统一设置与其他配置的滚动面板、折叠分组及缩进，提供与 README 共用的居中内容区
│   │   │   ├── history.rs              各页独立使用的草稿历史，合并同一手势的连续编辑，监听鼠标、触摸、键盘与失焦事件以结束编辑
│   │   │   └── plugin.rs               插件文案的语言及非 GUID 目录名回退，插件管理与映射共用的配置表单，按输入能力列出可选控件
│   │   ├── pages/
│   │   │   ├── mod.rs                  功能页面、配置目录与页面导航的模块声明及导出
│   │   │   ├── router/                 页面导航与共享数据更新
│   │   │   │   ├── mod.rs              导航模块声明与导出
│   │   │   │   ├── state.rs            切换映射、其他配置、插件和设置页面，维护前进后退历史，分发编辑结束事件、注册快照与工作区视图，按需刷新在线仓库，订阅主题与当前插件 README
│   │   │   │   └── repositories.rs     插件与设置共用的在线仓库刷新、按本次刷新来源过滤过期结果、预览 PNG 校验与解码、图标缓存及回收
│   │   │   ├── catalog/                左栏配置列表与跨页共享的映射配置状态
│   │   │   │   ├── mod.rs              配置列表模块声明与导出
│   │   │   │   ├── state.rs            管理设备选区与各型号配置基线，统一接收目录操作和映射保存的完成消息，排序期间允许编辑草稿，过滤过期结果并补同步外部修改
│   │   │   │   ├── list.rs             左侧配置分组折叠、拖动排序与固定默认项、配置名称和图标显示
│   │   │   │   └── menu.rs             新增导入、重命名复制导出及重置删除菜单，维护当前输入行
│   │   │   ├── plugin/
│   │   │   │   ├── mod.rs              插件页面模块声明及导出
│   │   │   │   ├── state/
│   │   │   │   │   ├── mod.rs          状态与消息模块声明及导出
│   │   │   │   │   ├── local.rs        后台统计本地安装包大小，校验 PNG 路径、复用图片句柄并记录图标警告
│   │   │   │   │   ├── message.rs      搜索、分组折叠、状态筛选、排序、配置编辑与历史操作、插件管理及后台结果消息
│   │   │   │   │   ├── page.rs         维护注册快照及对应的本地资源，按本地目录或仓库网址、GUID 和插件 ID 定位选中项，仅对插件配置草稿记录历史，独立处理启停、卸载、本地清单安装与在线安装更新
│   │   │   │   │   └── readme.rs       按当前语言选择本地或在线 README，仓库刷新后重试该来源的失败请求并丢弃过期结果
│   │   │   │   └── view/
│   │   │   │       ├── mod.rs          插件视图模块声明
│   │   │   │       ├── layout.rs       组合草稿操作页头、插件列表与选中项详情
│   │   │   │       ├── list.rs         分列已安装目录与在线仓库，保留全部本地目录，在线安装后只关联原仓库的同一插件，统一搜索、筛选和排序，提供分组折叠、本地安装与在线刷新入口
│   │   │   │       ├── components.rs   固定搜索框、漏斗筛选与排序、插件图标，按安装与启停状态选用普通、弱化或带下载按钮的列表项
│   │   │   │       ├── title.rs        固定详情标题、作者与简介，按来源和安装状态提供安装、检查更新、更新、启停和卸载操作
│   │   │   │       ├── metadata.rs     展示插件标识符、版本、来源、安装包大小和许可证
│   │   │   │       ├── diagnostics.rs  展示当前插件的运行状态、加载错误和图标警告
│   │   │   │       └── properties.rs   组合固定标题与分隔线、左侧居中 Markdown 与右侧信息和全局配置，两栏独立滚动
│   │   │   ├── setting/
│   │   │   │   ├── mod.rs              设置页模块声明与导出
│   │   │   │   ├── state/
│   │   │   │   │   ├── mod.rs          状态与消息模块声明及导出
│   │   │   │   │   ├── message.rs      设置搜索、折叠、草稿编辑与历史操作、保存重载、主题刷新通知及后台结果
│   │   │   │   │   └── page.rs         管理仓库、语言、外观与已记忆设备的草稿和历史，合并外部变更，协调核心与 GUI 配置保存重载、主题校验、回退及过期结果过滤
│   │   │   │   └── view/
│   │   │   │       ├── mod.rs          设置视图模块声明与导出
│   │   │   │       ├── layout.rs       组合通栏搜索与草稿操作，按分组及设置项过滤三个可折叠分组，提供共用删除按钮
│   │   │   │       ├── repositories.rs 仓库来源提示、官方标记及索引状态，添加、启停或移除第三方仓库
│   │   │   │       ├── mappings.rs     持久映射总开关、已记忆设备筛选与移除
│   │   │   │       └── appearance.rs   语言、主题及界面字体选择，列出跟随主题选项与已安装的系统字体族
│   │   │   └── mapping/
│   │   │       ├── mod.rs              映射页面、工作区和控件选区的模块声明及导出
│   │   │       ├── state/
│   │   │       │   ├── mod.rs          状态与消息模块声明及导出
│   │   │       │   ├── message.rs      选区与层切换、草稿撤销重做、绑定和曲线编辑及后台结果消息
│   │   │       │   ├── page.rs         维护映射草稿、按槽位处理插件配置、跨层编辑历史和差异，同步配置基线并处理外部修改冲突
│   │   │       │   ├── selection.rs    按设备能力和触摸板分区筛选可用选区，识别轴及插件绑定槽位
│   │   │       │   └── workspace.rs    按型号管理草稿与编辑历史，分发编辑和保存消息并应用目录基线，单独维护其他配置的折叠状态，仅保留当前和上一个已出图型号的绘制缓存
│   │   │       └── view/
│   │   │           ├── mod.rs          映射视图模块声明与导出
│   │   │           ├── layout.rs       组合配置页头、层选择、手柄图与当前控件属性，为手柄图和属性栏提供共用的草稿视图与可用绑定，切换设备时保留旧图并锁定输入，未选设备或加载中显示空状态
│   │   │           ├── other_config.rs 复用映射页头和设置页折叠分组，按输出型号与各物理触摸板展示当前草稿的输出模式和分区开关
│   │   │           ├── diagram.rs      按当前型号和视口请求手柄图并回收旧布局和纹理，声明引线分层、控件位置与命中区域，管理标志避让区域、分档纹理、映射目标图标及结构化 SVG 错误
│   │   │           ├── positions.rs    按 YAML 四侧控件组排列固定尺寸按钮
│   │   │           ├── properties.rs   实体控件属性及布局外按键与触摸板区域选择、按输出能力选择手柄目标及扳机模式、数字扳机触发行程调节和曲线预览、摇杆与扳机比例值的显示和编辑换算、映射参数与局部插件配置
│   │   │           └── icons.rs        映射选区的控件名称、实体图标与映射目标图标，触摸板分区优先显示轻触改绑，其次按压，均未改绑时显示原分区
│   │   ├── assets/                     品牌标志、界面图标、输入图标及手柄轮廓和布局
│   │   │   ├── mod.rs                  声明素材分类模块，由前端库入口加载
│   │   │   ├── logo/                   品牌标志素材
│   │   │   │   └── mod.rs                嵌入左侧栏使用的品牌标志
│   │   │   ├── navigation/             标题栏、GitHub 官方 Invertocat、页面入口、菜单与选择图标
│   │   │   │   ├── mod.rs                嵌入导航图标
│   │   │   │   └── Vector/              导航 SVG 素材
│   │   │   │       ├── ellipsis.svg         更多操作菜单的横向三点图标
│   │   │   │       ├── file.svg             未激活映射配置的文件图标
│   │   │   │       ├── gamepad.svg          侧栏设备和映射页入口
│   │   │   │       ├── plugin.svg           插件页入口和插件映射目标，支持按主题改色
│   │   │   │       ├── settings.svg         侧栏设置入口的齿轮图标
│   │   │   │       ├── sliders-horizontal.svg 侧栏其他配置入口图标
│   │   │   │       ├── chevron-down.svg     文字与图标下拉选择器共用的箭头
│   │   │   │       └── triangle-down.svg    分组标题的等边三角形
│   │   │   ├── action/                 操作图标
│   │   │   │   ├── mod.rs                嵌入操作图标
│   │   │   │   └── Vector/              操作 SVG 素材
│   │   │   │       ├── check.svg        从Pen导出的保存确认图标
│   │   │   │       ├── copy.svg         配置复制的白色叠页图标
│   │   │   │       ├── download.svg     在线插件安装、更新与配置导入共用图标
│   │   │   │       ├── export.svg       配置导出的向上箭头图标
│   │   │   │       ├── funnel.svg       插件搜索框的筛选与排序菜单图标
│   │   │   │       ├── hard-drive-download.svg  从本地清单安装插件
│   │   │   │       ├── pencil.svg       配置重命名的白色编辑图标
│   │   │   │       ├── plus.svg         添加第三方仓库与新建映射配置共用图标
│   │   │   │       ├── power.svg        启用与禁用插件
│   │   │   │       ├── redo.svg         重做草稿编辑
│   │   │   │       ├── refresh-cw.svg   刷新在线插件列表与检查更新
│   │   │   │       ├── rotate-ccw.svg   恢复并重载配置及重置当前控件
│   │   │   │       ├── search.svg       插件列表与设置页头的搜索图标
│   │   │   │       ├── trash.svg        配置删除、插件卸载、移除仓库或已记忆设备的共用图标
│   │   │   │       ├── undo.svg         撤销草稿编辑
│   │   │   │       └── x.svg            取消映射配置的创建或重命名
│   │   │   ├── gamepad/                 手柄轮廓与映射布局
│   │   │   │   ├── mod.rs               按型号配对嵌入轮廓 SVG 和布局 YAML
│   │   │   │   ├── Nintendo Switch/     Nintendo Switch Pro 和 Nintendo Switch 2 Pro 各自的轮廓与布局，二代另有 C 键和背键
│   │   │   │   ├── PlayStation Series/  DualSense、DualSense Edge 和 DualShock 4 使用的轮廓及布局
│   │   │   │   ├── Steam Controller/    Steam Controller 轮廓与布局
│   │   │   │   └── Xbox Series/         Xbox 360、Xbox One S 和通用手柄共用的 Xbox Series S 轮廓及同名布局
│   │   │   ├── keys/                    映射页和插件配置共用的按键图标与名称
│   │   │   │   ├── mod.rs               键鼠、系统按键、手柄及插件按键图标入口
│   │   │   │   ├── gamepad/             手柄控件图标、本地化名称与映射目标
│   │   │   │   │   ├── mod.rs           声明手柄图标、名称与映射目标模块
│   │   │   │   │   ├── icons.rs         按手柄型号统一查找轮廓、布局和按键素材，查询按键、摇杆和触摸板图标并换色
│   │   │   │   │   ├── labels.rs        按图标所属系列和手柄型号提供按键名称，按实体触摸板数量提供分区和动作名称
│   │   │   │   │   └── target.rs        解析映射目标并统一为 SVG 图标换色，插件 PNG 保留原色，手柄按键默认使用实体型号的图标和名称，仅在明确指定且输出支持该键时改用输出型号
│   │   │   │   ├── Keyboard & Mouse/    mod.rs 声明 Vector/ 下的键盘和鼠标图标
│   │   │   │   ├── Nintendo Switch 2/  mod.rs 为两代 Switch Pro 配对各自的轮廓与布局，共用按键和摇杆图标
│   │   │   │   ├── PlayStation Series/  mod.rs 声明 PlayStation 共用素材和 DualSense、Edge、DualShock 4 的专属按键与触摸板图标
│   │   │   │   ├── System/              mod.rs 按层声明 Vector/ 下的 Shift0–Shift3 图标
│   │   │   │   ├── Steam Controller/    mod.rs 使用 Steam Deck 素材声明按键、双触摸板、握把与摇杆图标
│   │   │   │   └── Xbox Series/         mod.rs 声明 Xbox 360 按键、摇杆及 Xbox 背键图标
│   │   │   └── status/                 状态与提示图标
│   │   │       ├── mod.rs                嵌入状态图标
│   │   │       └── Vector/              状态 SVG 素材
│   │   │           ├── battery.svg          设备卡片的电池外壳
│   │   │           ├── circle-dot.svg       当前映射配置的激活标记图标
│   │   │           ├── circle-x.svg         从Pen导出的插件单条错误诊断图标
│   │   │           └── shield-check.svg     从Pen导出的官方来源标记图标
│   │   └── titlebar/                   应用导航与平台提供的窗口按钮
│   │       ├── mod.rs                  标题栏模块声明与导出
│   │       ├── state.rs               窗口事件、等待主题与 Windows 首轮重绘后显示并激活、最大化状态、按钮悬停动画和贴靠区域同步
│   │       └── view.rs                组合收展、后退与前进按钮和窗口拖动、双击入口，向共用窗口按钮传递平台样式、状态和消息
│   └── lib.rs                         声明素材与界面模块，导出由平台选择的启动入口
└── tests/src/                          镜像前端源码目录，单元测试经 #[path] 挂载
    └── ui/
        ├── mod_test.rs                        准备默认映射、收集测试事件并推进弹层动画
        ├── app/
        │   ├── task_test.rs                   有界队列背压下的后台进度与完成消息顺序
        │   └── theme_test.rs                  插件字体优先级、动效覆盖、主题刷新控制器纹理与 GPU 光晕
        ├── messages/queue_test.rs             弹窗通知顺序、去重与退出排空
        ├── workspace/history_test.rs          连续拖动合并、回到原值、撤销重做及新编辑清除重做分支
        ├── pages/
        │   ├── router/
        │   │   ├── state_test.rs             供窗口测试核对页面与左栏选中型号是否一致
        │   │   └── repositories_test.rs      在线仓库过期增量与完成结果过滤、预览 PNG 与 README 加载和图标缓存回收
        │   ├── catalog/
        │   │   ├── state_test.rs              基线加载与错误隔离、跨页后台同步、配置分组折叠与行高、配置操作busy守卫与写回语义、改名保护与取消、过期Synced代际守门、busy期间外部修改暂存重读补同步、结构化通知断言
        │   │   └── menu_test.rs               配置菜单目标、关闭时机与定位
        │   ├── mapping/
        │   │   ├── state/
        │   │   │   ├── page_test.rs          扳机按压与轴插件配置隔离、触摸板分区、跨层和输出模式编辑的撤销重做、草稿与外部基线冲突及逐层差异
        │   │   │   └── workspace_test.rs     按型号建草稿与消息路由、目录基线同步
        │   │   └── view/
        │   │       ├── diagram_test.rs       设备与配置切换连续帧、最小化时流光进度保留、旧图淘汰、布局覆盖、外部路由、近期尺寸复用、引线命中、实际手柄素材的描边、触摸板分区、高亮及外发光
        │   │       ├── positions_test.rs     四侧控件组顺序、自动排位和控件覆盖校验
        │   │       ├── icons_test.rs         默认与显式输出的按键名称和图标、不支持目标的回退及触摸板分区图标优先级
        │   │       └── properties_test.rs    属性栏首帧、曲线与数值编辑、下拉菜单惰性构建和滚动隔离
        │   ├── plugin/
        │   │   └── state/
        │   │       ├── local_test.rs         安装包大小、本地 PNG 解码、图标警告、缓存复用及路径链接校验
        │   │       ├── page_test.rs          插件配置编辑与撤销重做、基线变化时清理草稿和历史、选区与注册快照同步
        │   │       └── readme_test.rs        按仓库重试失败的 README、保留成功缓存并忽略旧响应
        │   └── setting/
        │       └── state/page_test.rs        主题过期结果、设置保存与外部变更合并、设备移除的撤销重做及晚到索引
        └── window/
            ├── state_test.rs                  侧栏显隐与页面历史、窗口启动、主题切换与连续刷新、配置热加载与布局写回
            ├── layout_test.rs                 窗口尺寸恢复、共享侧栏收展与中途反向、映射与插件页独立分栏、缩放优先级及最小宽度约束
            ├── view_test.rs                   多语言标题栏、工作区控件布局、README 选取、内容限宽和插件分栏滚动区域
            └── sidebar_test.rs                设备选择、调试预览与电量渲染
```

只允许修改目录树
