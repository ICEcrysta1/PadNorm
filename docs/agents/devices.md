# 设备

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

```text
src/mapping/gamepad/
├── device/
│   ├── mod.rs                        连接类型、运行时入口和监护进程入口
│   ├── models.rs                     内置型号的显示信息、配置标识、抽象控件能力与输出类型
│   ├── runtime/
│   │   ├── mod.rs                    驱动 SDL 输入，并把设备和配置快照送往界面
│   │   └── status.rs                 SDL 连接、型号、输入及配置状态
│   ├── sdl.rs                        SDL3 动态加载、句柄生命周期、热插拔和逐条输入事件
│   └── hiding.rs                     USB 和蓝牙实体隔离、租约、设备暂停、重枚举及持久记忆和恢复
├── discovery/
│   ├── mod.rs                        将 SDL 的 VID/PID 和类型关联到内置型号
│   └── windows.rs                    Windows 实例定位、设备树属性和 USB 集线器接口查询
├── inputs/
│   ├── mod.rs                        手柄输入转换入口
│   └── sdl.rs                        SDL 按键与轴转换为统一 Input
└── outputs/
    ├── mod.rs                        虚拟协议的目标按键能力与摇杆量化约束
    ├── viiper.rs                     运行库加载、USB/IP 服务生命周期与端口管理
    ├── dualsense/
    │   ├── mod.rs                    原生报告布局、按键位和触点分区，按抽象输出写回原帧
    │   ├── native.rs                 选择型号创建符号及虚拟 USB 端点，提交原生报告及注册反馈回调
    │   └── viiper/                   raw 扩展 ABI、源码补丁与构建说明
    └── xbox/
        ├── mod.rs                    从抽象输出生成 Xbox 360 报告及量化轴值
        └── native.rs                 固定虚拟 Xbox 360 身份、XInput 就绪确认、提交与震动回调

src/mapping/
├── keyboard/outputs/mod.rs           Win32 键盘事件
├── mouse/outputs/mod.rs              Win32 鼠标事件与滚轮上升沿
└── send_input.rs                     键鼠共用的 Win32 事件提交

src/ui/
├── assets/gamepad/                   手柄轮廓 SVG 与交互布局 YAML
└── controls/gamepad_art.rs           从型号 ID 选择手柄轮廓与布局
```

只允许修改目录树
