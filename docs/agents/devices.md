# 设备

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

```text
src/devices/
├── mod.rs                            应用内部设备运行与状态导出，导出各设备分类
├── runtime.rs                        实例启停、发现及配置错误、插件快照切换及独立停止确认、运行状态与有界运行诊断、共用唤醒和报告贡献重新合并、公共输出及回收
├── assets/                           设备界面图标
│   ├── Keyboard & Mouse/             键盘与鼠标图标
│   ├── System/Vector/                软件系统Shift0–Shift3独立图标
│   ├── PlayStation Series/           PlayStation手柄图标及编译内嵌的SVG按钮布局YAML
│   └── Xbox Series/                  Xbox大图、Vector按键图标与内嵌xbox_360.yaml布局
├── keyboard_mouse/mod.rs             集中编码Win32键盘与鼠标事件、滚轮上升沿输出及按键释放
└── gamepad/
    ├── mod.rs                        型号注册表及插件输入能力来源、家族统一发现与打开/读取/提交/关闭接口、协议报告枚举、统一DLL加载和USB/IP生命周期、系统分配端口及重连清理
    ├── hiding.rs                     HID/XUSB实例组隔离及重枚举后子设备刷新、USB端口重连或实体短暂暂停、携带宿主语言的设备任务与父进程退出时恢复监护
    ├── sony/
    │   ├── mod.rs                    共用实现与具体型号入口
    │   ├── dualsense/
    │   │   ├── mod.rs                DualSense家族总控、统一Passthrough接口与连接方式分派、共用报告及控件导出
    │   │   ├── report.rs             共用64字节USB输入报告及内部字段写入入口
    │   │   ├── usb/
    │   │   │   ├── mod.rs            USB后端参数、实体发现及身份匹配、按型号接管与原始报告转发及隔离生命周期
    │   │   │   ├── physical.rs       USB实体HID、持久挂起读取与插件事件唤醒、完成后复用缓冲和退出取消、控制传输
    │   │   │   └── native.rs         复用公共USB/IP资源、按型号调用raw工厂、提交及移除虚拟设备
    │   │   ├── left_stick.rs         左摇杆原始X/Y
    │   │   ├── right_stick.rs        右摇杆原始X/Y
    │   │   ├── touchpad.rs           两个触点的ID、活动位和原始坐标
    │   │   ├── native/
    │   │   │   ├── viiper_raw.h      项目扩展ABI，非官方分发头文件
    │   │   │   ├── raw.patch         标准DualSense与Edge的原始报告扩展补丁
    │   │   │   └── BUILD.md          源码、工具链与可复现构建边界
    │   │   └── buttons/
    │   │       ├── mod.rs
    │   │       ├── face/             triangle.rs、circle.rs、cross.rs、square.rs
    │   │       ├── dpad/             up.rs、down.rs、left.rs、right.rs
    │   │       ├── shoulder/         l1.rs、r1.rs、l2.rs、r2.rs（含原始扳机行程）
    │   │       ├── stick/            l3.rs、r3.rs
    │   │       └── system/           create.rs、options.rs、ps.rs、microphone.rs、touchpad_click.rs
    │   ├── dualsense_5/
    │   │   ├── mod.rs                标准型号定义、内嵌素材与共用报告字段导出
    │   │   └── buttons/mod.rs        本型号19键能力声明与共用标准按键导出
    │   └── dualsense_edge/
    │       ├── mod.rs                Edge型号定义及原有报告、Passthrough接口导出
    │       └── buttons/
    │           ├── mod.rs            本型号23键能力声明、共用标准按键导出与Edge特有按键入口
    │           └── edge/             left_back.rs、right_back.rs、left_fn.rs、right_fn.rs
    └── xbox/
        ├── mod.rs                    Xbox厂商入口与公共类型导出
        ├── xbox/
        │   ├── mod.rs                Xbox家族总控、共用16位摇杆状态与统一Passthrough接口、连接方式分派
        │   └── usb/
        │       ├── mod.rs            USB/XUSB实体发现、轮询读取、实体暂停期间先创建虚拟输出的接管顺序及清理
        │       ├── physical.rs       XUSB发现、真实USB祖先校验、状态及输入暂停期间Guide读取和双电机控制
        │       └── native.rs         复用公共USB/IP资源、VIIPER虚拟Xbox 360独立创建及XInput就绪确认、输入提交、实体反馈后绑定及释放
        ├── xbox_360/mod.rs           360型号身份、17项按键能力与Xbox独立素材及布局
        ├── xbox_one/.gitkeep         空目录占位，不注册设备或后端
        └── xbox_series/.gitkeep      空目录占位，不注册设备或后端
```

只允许修改目录树
