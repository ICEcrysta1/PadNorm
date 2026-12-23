# 设备

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

```text
crates/
├── padnorm-gamepad/src/
│   ├── lib.rs                       与平台无关的手柄数据类型、映射后的轴输出与摇杆边界及量化方式、含触点和体感的统一输出帧和虚拟输出错误
│   ├── controls.rs                  按 SDL 控件身份统一声明按键、配置名称和插件控件，定义轴、物理触摸板、分区、动作、半区判定和定长控件表
│   ├── discovery.rs                 实体身份、连接、电量、设备信息和成功接管的输入类型记录
│   ├── inputs.rs                    控件采样、按物理板保存触点身份、压力和区域历史，分离原生按压与普通按钮、体感采样及轴归一化
│   ├── isolation.rs                 平台隔离与宿主设置、诊断和清理的约定
│   └── models.rs                    输入类型与离线布局、在线输入能力、各板槽数与按压来源、实体扳机采样阈值、默认虚拟输出、手柄和键鼠的 USB 身份、输出协议能力及新建映射的默认目标
├── padnorm-sdl/
│   ├── build.rs                     部署对应平台的 SDL3 运行库与许可
│   ├── scripts/prepare_sdl.py       校验 SDL3 归档、准备平台运行库及许可
│   ├── src/
│   │   ├── lib.rs                   平台实体身份和产品名称解析接口、动态库错误
│   │   ├── api.rs                   SDL3 动态符号绑定
│   │   ├── devices.rs               按需初始化手柄子系统、泵送有序事件、热插拔和重开、身份复核、按 SDL 类型和 USB 身份识别设备、按板与手指槽更新触点、重载时保留有效身份和位置历史、刷新控件能力和传感器、按当前连接解释原始电量读数、转发反馈并区分能力缺失和临时失败
│   │   └── input.rs                 SDL 按键、摇杆及扳机转换为统一输入
│   └── tests/src/devices_test.rs    延迟初始化、虚拟手柄热插拔、控件事件、触摸板、传感器及连接方式变化时的电量显示
├── padnorm-platform/src/
│   ├── lib.rs                       按编译目标提供设备发现、实体隔离、虚拟 USB 输出及 uinput 提交接口
│   └── gamepad.rs                   按平台路径规则查询设备记录、发布实体清单、选择恢复候选、接管和切换输出时核验首帧所属连接、检查隔离监护、分派当前连接的采样、震动续期及震动和灯色的失败重试
├── padnorm-platform/tests/src/gamepad_test.rs  清单刷新、重新到达和布局变更
├── padnorm-windows-support/src/
│   ├── discovery.rs                 Windows 设备树、按本地 USB/IP 服务和总线核对主控端口及输出接口、实体产品名称、SDL XInput 槽位与实体 XUSB 接口的唯一关联、USB/蓝牙连接类型与接口变更通知
│   ├── hiding.rs                    设备接管顺序、XUSB 按记忆的输入类型恢复并复核 SDL 识别结果、仅非蓝牙 XInput 设备可暂停让出 Xbox 槽位、重枚举后先隔离新接口再重启关闭旧句柄、按任务分配暂停和监护事件、同步隔离实例、监护退出后接手未完成的恢复及暂停后的单次恢复
│   ├── virtual_usb.rs               手柄和键鼠统一挂接就绪确认及 Xbox 槽位核对、USB/IP 重连清理与子进程回收
│   └── wait.rs                      唤醒事件和设备循环的高精度等待
├── padnorm-linux-support/src/
│   ├── discovery.rs                 SDL 路径、sysfs 实体身份和产品名称、USB/蓝牙连接类型、虚拟设备过滤及同一实体的 hidraw 与 evdev 隔离清单
│   ├── hiding.rs                    polkit 临时授权、授权进程监测与残留状态恢复、SDL 接口重选、evdev 与 hidraw 隔离租约及挂接前后的设备节点身份校验
│   ├── permissions.sh               内嵌的 Linux 授权任务，管理临时 ACL 和 udev 规则、回环 USB/IP 挂接及退出清理
│   ├── input.rs                     通过匿名套接字交付 uinput 虚拟键鼠句柄，提交 evdev 键码与相对事件
│   ├── virtual_usb.rs               发布虚拟端点并通过当前授权会话挂接 USB/IP
│   └── wait.rs                      eventfd 唤醒及可中断等待
├── padnorm-linux-support/tests/src/hiding_test.rs  隔离期间设备节点消失和同名替换
├── fs-kit/src/wait.rs               Windows 设备与 SDL 共用的限时重试、就绪探测与可中断等待
└── padnorm-viiper/
    ├── build.rs                     通过 Python 构建并部署对应平台的运行库
    ├── patch/raw.patch              分离端口绑定和设备发布、查询实际端口、同步总线访问、保留 API 解析流路径时预读的输入、修正高速轮询间隔、验证 DualSense 产品标识与键盘报告、在 C 接口和 USB/IP 轮询之间统一各端点的状态合并、按序交付、停止时丢弃积压及中立报告写回
    ├── src/
    │   ├── lib.rs                   手柄与键鼠共用虚拟端点和 VIIPER C ABI 分派，按需注册反馈后发布设备，按协议编码提交映射帧及释放设备
    │   ├── server.rs                定位并复用运行库、绑定 USB/IP 端口、分配总线、按设备合并各协议的分通道反馈及退出清理
    │   ├── quantization.rs          按各协议摇杆位宽量化并校验圆形边界
    │   ├── dualsense.rs             DualSense、Edge、DualShock 4 编码与反馈，单板保留原生槽，双板映射左右半幅并按接触顺序补空槽，换指先释放再补位
    │   ├── nintendo_switch_pro.rs   Nintendo Switch Pro 系列的编码与反馈，当前输出为 Nintendo Switch 2 Pro
    │   ├── xbox.rs                  Xbox 360 编码与反馈
    │   └── error.rs                 USB/IP 和虚拟端点错误
    ├── tests/src/lib_test.rs        各协议的摇杆量化与圆形边界、扳机、按键、触点和传感器编码，震动与灯色分通道更新
    ├── tests/src/server_test.rs     离线查询手柄和键鼠的 USB/IP 设备清单，验证全部端点的短按、队列溢出、模拟量合并、触点切换、键鼠报告、释放写回、运行库复用、服务并存、总线号分配、端口释放及占用后重试
    └── scripts/                     build_viiper_raw.py 运行手柄、键鼠、USB/IP 及端点队列回归测试并构建 Windows DLL 与 Linux x86_64 共享库，BUILD.md 记录流程

crates/padnorm-core/src/mapping/gamepad/
├── device/
│   ├── mod.rs                        设备运行入口与隔离设置
│   ├── error.rs                      设备运行、虚拟端点及原生协议错误，保留消息标识、字段及原始错误
│   ├── worker.rs                     消费平台推送的清单和样本、按输入型号应用共享映射快照并解析默认输出、启停映射会话、阻止重连时启动正在替换的插件、监护中断时停止映射和统计耗时
│   ├── active.rs                     每帧按插件与映射合并后的结果同步一次键鼠，切换虚拟手柄前临时释放键鼠输出
│   ├── status.rs                     经设备线程传入的显示出口发布实体清单、接管阶段、电池状态、已记忆设备和插件状态的变更及结构化错误，同一连接中的未知读数保留最近有效状态
│   ├── session.rs                    绑定平台首帧和虚拟手柄、键鼠端点后台挂接与释放、挂接期间的状态暂存与顺序提交、独立限频重试、切换失败回退与转发反馈
│   └── hiding.rs                     持久隔离设置、自动接管首帧及写入记忆前复核恢复意图、结构化诊断
├── mapper/
│   ├── mod.rs                        手柄映射模块声明与导出
│   ├── mapping.rs                    按实时输入能力启用绑定、汇总各层键鼠需求、热更新时重算输入基线并保留未变绑定的状态、逐帧映射与抽象输出、按各板活动区域决定触点直通并合并体感
│   └── contributions.rs              插件输入帧、按键归属、停止或失败时撤销绑定、原始触点与体感共享及异步贡献
├── controls/target.rs                映射目标与虚拟输出协议支持判断
└── outputs/
    ├── mod.rs                        宿主输出模块声明与导出
    └── viiper.rs                     打开统一虚拟端点，转换错误并处理重连清理诊断

crates/padnorm-core/src/mapping/
├── keyboard/native.rs               按修饰键顺序提交 Linux uinput 键盘边沿
├── mouse/native.rs                   提交 Linux uinput 按钮与滚轮边沿
└── shared/injection.rs               Linux uinput 键鼠共用的边沿同步和结构化输出错误

crates/padnorm-gui/src/ui/
├── assets/gamepad/                   手柄轮廓 SVG、控件几何及四侧控件组 YAML，触摸板半区与一体式十字键四向选区共用轮廓裁剪
│   ├── Nintendo Switch/              Nintendo Switch Pro 和 Nintendo Switch 2 Pro 各自的 SVG 与同名 YAML，画幅和共用控件对齐，二代另有 C、GL、GR
│   ├── Steam Controller/             Steam Controller 轮廓 SVG 与同名 YAML，含双触摸板选区和背键引线
│   └── mod.rs                        按型号配对嵌入轮廓 SVG 和布局 YAML
└── pages/mapping/view/diagram.rs     按实体输入型号选择手柄轮廓与布局，默认用控件名匹配 SVG 选区
```

只允许修改目录树
