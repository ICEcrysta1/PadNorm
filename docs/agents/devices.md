# 设备

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

```text
src/mapping/gamepad/
├── device/
│   ├── mod.rs                        连接类型、运行时及监护进程入口、设备清理错误合并与限时重试
│   ├── models.rs                     内置型号、抽象控件与普通映射源、触摸板及协议目标能力
│   ├── runtime/
│   │   ├── mod.rs                    SDL 设备线程、配置与会话启停、连接状态发布
│   │   ├── active.rs                 抽象输入、映射器与插件、键鼠和手柄输出的逐帧衔接
│   │   └── status.rs                 实体快照、接管阶段、统计和插件诊断
│   ├── session.rs                    绑定实体输入句柄、HidHide 租约与同型号虚拟输出，按顺序启停
│   ├── sdl.rs                        SDL3 动态加载、标准手柄热插拔、重连后的输入绑定和震动发送
│   ├── sdl_hid/
│   │   ├── mod.rs                    DualSense 的 SDL HID 句柄、报告读取、并发访问与反馈
│   │   └── bluetooth.rs              蓝牙原包封装、Feature 帧与校验
│   └── hiding.rs                     HidHide 隔离、租约、设备暂停、重枚举及持久记忆和恢复
├── discovery/
│   ├── mod.rs                        实体发现结果、连接类型及 SDL 型号关联
│   └── windows.rs                    Windows 实体分组、Xbox 接口关联、虚拟节点排除和 USB 集线器定位
├── inputs/
│   ├── mod.rs                        手柄输入转换入口
│   ├── dualsense.rs                  DualSense 原包转换为统一 Input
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
└── send_input.rs                     键鼠共用的边沿同步、失败处理与 Win32 事件提交

src/ui/
├── assets/gamepad/                   手柄轮廓 SVG 与交互布局 YAML
└── controls/gamepad_art.rs           从型号 ID 选择手柄轮廓与布局
```

只允许修改目录树
