# 设备

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

```text
src/devices/
├── mod.rs                            设备运行、状态与隔离监护入口
├── runtime.rs                        实例发现状态、启停与自动恢复、配置热加载、插件输入推进及输出调度
└── gamepad/
    ├── mod.rs                        型号与能力注册表、连接类型、HID/XUSB 接口路径到 Windows 实例 ID 的转换
    ├── hiding.rs                     USB 和蓝牙实体隔离、租约、设备暂停、重枚举及持久记忆和恢复
    └── session.rs                    接管顺序、独立输入和输出句柄、原始报告快照、反馈桥与释放顺序

src/mapping/gamepad/
├── inputs/
│   ├── mod.rs                        汇总当前实体后端的发现结果
│   ├── dualsense/
│   │   ├── mod.rs                    USB/蓝牙发现及同型号报告到抽象按键、轴与触摸分区的解码
│   │   ├── usb.rs                    USB 实体匹配及 HID 枚举
│   │   ├── bluetooth.rs              蓝牙 HID 枚举、增强报告初始化、报告封装、CRC 及 Feature 转换
│   │   └── physical.rs               实体描述符、异步读取与取消、HID 控制和反馈收发
│   └── xbox/
│       ├── mod.rs                    Xbox 实体发现、原始状态解码及原生扳机阈值
│       └── physical.rs               XUSB 枚举与真实 USB 实例定位、状态与 Guide 读取及双电机控制
├── outputs/
│   ├── mod.rs                        协议边界共用的摇杆量化约束
│   ├── viiper.rs                     运行库加载、USB/IP 服务生命周期与端口管理
│   ├── dualsense/
│   │   ├── mod.rs                    按抽象输出写回原帧，保留未参与映射的字段
│   │   ├── native.rs                 创建同型号虚拟 USB、原生提交与反馈回调 ABI
│   │   └── viiper/                   raw 扩展 ABI、源码补丁与构建说明
│   └── xbox/
│       ├── mod.rs                    抽象输出到 Xbox 360 按键位、轴和扳机
│       └── native.rs                 虚拟 Xbox 360 创建、XInput 就绪确认、提交与震动回调
└── reports/
    ├── mod.rs                        输入和输出共用的协议字段
    ├── dualsense.rs                  DS5 与 Edge 的报告布局、按键掩码和原始触点分区
    └── xbox.rs                       Xbox 360 报告字段、按键位与坐标解码

src/mapping/
├── keyboard/outputs/mod.rs           Win32 键盘事件
├── mouse/outputs/mod.rs              Win32 鼠标事件与滚轮上升沿
└── send_input.rs                     键鼠共用的 Win32 事件提交

src/ui/
├── assets/gamepad/                   手柄轮廓 SVG 与交互布局 YAML
└── controls/gamepad_art.rs           从型号 ID 选择手柄轮廓与布局
```

只允许修改目录树
