# 设备

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

```text
src/mapping/gamepad/
├── device/
│   ├── mod.rs                        连接类型、运行时入口及会话导出
│   ├── models.rs                     内置实体型号、VID/PID 与抽象输入能力
│   ├── runtime/
│   │   ├── mod.rs                    消费发现和配置更新，协调实例启停、自动恢复与转发调度
│   │   ├── active.rs                 活动会话的逐帧映射、原生输出与资源释放
│   │   └── status.rs                 设备清单、重枚举状态、指标与有界诊断
│   ├── session.rs                    协调隔离、输入和输出的接管与释放，桥接抽象映射和原生报告
│   └── hiding.rs                     USB 和蓝牙实体隔离、租约、设备暂停、重枚举及持久记忆和恢复
├── discovery/
│   ├── mod.rs                        后台轮询并汇总含到达时间的实体快照
│   ├── windows.rs                    设备树接口枚举、Windows 实例 ID 与到达时间
│   ├── dualsense.rs                  DS5 与 Edge 的 USB/蓝牙接口发现与身份识别
│   └── xbox.rs                       XUSB 接口枚举、实体 USB 祖先确认与型号识别
├── transport/
│   ├── mod.rs                        已选实体的连接、报告传输与反馈入口
│   ├── dualsense/
│   │   ├── mod.rs                    HID 描述符读取与连接初始化
│   │   ├── bluetooth.rs              蓝牙增强报告初始化、报告封装、CRC 及 Feature 转换
│   │   └── physical.rs               HID 异步读取、取消及实体反馈回调，USB/蓝牙统一为标准报告
│   └── xbox/
│       ├── mod.rs                    所选 Xbox 实体连接入口
│       ├── physical.rs               恢复后连接、输入状态轮询、Guide 和双电机控制
│       └── xusb.rs                   设备识别与传输使用的 Windows XUSB 句柄及 IOCTL
├── inputs/
│   ├── mod.rs                        从已整理的原生报告生成映射输入
│   ├── dualsense.rs                  DS5/Edge 标准报告到抽象按键、轴与触摸分区
│   └── xbox.rs                       Xbox 原始状态到抽象控件及原生扳机阈值
├── outputs/
│   ├── mod.rs                        虚拟协议的目标按键能力与摇杆量化约束
│   ├── viiper.rs                     运行库加载、USB/IP 服务生命周期与端口管理
│   ├── dualsense/
│   │   ├── mod.rs                    按抽象输出写回原帧，保留未参与映射的字段
│   │   ├── native.rs                 选择型号创建符号及虚拟 USB 端点，提交原生报告及注册反馈回调
│   │   └── viiper/                   raw 扩展 ABI、源码补丁与构建说明
│   └── xbox/
│       ├── mod.rs                    抽象输出到 Xbox 360 按键位、轴和扳机
│       └── native.rs                 固定虚拟 Xbox 360 身份、XInput 就绪确认、提交与震动回调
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
