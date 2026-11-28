# 原始 HID 后端

`viiper_raw.h` 和 `raw.patch` 是本项目维护的扩展，不属于 VIIPER 官方发行包。`third_party/viiper/` 保留下载的官方文件。扩展基于 [VIIPER 源码提交 ef817d51ca1175c86c6c485c0bf52822c5d6ae49](https://github.com/Alia5/VIIPER/tree/ef817d51ca1175c86c6c485c0bf52822c5d6ae49)，沿用上游 GPL-3.0 许可。

在 Windows x64 的 PowerShell 中从仓库根目录执行标准构建：

```powershell
cargo build
```

根目录 `build.rs` 在需要时并行准备 raw 后端、SDL 和 Windows UTF-8 清单。`scripts/build_viiper_raw.ps1` 通过 `build.sha256` 的首行校验 raw 后端的构建输入和 DLL，发布运行资源后在同一文件登记输入及产物的元数据。Cargo 根据该记录判断能否跳过脚本，并跟踪脚本列出的文件。`cargo check`、`cargo test` 也使用同一个准备入口。只需单独维护 raw 后端时，可执行 `powershell -ExecutionPolicy Bypass -File scripts/build_viiper_raw.ps1`。EXE 同级部署由 Cargo 构建入口负责。

脚本需要 PATH 中的 LLVM-MinGW（UCRT）、Git、curl 和网络。源码归档、Go 1.27.2 均核对 SHA256；Go 依赖使用上游 `go.mod`、`go.sum`，以 `-mod=readonly` 构建。下载和工具链放在 `.tmp/viiper_raw/`，默认源码工作副本与构建缓存位于 `target/viiper_raw/`，分发资源位于其 `runtime/`；实际需要重新编译时才重建 `source/`，不会修改官方 DLL。指定Cargo目标目录时，由构建入口传入对应的原生输出目录。生成的 `libVIIPER_raw.h` 是 Go 导出的全量头，项目仅维护精简的 `viiper_raw.h`。需要重新分发修改版 DLL 时，应同时提供该固定版本的完整对应源码及补丁。

根构建脚本收集 runtime 资源、LLVM 运行库及许可证，增量同步到编译缓存和成品目录的当前 profile 根目录。源和目标文件的元数据匹配上次同步记录时直接复用，元数据变化后按内容比较。Cargo 将正式 release 程序输出到 `target/release/`，编译缓存位于 `target/x86_64-pc-windows-gnullvm/`。每个部署目录通过 `padnorm.runtime-files` 记录运行资源，只清理旧清单中已移除的资源。程序成品由 Cargo 管理，用户配置独立保存在 `config/`。正式应用从 EXE 同级读取 `libVIIPER_raw.dll`。分发时应携带程序及清单中的完整运行资源。

`CreateDualSenseRawDevice` 创建标准 DualSense（054c:0ce6），`CreateDualSenseEdgeRawDevice` 保留 Edge（054c:0df2）身份与原 ABI；两者参数相同，都接收 HID 报告描述符、USB speed 和 bInterval，并在挂接前注册原始控制回调。USB 来源传入实体描述符；蓝牙来源传入长度0以选择内置USB布局，由Rust负责转换输入、反馈及feature。标准与 Edge 的产品字符串、报告描述符和端点参数各自独立，不共享可变描述符。两种设备继续共用 `SubmitDualSenseEdgeRawInput` 和原有移除入口。

蓝牙来源先以 `auto_attach=0` 创建设备，提交首帧后调用 `AttachDualSenseRawDevice` 挂接到本机。输入报告使用 4096 帧的 FIFO，满时提交返回失败，不覆盖旧帧；只接受 USB DualSense / Edge 的完整 64 字节、ID 1 报告。等待输入不使用轮询超时，也不重建或重放输入。输出和 feature 请求以原始字节回调，负 USB errno 传回 USB/IP 客户端。移除设备、总线或服务时，先关闭 raw 队列并等待正在执行的回调返回；调用者必须保证回调有界，并保持 userdata 存活至移除完成。Go DLL 不可卸载。

此后端只代理 HID 接口；不会创建实体手柄的 USB 音频接口。实际报告频率仍须通过实体与虚拟设备的读回进行验证。

正式程序使用`127.0.0.1:0`，由系统在服务绑定时分配可用TCP端口，避免固定端口落入Windows保留范围。扩展导出的`GetUSBServerPort`接收有效服务句柄并返回实际端口；DS与Xbox共用服务初始化，自动挂接及退出时取消USBip重连均使用该实际端口。显式指定至少1024的端口仍受支持。
