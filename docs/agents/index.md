# 项目目录

`docs/agents/` 下的文档供智能体按任务查阅。本文件仅提供分类索引，具体目录、文件职责和运行边界由对应分类维护；路径均相对仓库根目录。

| 分类 | 文档 | 范围 |
| --- | --- | --- |
| 工程与资源 | [工程与资源](./project.md) | 模块声明与实现归属、核心 settings.yaml 与独立 GUI 配置 gui.yaml、fs-kit 包的文件读写、目录替换与中断恢复、监视与等待、padnorm-message 结构化消息、统一显示出口与 padnorm-i18n 渲染、独立核心库包 padnorm-core、padnorm-app 可执行入口及前端选择、padnorm-gui 桌面前端库、核心内部设备任务分派、应用生命周期、Iced分区与客户区尺寸恢复及退出保存、映射与全局插件及设置页面切换、按型号保留映射草稿与属性栏、四层映射与Shift切层后继续输入、界面及按键图标与手柄素材目录、调试模式下未连接设备预览、公共控件与通用 SVG 光效、独立主题包 padnorm-theme 的配色、圆角与排版及前端适配、响应曲线预览及SVG形状选择、默认构建全部成员的虚拟 workspace 根目录、插件子模块目录、EXE同级配置与运行库、GitHub Actions 与工作区依赖边界检查、Cargo编译与组件独立构建及发行组装、本地资源、tests/src下与src一一对应且以_test为后缀的单元测试与辅助实现 |
| 设备 | [设备](./devices.md) | padnorm-gamepad 统一控件与协议能力定义、padnorm-sdl 运行库部署、采样和热插拔、padnorm-platform 接管与事件分派、Windows/Linux 设备发现、隔离和虚拟手柄挂接、设备运行时、padnorm-viiper 的 DualSense、DualSense Edge、DualShock 4、Xbox 360 和 Nintendo Switch 2 Pro 输出、键鼠系统输出、手柄 SVG 与布局 |
| 插件注册与适配 | [插件注册与适配](./plugins.md) | 独立接口包、本地目录列表及失败条目、全局启停和使用时间、offline与online目录隔离、本地和在线安装、覆盖更新、中断恢复、卸载及快照刷新、重复GUID保留原占用者和启动冲突拒绝双方、官方与第三方在线仓库配置及YAML清单获取、在线仓库设置页的草稿保存与重载及来源状态、在线插件搜索筛选与完整目录安装及更新回滚、展示版本及简介、控件及主题能力声明注册与错误隔离、Lua主题求值及设置页选择、按插件归属的分级诊断、PNG logo及控件图标、GUID与控件ID配置、清单声明枚举与分类索引、共用抽象实体快照和插件输入帧、插件输出与会话复位、宿主接入边界 |
