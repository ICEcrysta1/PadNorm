# 设备

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

```text
src/mapping/gamepad/
├── device/
│   ├── mod.rs                        设备运行入口、模型与隔离模块
│   ├── models.rs                     内置型号、抽象输入能力快照、离线配置能力及协议输出能力
│   ├── error.rs                      设备运行、虚拟端点及原生协议错误
│   ├── runtime/
│   │   ├── mod.rs                    设备运行时模块声明与导出
│   │   ├── worker.rs                 SDL 设备线程、配置更新、会话启停与转发统计
│   │   ├── active.rs                 以设备能力和插件注册快照初始化映射器、逐帧衔接插件与键鼠及手柄输出
│   │   └── status.rs                 实体清单、单设备接管阶段、统计与电量、已记忆设备和插件状态按变化发布，统一持有发送端
│   ├── session.rs                    SDL 实体、HidHide 租约、同型号虚拟输出和反馈的启停
│   ├── sdl.rs                        SDL3 标准手柄发现及型号关联、能力与有序事件、触点及传感器快照、实体电量、震动和灯色
│   └── hiding.rs                     HidHide 隔离、租约、设备暂停、重枚举和持久恢复，定义设备任务错误类型，子进程参数只传设备任务数据
├── discovery/
│   ├── mod.rs                        实体发现模块声明与导出
│   ├── device_info.rs                实体发现结果、连接类型及能力快照
│   └── native.rs                     Windows 实体分组、蓝牙连接查询、Xbox 接口关联、虚拟节点排除和 USB 集线器定位
├── inputs/
│   ├── mod.rs                        抽象输入模块声明与导出
│   ├── state.rs                      按控件身份读写手柄输入、触点与传感器快照
│   └── sdl.rs                        SDL 按键与轴转换为统一 Input
├── mapper/
│   ├── mod.rs                        手柄映射模块声明与导出
│   ├── mapping.rs                    配置热替换及输入基线恢复、逐帧映射与抽象输出
│   └── contributions.rs              插件输入帧、按键归属及异步贡献
├── target.rs                         抽象按键与映射来源身份、控件表内部位置索引、原生输出目标校验
└── outputs/
    ├── mod.rs                        原生输出模块声明与导出
    ├── quantization.rs               共享的摇杆轴量化
    ├── viiper.rs                     运行库加载、USB/IP 服务生命周期、端口与反馈回调归属
    ├── dualsense/
    │   ├── mod.rs                    DualSense 协议模块声明与导出
    │   ├── encoding.rs               映射按键与轴、触点与传感器到 VIIPER 的 DualSense 状态
    │   ├── native.rs                 挂接同型号虚拟 USB 端点，提交结构化状态并注册反馈回调
    │   └── viiper/                   VIIPER 源码补丁与构建说明
    └── xbox/
        ├── mod.rs                    Xbox 协议模块声明与导出
        ├── encoding.rs               从抽象输出生成 Xbox 360 报告及量化轴值
        └── native.rs                 固定虚拟 Xbox 360 身份、XInput 就绪确认、提交与震动回调

src/mapping/
├── keyboard/outputs/native.rs       Win32 键盘事件
├── mouse/outputs/native.rs           Win32 鼠标事件与滚轮上升沿
└── send_input.rs                     键鼠共用的边沿同步、失败处理与 Win32 事件提交

src/ui/
├── assets/gamepad/                   手柄轮廓 SVG、控件几何及四侧控件组 YAML
│   └── mod.rs                        按型号配对嵌入轮廓 SVG 和布局 YAML
└── controls/gamepad_art.rs           从型号 ID 选择手柄轮廓与布局
```

只允许修改目录树
