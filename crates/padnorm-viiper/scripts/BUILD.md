# VIIPER 构建

PadNorm 使用 VIIPER 的 DualSense、DualSense Edge 和 Xbox 360 设备接口创建同型号虚拟 USB 手柄。实体输入由 SDL Gamepad 提供。DualSense 的虚拟报告和 Feature 响应由 VIIPER 生成，震动和可识别的灯色经 SDL 返回实体。

本项目的源码补丁 [raw.patch](../patch/raw.patch) 基于 [VIIPER 源码提交 ef817d51ca1175c86c6c485c0bf52822c5d6ae49](https://github.com/Alia5/VIIPER/tree/ef817d51ca1175c86c6c485c0bf52822c5d6ae49)，沿用 GPL-3.0。补丁提供实际监听端口查询、USB/IP 总线访问同步和高速轮询间隔修正，并修正 DualSense 反馈回调同步、双触点 ID 和虚拟 USB 产品名称串用。官方发行文件位于 `third_party/viiper/`。

从仓库根目录运行 `cargo build --release --locked`，由 `padnorm-viiper` 的 Cargo 构建入口准备 Windows x64 DLL。只构建该组件时可附加 `-p padnorm-viiper`。

Cargo 通过 `padnorm-build` 使用 Python 3.12 或更新版本执行 `build_viiper_raw.py`，优先从 `PATH` 查找 Python，其次使用项目的 `.venv`。在 Windows 上，`padnorm-build` 直接启动所选环境的基础解释器。Windows 构建仍需要 LLVM-MinGW（UCRT）和 Git。脚本下载 Go 1.27.4，并用 SHA256 校验下载包。Go 依赖按上游 `go.mod`、`go.sum` 以 `-mod=readonly` 构建。工具链按 Go 版本缓存于 `.tmp/viiper_raw/toolchains/`。默认生成目录为 `target/viiper_raw/`。脚本根据 `build.sha256` 校验工具链、DLL 和头文件后复用产物。

组件将 `libVIIPER_raw.dll` 放在主程序同级。CI 发行包随库提供许可证和补丁。分发时按 GPL 提供对应版本源码与补丁。

正式程序以 `127.0.0.1:0` 启动 USB/IP 服务。自动挂接与退出时取消 USB/IP 重连使用系统分配的实际端口。Go DLL 在会话释放后仍保持加载。

## Linux x86_64

安装 Python 3.12 或更新版本、Git、本机 C 编译器及开发头文件后，在仓库根目录执行 Cargo 构建。

```bash
rustup toolchain install 1.100.1 --profile minimal
cargo +1.100.1 build -p padnorm-viiper --release --locked
```

组件将 Linux x86_64 共享库放在主程序同级。CI 将共享库、许可证和补丁加入发行目录。Linux 桌面入口和系统 USB/IP 挂接仍需平台后端支持。

两个平台使用同一个 Python 脚本，校验并缓存固定版本的源码和 Go 工具链，应用同一份 `raw.patch`，运行 DualSense 与 USB/IP 回归测试。Linux 默认在 `target/viiper_raw_linux/` 生成共享库、头文件和缓存签名。下载包和 Go 缓存位于 `.tmp/viiper_raw_linux/`。
