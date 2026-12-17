# VIIPER 构建

PadNorm 按映射配置选择 VIIPER 的 DualSense、DualSense Edge、DualShock 4、Nintendo Switch 2 Pro 或 Xbox 360 接口创建虚拟 USB 手柄。Windows 还根据各映射层的有效绑定创建 HID 键盘和鼠标。手柄与键鼠统一使用 `Endpoint::open`、`submit` 和 `release`，通过 `UsbOutput` 指定设备，提交相应的 `Frame`。Linux 键鼠仍由 uinput 提供。实体输入由 SDL Gamepad 提供。DualSense 的虚拟报告和 Feature 响应由 VIIPER 生成，震动和灯色按反馈更新标志经 SDL 返回实体。

本项目的源码补丁 [raw.patch](../patch/raw.patch) 基于 [VIIPER v0.10.0](https://github.com/Alia5/VIIPER/tree/84adecba3a7e109a02a76a8c4ba63192adb9080a)，沿用 GPL-3.0。补丁将端口绑定与设备发布分开，提供实际监听端口查询，同步 USB/IP 总线访问，并修正高速轮询间隔。官方发行文件位于 `third_party/viiper/`。

每个 VIIPER 端点独占一条最多容纳 128 帧的队列。补丁中的 `lib/viiper/input.go` 统一接收各 `Set*DeviceState` 调用，主机轮询输入端点时才将队首状态交给原有设备实现。相邻的摇杆、体感和触点移动可合并，按键、方向键、扳机归零与离开零位、触点按下与抬起都保留顺序。鼠标相对量只消费一次。持续停轮询超过容量时丢弃最旧的待发状态，保留最新状态。

`Endpoint::submit` 返回 `io::Result<()>`。成功表示端点已接收状态，就绪后的补发由 VIIPER 负责。PlayStation 换指所需的释放与新触点在同一次提交中按序入队。正常运行时若请求在 USB/IP 写回前被取消，下次轮询仍可读取这份报告。

Windows 在后台独立挂接键盘和鼠标。等待系统确认接口时，Core 为每次挂接保留最近 128 次状态变化，连续相同的状态只记录一次。挂接成功后按序提交，滚轮增量按相邻状态计算。取消或失败时丢弃本次记录。挂接或提交失败后，只要仍有对应绑定，就会间隔 2 秒重试。会话退出时取消尚未完成的挂接并停止接收结果，挂接线程自行释放迟到的端点。已交给会话的端点仍按正常流程发送释放报告并清理。

键盘报告 1 共 35 字节，包含报告 ID、修饰键、保留字节和键位图。报告 2 单独传输媒体键。鼠标空闲轮询只保留按钮。主动卸载端点时，`ReleaseUSBInput` 停止接收输入，丢弃积压帧和未写回的旧报告。已开始写回的请求可以完成，下一次轮询优先交付中立状态。键盘还会发送媒体键松开报告。等待写回的时限为 500 毫秒，超时会记录诊断并继续清理。写回成功只表示 USB/IP 响应已发出。

从仓库根目录运行 `cargo +1.100.1-x86_64-pc-windows-gnullvm build --release --locked`，由 `padnorm-viiper` 的 Cargo 构建入口准备 Windows x86_64 DLL。只构建该组件时可附加 `-p padnorm-viiper`。

Cargo 通过 `padnorm-build` 使用 Python 3.11 或更新版本执行 `build_viiper_raw.py`，优先从 `PATH` 查找 Python，其次使用项目的 `.venv`。在 Windows 上，`padnorm-build` 直接启动所选环境的基础解释器。Windows 构建仍需要 LLVM-MinGW（UCRT）和 Git。脚本下载 Go 1.27.5，并用 SHA256 校验下载包。Go 依赖按上游 `go.mod`、`go.sum` 以 `-mod=readonly` 构建。工具链按 Go 版本缓存于 `.tmp/viiper_raw/toolchains/`。默认生成目录为 `target/viiper_raw/`。脚本根据 `build.sha256` 校验工具链、DLL 和头文件后复用产物。

组件将 `libVIIPER_raw.dll` 放在主程序同级。CI 发行包随库提供许可证和补丁。分发时按 GPL 提供对应版本源码与补丁。

每个虚拟端点独占一个 USB/IP 服务。`PrepareUSBServer` 先绑定 `127.0.0.1:0`，端点创建设备时关闭自动挂接。手柄注册反馈后，`PublishUSBDevice` 为设备创建队列并放入中立帧，然后开始处理客户端请求并挂接本机驱动。挂接与退出时取消重连使用系统分配的实际端口。会话结束后，进程仍保留已加载的 Go 运行库。

运行 `cargo +1.100.1-x86_64-pc-windows-gnullvm test --locked -p padnorm-viiper --lib` 可验证各协议的量化、边界、编码与反馈。服务测试通过本机回环地址查询五种手柄与键鼠的设备清单，验证队列溢出后的快速点按、模拟量合并、换指、媒体键、滚轮、释放写回、服务并存、端口释放及占用后重试，不挂接本机驱动。

## Linux x86_64

安装 Python 3.11 或更新版本、GNU tar、Git、本机 C 编译器及开发头文件后，在仓库根目录执行 Cargo 构建。

```bash
cargo build -p padnorm-viiper --release --locked
```

组件将 Linux x86_64 共享库放在主程序同级。CI 将共享库、许可证和补丁加入发行目录。虚拟手柄通过系统的 `usbip` 客户端挂接到内核 `vhci_hcd`。

两个平台使用同一个 Python 脚本，校验并缓存固定版本的源码和 Go 工具链，应用同一份 `raw.patch`，运行 DualSense、DualShock 4、Xbox 360、Switch 2 Pro、键盘、鼠标、USB/IP 与端点队列回归测试。Linux 默认在 `target/viiper_raw_linux/` 生成共享库、头文件和缓存签名。下载包和 Go 缓存位于 `.tmp/viiper_raw_linux/`。
