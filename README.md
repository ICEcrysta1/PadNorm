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
- **多种输出**：可以为每套配置选择 DualSense、DualSense Edge、DualShock 4、Xbox 360 或 Nintendo Switch 2 Pro 虚拟手柄，也可映射键盘按键、鼠标按钮和滚轮。
- **四层配置**：通过 Shift 切换映射层，并可设置切层后是否继续传递触发输入。
- **摇杆与扳机调整**：支持死区、响应曲线，摇杆另支持灵敏度、Y 轴反转与圆形边界。
- **触摸板映射**：每块物理触摸板都能单独选择整板或左右分区，分别设置轻触和按压映射。按压需要设备提供对应的按键。
- **LuaJIT 插件**：支持按钮、摇杆、扳机和界面主题，可从本地安装，或通过在线仓库安装与更新。
- **多语言界面**：支持简体中文、繁体中文、英语、日语、韩语、法语和德语。

## 运行要求

### 环境要求

| 项目 | 要求 |
|---|---|
| Windows 11 x86_64 | HidHide 1.5.230 或以上、USBip 0.9.8.1 或以上 |
| Linux x86_64 | Wayland 或 X11 桌面、`usbip`、内核模块 `vhci_hcd` 和 `uinput`、`zenity`、polkit 及桌面认证代理 |

Linux 每次接管时通过 polkit 临时授权，切换输出沿用本次授权。PadNorm 只在 `/run` 写入临时规则，释放手柄或退出时恢复原权限，清理失败会在下次启动时重试。虚拟键鼠使用专用句柄，无需给用户授予 `/dev/uinput` 写权限。Arch Linux 会按需安装 `usbip`、`acl` 和 `psmisc`，退出时保留这些依赖。

### 支持的设备

SDL 提供标准输入映射，且系统能定位到实体接口的手柄可以接管。PadNorm 按当前模式选择映射配置和默认虚拟输出，实际可用的按键、轴和触摸板由 SDL 上报。

| SDL 输入类型 | 映射配置 | 默认虚拟输出 |
| --- | --- | --- |
| PS5，设备 ID 为 `054C:0DF2` 或具备左右第二组额外按键 | DualSense Edge | DualSense Edge |
| 其他 PS5、PS3 | DualSense | DualSense |
| PS4 | DualShock 4 | DualShock 4 |
| Xbox 360 | Xbox 360 | Xbox 360 |
| Xbox One | Xbox One S | Xbox 360 |
| Nintendo Switch Pro，具备 C、GL、GR | Nintendo Switch 2 Pro | Nintendo Switch 2 Pro |
| 其他 Nintendo Switch Pro | Nintendo Switch Pro | Nintendo Switch 2 Pro |
| Steam，Valve VID `28DE`、PID `1302` 至 `1305` | Steam Controller (2026) | Xbox 360 |
| D-input 等其他标准映射 | Standard Gamepad | Xbox 360 |

Steam Controller (2026) 的双板输入已通过 SDL 虚拟设备测试，实际连接方式和压力读数仍待实机验证。

向 PlayStation 虚拟手柄转发触点时，单板保留原生槽位和整板坐标，双板分别映射到左、右半幅。逻辑分区只影响映射和触点占用。两个虚拟槽按接触先后分配，已有触点保持原槽。换指时先报告抬起，再由等待最久的未占用触点补上。

Windows 接管要求 SDL 在保持 HidHide 隔离期间能够读取实体手柄。重枚举后无法确认隔离或恢复实体输入时，PadNorm 会回滚接管。

## 快速开始

