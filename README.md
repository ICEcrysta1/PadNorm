<h1 align="center">PadNorm</h1>

<p align="center">
  <a href="https://github.com/ICEcrysta1/PadNorm/releases/latest"><img src="https://img.shields.io/github/v/release/ICEcrysta1/PadNorm?label=PadNorm&labelColor=555&color=blue&logo=github" alt="PadNorm 最新版本" /></a>
  <img src="https://img.shields.io/badge/Rust-2024-dea584?labelColor=555&logo=rust" alt="Rust 2024" />
  <a href="https://iced.rs/"><img src="https://img.shields.io/badge/Iced-0.14-3645ff?labelColor=555" alt="Iced 0.14" /></a>
  <a href="https://luajit.org/"><img src="https://img.shields.io/badge/Plugins-LuaJIT-2c2d72?labelColor=555&logo=lua" alt="LuaJIT 插件" /></a>
  <img src="https://img.shields.io/badge/Platform-Windows-0078d4?labelColor=555" alt="Windows 平台" />
  <img src="https://img.shields.io/badge/Platform-Linux-f0c000?labelColor=555" alt="Linux 平台" />
</p>

PadNorm 是一个面向 Windows 和 Linux x86_64 桌面的手柄映射工具，使用 Rust 与 Iced 构建。通过可视化界面配置手柄按键、摇杆和扳机，将输入映射到手柄、键盘、鼠标或插件，并按手柄型号保存多套配置。

## 功能

- **可视化映射**：在手柄示意图中选择控件，编辑按键目标及摇杆、扳机参数。
- **多种输出**：支持同型号手柄按键、键盘按键、鼠标按钮及滚轮映射。
- **四层配置**：通过 Shift 切换映射层，并可设置切层后是否继续传递触发输入。
- **摇杆与扳机调整**：支持死区、响应曲线，摇杆另支持灵敏度、Y 轴反转与圆形边界。
- **触摸板映射**：DualSense 系列支持触摸板左右分区的轻触与按压映射。
- **LuaJIT 插件**：支持按钮、摇杆和扳机插件，可从本地安装，或通过在线仓库安装与更新。
- **多语言界面**：支持简体中文、繁体中文、英语、日语、韩语、法语和德语。

## 运行要求

### 环境要求

| 项目 | 要求 |
|---|---|
| Windows 11 x64 | HidHide 1.5.230 或以上、USBip 0.9.8.1 或以上 |
| Linux x86_64 | X11 或 XWayland 桌面、`libxkbcommon-x11` 运行库、系统 `usbip` 客户端及内核 `vhci_hcd` 模块 |

Linux 上，虚拟手柄挂接需要当前用户有权操作 `vhci_hcd`，键鼠输出需要访问 `/dev/uinput`。实体手柄接管需要访问该设备的 evdev 节点，HIDAPI 手柄还需要访问对应的 hidraw 节点。evdev 隔离会阻止其他 evdev 客户端同时接收实体输入，直接读取 hidraw 的程序仍可访问原始报告。文件选择使用 `zenity`，桌面通知使用 `notify-send`。

### 支持的设备

| 设备 | 连接方式 |
| --- | --- |
| DualSense | USB 有线、蓝牙 |
| DualSense Edge | USB 有线、蓝牙 |
| Xbox 360 | USB 有线 |

接管路径按表中型号提供。其他 SDL 识别的手柄可以显示在设备列表中。

## 快速开始

