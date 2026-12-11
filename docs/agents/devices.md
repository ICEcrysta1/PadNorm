# 设备

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

```text
crates/
├── padnorm-platform/src/
│   ├── lib.rs                       按编译目标提供设备发现、实体隔离、虚拟输出和输入提交接口
│   └── virtual_usb.rs               统一调用平台挂接准备及就绪检查，保留结构化输出错误
├── padnorm-windows-support/src/
│   ├── discovery.rs                 Windows 设备树、SDL XInput 槽位与实体 XUSB 接口的唯一关联、USB/蓝牙连接类型、SDL 平台配置
│   ├── hiding.rs                    设备接管顺序、Xbox 槽位优先挂接、核实已隔离的 XUSB 恢复候选、重枚举后先隔离新接口再重启关闭旧句柄、隔离租约和监护进程
│   ├── input.rs                     键盘扫描码、鼠标事件和系统输入注入
│   ├── virtual_usb.rs               Xbox 虚拟输出挂接与就绪检查、USB/IP 重连清理与子进程回收
│   └── wait.rs                      唤醒事件和设备循环的高精度等待
├── padnorm-linux-support/src/
│   ├── discovery.rs                 SDL 路径、sysfs 实体身份、USB/蓝牙连接类型及虚拟设备过滤
│   ├── hiding.rs                    evdev 独占租约，保留 SDL 输入并在结束时释放
│   ├── input.rs                     uinput 虚拟键鼠及 evdev 键码与相对事件
│   ├── virtual_usb.rs               Linux USB/IP 客户端、vhci_hcd 挂接权限及退出语义
│   └── wait.rs                      eventfd 唤醒及可中断等待
├── padnorm-wait/src/lib.rs           Windows 设备与 SDL 共用的限时重试、就绪探测与可中断等待
└── padnorm-viiper/
    ├── build.rs                     通过 Python 构建并部署对应平台的运行库
    ├── patch/raw.patch              固定上游源码版本的补丁
    ├── src/                         EXE 同级运行库定位、C ABI、USB/IP 服务、DualSense 与 Xbox 360 虚拟端点及反馈
    ├── tests/src/server_test.rs      通过 test-support 验证 DLL 复用、USB/IP 服务并存、总线号分配及端口释放和占用
    └── scripts/                     build_viiper_raw.py 构建 Windows DLL 与 Linux x86_64 共享库，BUILD.md 记录流程

crates/padnorm-core/src/mapping/gamepad/
├── device/
│   ├── mod.rs                        设备运行入口、模型与隔离模块
│   ├── models.rs                     内置型号、抽象输入能力快照、离线配置能力及协议输出能力
│   ├── error.rs                      设备运行、虚拟端点及原生协议错误，保留消息标识、字段及原始错误
│   ├── runtime/
│   │   ├── mod.rs                    设备运行时模块声明与导出
│   │   ├── worker.rs                 SDL 设备线程、配置更新、输出切换与消息通知、独立于 SDL 发现错误的已记忆实体恢复与重试边界、会话启停、可观测连续报告频率及输入与定时映射耗时统计
│   │   ├── active.rs                 释放键鼠输出，逐帧衔接插件、键鼠和手柄输出
│   │   └── status.rs                 经设备线程传入的显示出口发布实体清单、接管阶段、电池状态、已记忆设备和插件状态的变更及结构化错误，同一连接中的未知读数保留最近有效状态
│   ├── session.rs                    恢复 SDL 实体输入并复用隔离租约、按实体接口准备挂接虚拟端点、切换与回退、实体反馈
│   ├── sdl.rs                        SDL3 标准手柄发现和未就绪设备重试、按模式选择映射配置、按实际能力采集有序事件、连续传感器报告按时间戳去重计数、各半区首个触点及传感器快照、连接状态与电量归一化、震动和灯色
│   └── hiding.rs                     衔接平台隔离租约、挂接输出时的 SDL 重开、宿主设置和诊断出口
├── discovery/
│   ├── mod.rs                        实体发现模块声明与导出
│   └── state.rs                      实体发现结果、连接类型及能力快照
├── inputs/
│   ├── mod.rs                        抽象输入模块声明与导出
│   ├── state.rs                      按控件身份读写手柄输入、半区触点、输出触点与传感器快照
│   └── sdl.rs                        SDL 按键与轴转换为统一 Input
├── mapper/
│   ├── mod.rs                        手柄映射模块声明与导出
│   ├── mapping.rs                    配置热替换及输入基线恢复、逐帧映射与抽象输出、独立于槽位模式的半区插件绑定
│   └── contributions.rs              插件输入帧、按键归属、按有效绑定选择单触点及异步贡献
├── quantization.rs                   SDL 与 Xbox 的有符号轴归一化、各输出协议的摇杆量化约束
├── target.rs                         抽象按键与映射来源身份、控件表内部位置索引、原生输出目标校验
└── outputs/
    ├── mod.rs                        原生输出模块声明与导出
    ├── viiper.rs                     原生端点按型号创建、编码提交、反馈分派，重连清理诊断交给端点创建时传入的出口
    ├── dualsense/
    │   ├── mod.rs                    DualSense 协议模块声明与导出
    │   ├── encoding.rs               映射按键与轴、触点与传感器到 VIIPER 的 DualSense 状态
    │   └── native.rs                 以 VIIPER 创建指定型号的虚拟端点，转换设备状态及类型化错误
    └── xbox/
        ├── mod.rs                    Xbox 协议模块声明与导出
        ├── encoding.rs               从抽象输出生成 Xbox 360 报告及量化轴值
        └── native.rs                 协调 Xbox 360 虚拟端点创建、平台就绪检查和状态提交

crates/padnorm-core/src/mapping/
├── keyboard/outputs/native.rs       同步键盘映射状态并提交平台输出
├── mouse/outputs/native.rs           同步鼠标映射状态并提交平台输出
└── injection.rs                      键鼠共用的边沿同步和结构化输出错误

crates/padnorm-gui/src/ui/
├── assets/gamepad/                   手柄轮廓 SVG、控件几何及四侧控件组 YAML
│   └── mod.rs                        按型号配对嵌入轮廓 SVG 和布局 YAML
└── pages/mapping/view/diagram.rs     从型号 ID 选择手柄轮廓与布局
```

只允许修改目录树