1. 下载 [Release](https://github.com/ICEcrysta1/PadNorm/releases/latest) 发布包，或[自行编译二进制](#自行编译二进制)
2. Windows 安装 [HidHide](./third_party/hidhide/HidHide_1.5.230_x64.exe) 和 [USBip](./third_party/usbip-win2/USBip-0.9.8.1-x64.exe) 驱动。Linux 确保桌面认证代理正在运行。
3. 连接支持的手柄，运行 Windows 包中的 `padnorm.exe` 或 Linux 包中的 `padnorm`。
4. 在左侧选择设备并启用接管，在手柄示意图中选择要调整的控件。
5. 编辑映射后点击“保存并应用”。可为同一型号新建多套配置，按需切换。

配置保存在可执行文件同级的 `config/` 目录，首次运行时自动生成。升级前请备份整个目录。

各型号的配置列表和当前选择保存在 `settings.yaml` 中。映射文件与输入型号无关，可跨型号导入并保留映射和插件配置。未指定 `output` 时，PadNorm 使用当前输入型号的默认虚拟输出。

映射中的按钮和轴使用 SDL 统一控件名，插件绑定、主题和偏好使用清单中的 `guid`。旧型号、旧按钮名和用插件名称代替 GUID 的引用需要手动更新。升级前请先释放手柄并退出旧版程序，主程序和 VIIPER 运行库应来自同一发行包。

HidHide 用于隔离实体手柄输入，USBip 与 VIIPER 后端提供虚拟手柄输出。Windows 会根据各映射层的有效绑定按需挂接虚拟 USB 键盘和鼠标，移除相应绑定或停止接管时释放设备。

## 插件开发

插件使用 `manifest.yaml` 声明能力和文件清单，通过 LuaJIT 脚本处理输入；也可声明配置项，由宿主生成配置界面。

[LuaJIT 插件 SDK](./docs/plugins/README.md) 提供可安装的[摇杆缩放示例](./docs/plugins/example/manifest.yaml)、编辑器类型提示、接口文档与发布说明。

本地安装时，在插件页面点击“从文件安装”，选择插件的 `manifest.yaml`。通过插件管理器新装的插件默认停用，确认来源可信后再启用。手动放入插件目录且没有偏好记录的插件默认启用。

## 自行编译二进制

### Windows x86_64

编译环境：

- Windows x86_64
- Rust **1.100.1**，使用 `x86_64-pc-windows-gnullvm` 工具链。
- LLVM-MinGW（UCRT）和 GNU Make。
- Git、Python 3.11 或更新版本，以及可下载 Cargo 依赖和原生后端工具链的网络环境。

首次准备 Windows 工具链时运行 `rustup toolchain install 1.100.1-x86_64-pc-windows-gnullvm --profile minimal --component rustfmt --component clippy --component rust-mingw`。构建命令直接选择此工具链。

```pwsh
git clone https://github.com/ICEcrysta1/PadNorm.git
cd PadNorm

cargo +1.100.1-x86_64-pc-windows-gnullvm build --release --locked
.\target\release\padnorm.exe
```

### Linux x86_64

编译环境：

- Linux x86_64
- Rust **1.100.1**，使用 `x86_64-unknown-linux-gnu` 工具链。
- C 编译器及开发头文件、CMake 3.16 或更新版本，以及 GNU Make。
- GNU tar、pkg-config 和 libudev 开发头文件。
- Git、Python 3.11 或更新版本，以及可下载 Cargo 依赖和原生后端工具链的网络环境。

Arch Linux 构建依赖可用 `sudo pacman -S --needed base-devel cmake git python tar systemd-libs` 安装，Rust 另装。

```sh
git clone https://github.com/ICEcrysta1/PadNorm.git
cd PadNorm

cargo build --release --locked
chmod +x ./target/release/padnorm
./target/release/padnorm
```

Cargo 会调用各 crate 的构建入口，在 二进制 同级准备 VIIPER、SDL3 和 LLVM-MinGW 所需的 动态链接库。原生构建脚本使用 Python 标准库，Cargo 优先从 `PATH` 查找 Python，其次使用项目的 `.venv`。Windows 上由 Cargo 直接启动所选环境的基础解释器。开发时可用 `cargo +1.100.1-x86_64-pc-windows-gnullvm run --locked`。

虚拟手柄运行库的构建细节见 [VIIPER 构建说明](./crates/padnorm-viiper/scripts/BUILD.md)。

## 许可

第三方组件、Rust 依赖与界面素材的来源、许可证及必要版权声明统一见 [THIRD_PARTY_NOTICES.md](./third_party/THIRD_PARTY_NOTICES.md)。依赖版本由 `Cargo.lock` 锁定；清单以表格链接上游来源，随二进制所需的许可文本集中保存在附录。

随仓库提供的组件另保留独立原文：[HidHide](./third_party/hidhide/LICENSE.txt)、[USBip](./third_party/usbip-win2/LICENSE.txt)、[VIIPER](./third_party/viiper/LICENSE.txt) 和 [VIIPER GPL 全文](./third_party/viiper/COPYING.txt)。

发行目录包含主程序、运行库、本项目 `LICENSE`、第三方清单及 `licenses/` 中的组件声明。发布时请保留完整目录，并按 GPL 提供对应源码、原生扩展补丁及构建说明。

PadNorm 与 Sony、Microsoft、Nintendo、Valve 无隶属或背书关系，相关商标仅用于标识兼容设备。

本项目采用 **GNU General Public License v3（GPL v3）**，完整条款见 [LICENSE](./LICENSE)。

Copyright (C) 2026 ICE_crystal.

## 反馈方式

有关 [PadNorm](https://github.com/ICEcrysta1/PadNorm) 的 bug 与功能建议，请访问 [GitHub Issues](https://github.com/ICEcrysta1/PadNorm/issues)。

报告问题时，请附上 PadNorm 版本、操作系统版本、手柄型号、复现步骤和界面中的错误信息。涉及映射或插件时，可同时提供相关配置和插件版本。
