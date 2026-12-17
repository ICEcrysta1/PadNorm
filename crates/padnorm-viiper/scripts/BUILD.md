# VIIPER 构建

PadNorm 按映射配置选择 VIIPER 的 DualSense、DualSense Edge、DualShock 4、Nintendo Switch 2 Pro 或 Xbox 360 接口创建虚拟 USB 手柄。Windows 还根据各映射层的有效绑定创建 HID 键盘和鼠标。手柄与键鼠统一使用 `Endpoint::open`、`submit` 和 `release`，通过 `UsbOutput` 指定设备，提交相应的 `Frame`。Linux 键鼠仍由 uinput 提供。实体输入由 SDL Gamepad 提供。DualSense 的虚拟报告和 Feature 响应由 VIIPER 生成，震动和灯色按反馈更新标志经 SDL 返回实体。

本项目的源码补丁 [raw.patch](../patch/raw.patch) 基于 [VIIPER v0.10.0](https://github.com/Alia5/VIIPER/tree/84adecba3a7e109a02a76a8c4ba63192adb9080a)，沿用 GPL-3.0。补丁将端口绑定与设备发布分开，提供实际监听端口查询，同步 USB/IP 总线访问，并修正高速轮询间隔。键鼠端点按提交顺序缓存最多 64 帧，队列已满时返回提交失败。键盘报告 1 携带修饰键和键位图，报告 2 单独传输媒体键。鼠标空闲轮询只保留按钮。官方发行文件位于 `third_party/viiper/`。

从仓库根目录运行 `cargo +1.100.1-x86_64-pc-windows-gnullvm build --release --locked`，由 `padnorm-viiper` 的 Cargo 构建入口准备 Windows x86_64 DLL。只构建该组件时可附加 `-p padnorm-viiper`。

Cargo 通过 `padnorm-build` 使用 Python 3.11 或更新版本执行 `build_viiper_raw.py`，优先从 `PATH` 查找 Python，其次使用项目的 `.venv`。在 Windows 上，`padnorm-build` 直接启动所选环境的基础解释器。Windows 构建仍需要 LLVM-MinGW（UCRT）和 Git。脚本下载 Go 1.27.5，并用 SHA256 校验下载包。Go 依赖按上游 `go.mod`、`go.sum` 以 `-mod=readonly` 构建。工具链按 Go 版本缓存于 `.tmp/viiper_raw/toolchains/`。默认生成目录为 `target/viiper_raw/`。脚本根据 `build.sha256` 校验工具链、DLL 和头文件后复用产物。

组件将 `libVIIPER_raw.dll` 放在主程序同级。CI 发行包随库提供许可证和补丁。分发时按 GPL 提供对应版本源码与补丁。

每个虚拟端点独占一个 USB/IP 服务。`PrepareUSBServer` 先绑定 `127.0.0.1:0`，端点创建设备时关闭自动挂接。手柄注册反馈、各类端点提交中立帧成功后，`PublishUSBDevice` 才开始处理客户端请求并挂接本机驱动，确保主机发出首个输出报告时反馈回调已就绪。挂接与退出时取消重连使用系统分配的实际端口。会话结束后，进程仍保留已加载的 Go 运行库。

运行 `cargo +1.100.1-x86_64-pc-windows-gnullvm test --locked -p padnorm-viiper --lib` 可验证各协议的量化、边界、编码与反馈。服务测试通过本机回环地址查询五种手柄与键鼠的设备清单，验证快速点按、媒体键、滚轮、服务并存、端口释放及占用后重试，不挂接本机驱动。

## Linux x86_64

安装 Python 3.11 或更新版本、GNU tar、Git、本机 C 编译器及开发头文件后，在仓库根目录执行 Cargo 构建。

```bash
cargo build -p padnorm-viiper --release --locked
```

组件将 Linux x86_64 共享库放在主程序同级。CI 将共享库、许可证和补丁加入发行目录。虚拟手柄通过系统的 `usbip` 客户端挂接到内核 `vhci_hcd`。

两个平台使用同一个 Python 脚本，校验并缓存固定版本的源码和 Go 工具链，应用同一份 `raw.patch`，运行 DualSense 与 USB/IP 回归测试。Linux 默认在 `target/viiper_raw_linux/` 生成共享库、头文件和缓存签名。下载包和 Go 缓存位于 `.tmp/viiper_raw_linux/`。
