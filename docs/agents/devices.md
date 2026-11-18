# 设备

路径相对仓库根目录。返回[项目目录](./index.md)。

## 目录与职责

```text
src/devices/
├── mod.rs                            应用内部设备运行与状态导出，导出各设备分类
├── runtime.rs                        携带实体连接方式的实例状态、已记忆设备名称快照及启动和重连恢复、以尝试结束的FILETIME区分内部重枚举和后续物理重连并保留失败状态、映射意图取消后的停止与离线或失败设备独立取消、启停和发现及配置错误、插件快照切换及独立停止确认、运行诊断和报告贡献归并、公共输出及回收
├── assets/                           设备界面图标
│   ├── Keyboard & Mouse/             键盘与鼠标图标
│   ├── System/Vector/                软件系统Shift0–Shift3独立图标
│   ├── PlayStation Series/           PlayStation手柄图标及编译内嵌的SVG按钮布局YAML
│   └── Xbox Series/                  Xbox大图、Vector按键图标与内嵌xbox_360.yaml布局
├── keyboard_mouse/mod.rs             集中编码Win32键盘与鼠标事件、滚轮上升沿输出及按键释放
└── gamepad/
    ├── mod.rs                        型号注册表及插件输入能力来源、HID/XUSB接口路径到大写实例ID的统一转换并保留蓝牙内嵌GUID、实体连接类型、家族统一发现与打开/读取/提交/关闭接口、读取抽象输入与提交抽象输出、原始报告仅留在设备会话、统一DLL加载和USB/IP生命周期、系统分配端口及重连清理
    ├── hiding.rs                     USB实例组及蓝牙BTHENUM HID服务父子实例隔离与刷新、持久名称和隐藏所有权登记、正常释放由主进程保存持久状态且监护只读已移交所有权、租约归还后由主进程清理已关闭的持久隐藏、主进程退出后监护才接管持久设置写入、按租约快照独立归还且持久错误单独报告、USB端口重连或实体暂停及设备任务
    ├── sony/
    │   ├── mod.rs                    共用实现与具体型号入口
    │   ├── dualsense/
    │   │   ├── mod.rs                DualSense家族共用报告、控件及连接入口导出
    │   │   ├── report.rs             USB及蓝牙转换后的64字节报告解码为抽象控件与触摸分区、按型号能力编码原生输出并保留未改字段
    │   │   ├── connect/
    │   │   │   ├── mod.rs            USB及蓝牙发现汇总、统一Passthrough生命周期、按连接方式协调隔离、初始化及虚拟端点参数
    │   │   │   ├── usb.rs            USB后端参数、实体发现及身份匹配
    │   │   │   ├── bluetooth.rs      经典蓝牙HID身份与发现、完整报告初始化、78字节输入转换、反馈序号与CRC、feature收发转换及独立虚拟配对身份
    │   │   │   ├── physical.rs       共用实体元数据与句柄、HID异步读写及取消、按连接方式分派报告和控制请求，底层I/O不解释协议内容
    │   │   │   ├── native.rs         共用虚拟USB生命周期、按总控传入的端点参数创建输出、输入提交和实体控制回调
    │   │   │   └── native/
    │   │   │       ├── viiper_raw.h  项目扩展ABI，非官方分发头文件
    │   │   │       ├── raw.patch     标准DualSense与Edge的原始报告扩展补丁
    │   │   │       └── BUILD.md      源码、工具链与可复现构建边界
    │   │   ├── left_stick.rs         左摇杆原始X/Y
    │   │   ├── right_stick.rs        右摇杆原始X/Y
    │   │   ├── touchpad.rs           两个触点的ID、活动位和原始坐标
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
        │   ├── mod.rs                Xbox家族报告与抽象输入/输出编解码、保留16位摇杆和独立扳机、统一连接入口
        │   └── connect/
        │       ├── mod.rs            连接模块声明及统一发现、Passthrough接口导出
        │       ├── usb.rs            USB/XUSB实体发现、轮询读取、实体暂停期间先创建虚拟输出的接管顺序及清理
        │       ├── physical.rs       XUSB发现、真实USB祖先校验、状态及输入暂停期间Guide读取和双电机控制
        │       └── native.rs         复用公共USB/IP资源、VIIPER虚拟Xbox 360独立创建及XInput就绪确认、输入提交、实体反馈后绑定及释放
        ├── xbox_360/mod.rs           360型号身份、17项按键能力与Xbox独立素材及布局
        ├── xbox_one/.gitkeep         空目录占位，不注册设备或后端
        └── xbox_series/.gitkeep      空目录占位，不注册设备或后端
```

只允许修改目录树