1. 下载 [Release](https://github.com/ICEcrysta1/PadNorm/releases/latest) 发布包，或[自行编译二进制](#自行编译二进制)
2. Windows 安装 [HidHide](./third_party/hidhide/HidHide_1.5.230_x64.exe) 和 [USBip](./third_party/usbip-win2/USBip-0.9.8.1-x64.exe) 驱动。Linux 按环境要求准备原生 USB/IP 和设备权限。
3. 连接支持的手柄，运行 Windows 包中的 `padnorm.exe` 或 Linux 包中的 `padnorm`。
4. 在左侧选择设备并启用接管，在手柄示意图中选择要调整的控件。
5. 编辑映射后点击“保存并应用”。可为同一型号新建多套配置，按需切换。

配置保存在可执行文件同级的 `config/` 目录，首次运行时自动生成。备份或迁移配置时，请保留该目录。

HidHide 用于隔离实体手柄输入，USBip 与 VIIPER 后端用于提供虚拟手柄输出。

## 插件开发

插件使用 `manifest.yaml` 声明能力和文件清单，通过 LuaJIT 脚本处理输入；也可声明配置项，由宿主生成配置界面。

- [LuaJIT 插件 SDK](./docs/plugins/README.md)：可安装的模板、编辑器类型提示、接口文档与发布说明。
- [官方直通示例](https://github.com/ICEcrysta1/padnorm_plugins/tree/main/plugins/ICE_crystal/passthrough_example)：按钮、摇杆和扳机插件的最小示例。

本地安装时，在插件页面点击“从文件安装”，选择插件的 `manifest.yaml`。请仅安装来源可信的插件。

## 自行编译二进制

编译环境：

- Windows x64，Rust **1.100.1**，使用 `x86_64-pc-windows-gnullvm` 工具链。
- LLVM-MinGW（UCRT）和 GNU Make。
- Git、Python 3.11 或更新版本，以及可下载 Cargo 依赖和原生后端工具链的网络环境。

首次准备 Windows 工具链时运行 `rustup toolchain install 1.100.1-x86_64-pc-windows-gnullvm --profile minimal --component rustfmt --component clippy --component rust-mingw`。构建命令直接选择此工具链。

```text
git clone https://github.com/ICEcrysta1/PadNorm.git
cd PadNorm

cargo +1.100.1-x86_64-pc-windows-gnullvm build --release --locked
.\target\release\padnorm.exe
```

Cargo 会调用各 crate 的构建入口，在 EXE 同级准备 VIIPER、SDL3 和 LLVM-MinGW 所需的 DLL。原生构建脚本使用 Python 标准库，Cargo 优先从 `PATH` 查找 Python，其次使用项目的 `.venv`。Windows 上由 Cargo 直接启动所选环境的基础解释器。开发时可用 `cargo +1.100.1-x86_64-pc-windows-gnullvm run --locked`。

虚拟手柄运行库的构建细节见 [VIIPER 构建说明](./crates/padnorm-viiper/scripts/BUILD.md)。

### Linux x86_64

在 Linux x86_64 上安装 Git、Python 3.11 或更新版本、GNU tar、C 编译器及开发头文件、CMake 3.16 或更新版本、GNU Make 和 libudev 开发头文件。首次构建需要联网。Cargo 使用仓库固定的本机 Rust 版本，将 SDL3 和 VIIPER 共享库放到程序同级。

```sh
cargo build --release --locked
python3 scripts/package_release.py target/release target/dist/padnorm-linux
```

在发行目录中运行 `./padnorm`。跨发行版分发时，请在目标系统中最旧的构建环境上构建和验证 glibc 兼容性。

从 WSL 和 Windows 构建同一份源码时，可以用 `--target-dir target/linux` 分开保存 Linux 的构建产物和程序同级配置。

## 许可

第三方组件、Rust 依赖与界面素材的来源、许可证及必要版权声明统一见 [THIRD_PARTY_NOTICES.md](./third_party/THIRD_PARTY_NOTICES.md)。依赖版本由 `Cargo.lock` 锁定；清单以表格链接上游来源，随二进制所需的许可文本集中保存在附录。

随仓库提供的组件另保留独立原文：[HidHide](./third_party/hidhide/LICENSE.txt)、[USBip](./third_party/usbip-win2/LICENSE.txt)、[VIIPER](./third_party/viiper/LICENSE.txt) 和 [VIIPER GPL 全文](./third_party/viiper/COPYING.txt)。

发行目录包含主程序、运行库、本项目 `LICENSE`、第三方清单及 `licenses/` 中的组件声明。发布时请保留完整目录，并按 GPL 提供对应源码、原生扩展补丁及构建说明。

本项目采用 **GNU General Public License v3（GPL v3）**，完整条款见 [LICENSE](./LICENSE)。

Copyright (C) 2026 ICE_crystal.

## 反馈方式

有关 [PadNorm](https://github.com/ICEcrysta1/PadNorm) 的 bug 与功能建议，请访问 [GitHub Issues](https://github.com/ICEcrysta1/PadNorm/issues)。

报告问题时，请附上 PadNorm 版本、操作系统版本、手柄型号、复现步骤和界面中的错误信息。涉及映射或插件时，可同时提供相关配置和插件版本。
