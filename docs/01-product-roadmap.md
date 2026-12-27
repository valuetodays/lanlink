# 01 · 产品路线 V0.1

确认日期：2026-12-22。P00–P08 取代此前 M0–M7 候选阶段；旧实验编号与能力 ID 保留。P00 工程基线已验收；其余产品通信能力为计划。

## 1. 首批平台与里程碑

- Windows 10/11 x64、Linux x64（Ubuntu 优先）为首批目标，从 P00 起考虑平台差异；macOS 后续支持，实测前不作兼容声明。
- 近期里程碑：P05 结束时，Windows/Linux 的 GUI 主入口和 CLI 正式辅助入口共享双向文字、图片和文件通信能力，且与目标飞秋版本实际互通。GUI 尽早可用并逐项接入 P03–P05，不等 CLI 全部完成；CLI 用于调试、自动化和无桌面环境。
- 首个正式版本（候选 v0.1.0）：P08 安全、兼容、稳定性及桌面验收通过后发布；不提前承诺日期。

| ID | 功能 | 验收 |
| --- | --- | --- |
| F01 | 文本 | 双向、中英文无乱码，确认与失败状态明确 |
| F02 | 图片 | 双向实际图片消息；GUI 直接展示，CLI 可接收保存和输出事件；普通图片文件不算图片消息 |
| F03 | 文件 | 双向、接收确认、进度、取消、大小/完整性校验 |

自动发现、上下线、消息确认及异常处理为必要支撑。群聊、历史持久化、文件夹、断点续传、复杂分组、自动更新、互联网通信、自有新协议均非近期目标。

## 2. 阶段安排

| 阶段 | 交付重点 | 验收门槛 | 状态 |
| --- | --- | --- | --- |
| P00 | 跨平台工程基础、架构、CI、代码质量、文件日志 | [详细实施计划](09-phase-00-implementation-plan.md) 所有必需任务通过 | verified（2026-12-22） |
| P01 | Daemon、IPC、CLI 基础 | 本地常驻、启停/状态、实时监听与定时接收、退出码、机器可读输出；合成事件验证，不要求 LAN 互通 | verified（2026-12-23，Windows 11 / Ubuntu 实机；Win10 延期，见 [P01.06](22-phase-01-target-acceptance.md)） |
| P02 | 设备发现及在线状态 | 研究目标飞秋版本资料，互相发现、上下线、多网卡与异常场景；真实双端证据 | in-progress（[P02.07](24-phase-02-target-acceptance.md)，P02.06 自动化双平台 CI 完成，P02.07 真实 LAN/飞秋待验收） |
| P03 | F01 文本收发 | 跨平台及飞秋双向文本，确认、去重、超时 | in-progress（[P03 §68](26-phase-03-implementation-plan.md)，Windows D2c 和实机待验收） |
| P04 | F02 图片收发 | 目标飞秋实际扩展研究，双向图片消息、格式/大小限制、接收内容验证 | planned |
| P05 | F03 文件收发 | 跨平台及飞秋双向文件、进度、取消、完整性验证及路径保护；近期里程碑 | planned |
| P06 | 跨平台 Desktop | 框架实测选型、聊天界面、托盘、中文输入、皮肤与高 DPI；复用 Daemon | in-progress（[Desktop 06A～06C 设计与验证](27-desktop-06a-conversation.md)、[02D](28-desktop-02d-window.md)、[04A](29-desktop-04a-preferences.md)、[04B 设置窗口](30-desktop-04b-settings.md)，实机暂缓） |
| P07 | 可观测性与性能 | 可关闭 Prometheus、Grafana、资源与吞吐基线、长时稳定性测试 | planned |
| P08 | 正式发布 | 安全门槛、Windows/Linux 实机与兼容性验收、打包及发布 | planned |

2026-12-25 维护者确认：在不关闭 P02 或降低其真实 LAN/飞秋验收门槛的前提下，允许 Desktop 独立研发增量提前进行；63 项功能及八批顺序见 [并行研发与 Desktop 计划](25-parallel-development-and-desktop-plan.md)。P03–P05 共同功能里程碑不变，实机集中验收。同日最新澄清：GUI 是更重要的主要产品入口，CLI 是正式辅助入口；尽早交付 GUI 最小可用原型，通信能力按 Core/Daemon/IPC、GUI、CLI 纵向同步推进。egui/eframe 首选，Slint 备用，Qt 暂缓，暂缓界面美化而非 GUI 功能。详见该计划 §0。

每阶段开始前明确子任务、依赖、范围、测试及真实环境验收；逐项提交、CI 通过后推进。产品研究按需复用 EXP 实验，不按 EXP 序号全量前置执行。UI 框架、IPC 技术、Rust 依赖及性能预算由后续实测确定。

## 3. 兼容验收矩阵

每个组合分别验证文本、图片、文件的双向正常与异常场景。全部待验证。

| 组合 | 文本 | 图片 | 文件 |
| --- | --- | --- | --- |
| LanLink Windows ↔ LanLink Windows | planned | planned | planned |
| LanLink Linux ↔ LanLink Linux | planned | planned | planned |
| LanLink Windows ↔ LanLink Linux | planned | planned | planned |
| LanLink Windows ↔ 目标飞秋 Windows | planned | planned | planned |
| LanLink Linux ↔ 目标飞秋 Windows | planned | planned | planned |

P06 另验证 CLI ↔ Desktop 混合使用，macOS 在有实机与明确范围后加入。单机 CI 不是双端互通证据。

## 4. 发布门槛与性能

飞秋旧协议可能无法提供现代身份验证或加密，须显式标识风险、禁止隐式降级；未验证的兼容模式仅用于授权隔离环境。正式分发前须确认目标版本、接收授权、文件路径保护、大小和并发限制以及安全策略；不得声称旧协议提供未经验证的安全性。

开发便利度优先，性能无明显不可接受问题即可保留候选。既有能力矩阵中的数值作为待测参考，不是强制承诺。统一记录按平台的发布包体积、冷启动、私有内存、工作集、CPU、GPU、线程和句柄、托盘长时待机、聊天窗口与 DPI；启用/关闭监控对照。以实际结果和维护成本定预算。
