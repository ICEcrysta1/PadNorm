<h1 align="center">PadNorm</h1>

<p align="center">
  <a href="https://github.com/ICEcrysta1/PadNorm/releases/latest"><img src="https://img.shields.io/github/v/release/ICEcrysta1/PadNorm?label=PadNorm&labelColor=555&color=blue&logo=github" alt="PadNorm 最新版本" /></a>
  <img src="https://img.shields.io/badge/Rust-2024-dea584?labelColor=555&logo=rust" alt="Rust 2024" />
  <a href="https://iced.rs/"><img src="https://img.shields.io/badge/Iced-0.14-3645ff?labelColor=555" alt="Iced 0.14" /></a>
  <a href="https://luajit.org/"><img src="https://img.shields.io/badge/Plugins-LuaJIT-2c2d72?labelColor=555&logo=lua" alt="LuaJIT 插件" /></a>
  <img src="https://img.shields.io/badge/Platform-Windows-0078d4?labelColor=555" alt="Windows 平台" />
</p>

PadNorm 是一个面向 Windows x64 的手柄映射工具，使用 Rust 与 Iced 构建。通过可视化界面配置手柄按键、摇杆和扳机，将输入映射到手柄、键盘、鼠标或插件，并按手柄型号保存多套配置。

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
| 系统 | Windows 11 x64 |
| 驱动 | HidHide 1.5.230 或以上、USBip 0.9.8.1 或以上 |

### 支持的设备

| 设备 | 连接方式 |
| --- | --- |
| DualSense | USB 有线、蓝牙 |
| DualSense Edge | USB 有线、蓝牙 |
| Xbox 360 | USB 有线 |

接管路径按表中型号提供。其他 SDL 识别的手柄可以显示在设备列表中。

## 快速开始

1. 下载 [Release](https://github.com/ICEcrysta1/PadNorm/releases/latest) 发布包，或[自行编译二进制](#自行编译二进制)
2. 安装 [HidHide](./third_party/hidhide/HidHide_1.5.230_x64.exe) 和 [USBip](./third_party/usbip-win2/USBip-0.9.8.1-x64.exe) 驱动，按安装程序提示完成设置及必要的重启。
3. 连接支持的手柄，运行 `padnorm.exe`。
4. 在左侧选择设备并启用接管，在手柄示意图中选择要调整的控件。
5. 编辑映射后点击“保存并应用”。可为同一型号新建多套配置，按需切换。

配置保存在可执行文件同级的 `config/` 目录，首次运行时自动生成。备份或迁移配置时，请保留该目录。

HidHide 用于隔离实体手柄输入，USBip 与 VIIPER 后端用于提供虚拟手柄输出。

## 插件开发

插件使用 `manifest.yaml` 声明能力和文件清单，通过 LuaJIT 脚本处理输入；也可声明配置项，由宿主生成配置界面。

- [插件开发文档](./docs/plugins/README.md)：声明格式、配置项、Lua 接口与在线发布方式。
- [官方直通示例](https://github.com/ICEcrysta1/padnorm_plugins/tree/main/plugins/ICE_crystal/passthrough_example)：按钮、摇杆和扳机插件的最小示例。

本地安装时，在插件页面点击“从文件安装”，选择插件的 `manifest.yaml`。请仅安装来源可信的插件。

## 自行编译二进制

编译环境：

- Windows x64，Rust **1.100.0**，使用 `x86_64-pc-windows-gnullvm` 工具链。
- LLVM-MinGW（UCRT）和 GNU Make。
- Git、Windows PowerShell、`curl.exe`，以及可下载 Cargo 依赖和原生后端工具链的网络环境。

在 PowerShell 中执行：

```pwsh
git clone https://github.com/ICEcrysta1/PadNorm.git
cd PadNorm

cargo build --release --locked
.\target\release\padnorm.exe
```

发布文件位于 `target/release/` ，构建过程会自动准备 VIIPER 原生扩展及运行资源。

运行或复制构建产物时，请一并保留 `padnorm.runtime-files` 列出的同级 DLL、`LICENSE`、`THIRD_PARTY_NOTICES.md` 和 `licenses/` 资源。

发布时，`scripts/package_release.ps1` 从指定的 Cargo 产物目录读取 `padnorm.exe` 和 `padnorm.runtime-files`，将程序与清单所列资源组装到发行目录。

```pwsh
cargo build --release --locked --target x86_64-pc-windows-gnullvm --target-dir target/custom
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package_release.ps1 -ArtifactDirectory target/custom/x86_64-pc-windows-gnullvm/release -OutputDirectory target/dist/padnorm
```

使用默认构建命令时，将 `-ArtifactDirectory` 指向 `target/release`。

虚拟手柄运行库的构建细节见 [VIIPER 构建说明](./crates/padnorm-viiper/upstream/BUILD.md)。

### Linux x86_64 构建与打包

Cargo 将 `padnorm` 写入产物目录，并将 VIIPER 共享库及许可证登记到 `target/viiper_raw_linux/runtime/padnorm.runtime-files`。打包脚本将两处的产物合并到发行目录。

```bash
cargo +1.100.0 build --release --locked
bash scripts/package_release.sh target/release target/dist/padnorm-linux-x86_64
```

使用 `--target` 或 `--target-dir` 时，第一个参数填写实际生成 `padnorm` 的目录。Linux 桌面入口和系统 USB/IP 挂接仍需平台后端支持。

## 许可

第三方组件、Rust 依赖与界面素材的来源、许可证及必要版权声明统一见 [THIRD_PARTY_NOTICES.md](./third_party/THIRD_PARTY_NOTICES.md)。依赖版本由 `Cargo.lock` 锁定；清单以表格链接上游来源，随二进制所需的许可文本集中保存在附录。

随仓库提供的组件另保留独立原文：[HidHide](./third_party/hidhide/LICENSE.txt)、[USBip](./third_party/usbip-win2/LICENSE.txt)、[VIIPER](./third_party/viiper/LICENSE.txt) 和 [VIIPER GPL 全文](./third_party/viiper/COPYING.txt)。

Windows 构建将本项目 `LICENSE`、第三方清单和配套组件声明复制到主程序同级，Linux 构建将这些文件置于 `target/viiper_raw_linux/runtime/`。两种构建均通过 `padnorm.runtime-files` 登记运行资源。发布时请保留清单所列文件，并按 GPL 提供对应源码、原生扩展补丁及构建说明。

本项目采用 **GNU General Public License v3（GPL v3）**，完整条款见 [LICENSE](./LICENSE)。

Copyright (C) 2026 ICE_crystal.

## 反馈方式

有关 [PadNorm](https://github.com/ICEcrysta1/PadNorm) 的 bug 与功能建议，请访问 [GitHub Issues](https://github.com/ICEcrysta1/PadNorm/issues)。

报告问题时，请附上 PadNorm 版本、Windows 版本、手柄型号、复现步骤，以及界面中的错误信息；涉及映射或插件时，可同时提供相关配置和插件版本。
