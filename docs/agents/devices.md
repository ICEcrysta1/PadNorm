# 设备

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

```text
src/mapping/gamepad/
├── device/
│   ├── mod.rs                        连接类型、原生端点与实体 HID 的共享回调、运行入口、清理错误
│   ├── models.rs                     内置型号、抽象输入能力快照、离线配置能力及协议输出能力
│   ├── runtime/
│   │   ├── mod.rs                    SDL 设备线程、配置更新、会话启停与转发统计
│   │   ├── active.rs                 以设备能力和插件注册快照初始化映射器、逐帧衔接插件与键鼠及手柄输出
│   │   └── status.rs                 实体清单、单设备接管阶段与统计、已记忆设备和插件状态按变化发布，统一持有发送端
│   ├── session.rs                    绑定实体输入句柄、HidHide 租约与同型号虚拟输出，按顺序启停
│   ├── sdl.rs                        SDL3 动态加载、标准手柄热插拔、实例能力探测、重映射后的快照刷新和震动发送
│   ├── sdl_hid/
│   │   ├── mod.rs                    DualSense 的 SDL HID 句柄、蓝牙在线清单、报告读取、并发访问与反馈
│   │   └── bluetooth.rs              蓝牙原包封装、启动时预读常用 Feature、校验与反馈
│   └── hiding.rs                     HidHide 隔离、租约、设备暂停、重枚举和持久恢复，定义设备任务错误类型，子进程参数只传设备任务数据
├── discovery/
│   ├── mod.rs                        实体发现结果、连接实例能力快照、连接类型及 SDL 型号关联
│   └── windows.rs                    Windows 实体分组、蓝牙连接查询、Xbox 接口关联、虚拟节点排除和 USB 集线器定位
├── inputs/
│   ├── mod.rs                        手柄输入转换入口
│   ├── dualsense.rs                  DualSense USB 报告布局、按键与触点字段读写、原包转换为统一 Input
│   └── sdl.rs                        SDL 按键与轴转换为统一 Input
├── mapper/mod.rs                     按键与轴的 RawInput 统一读写、配置热替换及输入基线恢复、逐帧映射与抽象输出
├── target.rs                         抽象按键与映射来源身份、控件表内部位置索引、原生输出目标校验
└── outputs/
    ├── mod.rs                        原生输出入口及共享摇杆量化约束
    ├── viiper.rs                     运行库加载、USB/IP 服务生命周期与端口管理
    ├── dualsense/
    │   ├── mod.rs                    按抽象输出叠加到 DualSense 原帧，保留未参与映射的字段
    │   ├── native.rs                 选择同型号虚拟 USB 端点，提交原生报告、注册反馈回调，蓝牙来源首帧就绪后挂接
    │   └── viiper/                   raw 扩展 ABI、源码补丁与构建说明
    └── xbox/
        ├── mod.rs                    从抽象输出生成 Xbox 360 报告及量化轴值
        └── native.rs                 固定虚拟 Xbox 360 身份、XInput 就绪确认、提交与震动回调

src/mapping/
├── keyboard/outputs/mod.rs           Win32 键盘事件
├── mouse/outputs/mod.rs              Win32 鼠标事件与滚轮上升沿
└── send_input.rs                     键鼠共用的边沿同步、失败处理与 Win32 事件提交

src/ui/
├── assets/gamepad/                   手柄轮廓 SVG 与交互布局 YAML
└── controls/gamepad_art.rs           从型号 ID 选择手柄轮廓与布局
```

只允许修改目录树
