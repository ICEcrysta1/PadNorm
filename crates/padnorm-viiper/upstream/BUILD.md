# VIIPER 构建

PadNorm 使用 VIIPER 的 DualSense、DualSense Edge 和 Xbox 360 设备接口创建同型号虚拟 USB 手柄。实体输入由 SDL Gamepad 提供。DualSense 的虚拟报告和 Feature 响应由 VIIPER 生成，震动和可识别的灯色经 SDL 返回实体。

本项目的源码补丁 `raw.patch` 基于 [VIIPER 源码提交 ef817d51ca1175c86c6c485c0bf52822c5d6ae49](https://github.com/Alia5/VIIPER/tree/ef817d51ca1175c86c6c485c0bf52822c5d6ae49)，沿用 GPL-3.0。补丁提供实际监听端口查询、USB/IP 总线访问同步和高速轮询间隔修正，并修正 DualSense 反馈回调同步、双触点 ID 和虚拟 USB 产品名称串用。官方发行文件位于 `third_party/viiper/`。

Windows x64 从仓库根目录执行 `cargo build`。构建入口并行准备 VIIPER、SDL 和 Windows UTF-8 清单。单独构建 VIIPER 可执行 `powershell -ExecutionPolicy Bypass -File crates/padnorm-viiper/upstream/build_viiper_raw.ps1`。

脚本使用 LLVM-MinGW（UCRT）、Git、curl 和 Go 1.27.2。下载包由 SHA256 校验，Go 依赖按上游 `go.mod`、`go.sum` 以 `-mod=readonly` 构建。工具链缓存位于 `.tmp/viiper_raw/`，默认生成目录为 `target/viiper_raw/`。脚本在 `build.sha256` 中登记构建输入、DLL 和发布资源，Cargo 据此复用产物。

Cargo 将 `libVIIPER_raw.dll`、运行依赖和许可证增量部署到 EXE 同级目录，由 `padnorm.runtime-files` 记录。分发时携带清单内的资源，并按 GPL 提供对应版本源码与补丁。

正式程序以 `127.0.0.1:0` 启动 USB/IP 服务。自动挂接与退出时取消 USB/IP 重连使用系统分配的实际端口。Go DLL 在会话释放后仍保持加载。
