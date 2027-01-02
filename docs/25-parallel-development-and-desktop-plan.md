# 25 · 并行研发与 Desktop 分阶段实施计划

当前 63 项核对与 D08 状态处理见本文 §6 起。以下按历史批次保留。

确认：2026-12-25（北京时间），维护者批准。状态：in-progress（第一批启动），不是 P02 完成或 Desktop 验收。基线 main `35327b3b9a240aebbdc20e5a539088fa58821168`，[PR #86](https://github.com/valuetodays/lanlink/pull/86)，[main CI #263](https://github.com/valuetodays/lanlink/actions/runs/51697425162) Windows/Ubuntu jobs 及 P02.07A 单测与下载预检均 success。

2026-12-27 续订顺序见 [Desktop 06A～06C 会话与后续研发顺序](27-desktop-06a-conversation.md)。06A～06C 的自动化证据见 §7、§9、§11。当前采用单窗口多草稿切换，应用内提示和窗口关注请求已接入。多窗口、原生通知中心及真实系统体验未验收。[Desktop 02D 窗口及托盘](28-desktop-02d-window.md) 自动化门禁已通过，真实托盘及多屏缩放等待集中验收。[Desktop 04A 本地偏好](29-desktop-04a-preferences.md) 已通过双平台自动化，[04B 设置窗口](30-desktop-04b-settings.md) 已通过 04B1～4 的双平台自动化，含通知开关和日志级别及目录。04B5a 手选网卡及重新枚举已通过自动化。04B5b 已接入明确授权的前台发现启动。04B5c Ubuntu 双链路隔离进程验证及双平台回归通过，详见 [§7.6](30-desktop-04b-settings.md)。04B6 关于页与离线构建查询通过双平台自动化，详见 [§8.2](30-desktop-04b-settings.md)。下一批按 [研发顺序](27-desktop-06a-conversation.md) 推进 P03.05A 综合自动化。原功能编号与验收边界保留。

## 0. 2026-12-25 产品入口与优先级澄清（维护者最新决定，覆盖下文旧批次顺序）

- **GUI 和 CLI 均为核心产品入口，GUI 的产品优先级更高。** Desktop 是普通桌面用户的主要操作界面；CLI 是调试、自动化与无桌面环境使用的正式辅助入口，而非普通用户必须使用的入口。UI 够用指视觉、装饰和复杂交互暂缓，不等于推迟 GUI 功能到 P05 之后。Core/Daemon 不依赖任一前端；两个端通过同一 typed IPC，共用发现、收发、状态与权限控制，不复制业务。保留 63 项 backlog 及原验收要求，不把 GUI 仅视为可选外壳。
- 当前执行顺序：收尾 01A 后先推进 01B egui/eframe 最小可用原型及 01C 桌面骨架；尽早接真实 Daemon 连接状态、设备列表及基础窗口，优先实现主产品可用的交互。P03 文本、P04 图片、P05 文件按纵向功能增量交付：Core/Daemon/IPC → GUI 的用户操作与真实状态 + CLI 对应调试/无桌面能力 → 自动化回归。允许在 UI 构建或实机验证受阻时先开发不依赖 UI 的协议/逻辑，但不能以 CLI 完成代替 GUI 功能，不要求先完成 P03–P05 全部核心才开始 GUI。UI 浅色/深色、动画、皮肤、多窗口精细体验等非必要美化暂缓；正常/失败状态、必要授权、接收确认与安全不降级。真实飞秋互通仍需实机。
- 桌面候选只考虑 **egui + eframe（首选）和 Slint（对照/备用）**。Qt 暂缓，不安装 SDK、不制作 Qt 原型，待维护者实际查看界面后再议。01A 的 Qt 资料及验证工具对候选标识的既有支持仅作历史记录，不构成执行授权；不修改已通过验证的报告契约。
- 01B 的 egui 原型仅做最小可用窗口（设备列表、输入、基本弹框）、合成验收及实际 IPC 接入所需的边界；原型及早安排，与通信研发按可用 IPC 能力推进；不做仅有装饰性页面，不阻塞独立核心逻辑，也不延后主要 GUI 功能。若 egui 满足当前需求，不强制先制作完整 Slint 对照，不提前优化视觉主题、多皮肤、复杂交互或性能专项。保留 Slint 备选，实际界面由维护者集中体验后决定是否需要换框架或追加对照。
- 当前证据：PR #87 已合并为 `acd7af027b7d8c9eeedaa9ddf287b8766ce8d627`，[main CI #266](https://github.com/valuetodays/lanlink/actions/runs/51699326894) 双端 success；[PR #88](https://github.com/valuetodays/lanlink/pull/88) 原 head `5231a9aa65773cabc0d462871f784596aff77853`，[CI #265](https://github.com/valuetodays/lanlink/actions/runs/51699182127) Windows/Ubuntu 完整 success，实际 EXP-15 8/8（Windows 1.043s、Ubuntu 1.022s）；因 main 已更新，重新同步并以新 head 双平台 CI、合并后独立 main CI 为门禁。不是 GUI 原型验收。
- P02.07B3 仍待家庭实机，固定 #249 不变；普通账户、断链、飞秋兼容、发布安全与双平台门禁均保留。UI 够用不是降低这些门槛。

## 1. 调整研发顺序而非降低验收门槛

维护者在公司期间，AI 推进不依赖真实 LAN、用户操作、目标飞秋的功能设计、实现、自动化测试、双平台 CI 和文档；维护者回到家庭授权隔离环境后集中实机验收。既有产品/知识双路线（docs/08）不变；本文件进一步拆分研发与实机验收。P03–P05 是 GUI 主入口与 CLI 正式辅助入口共同的产品功能目标；允许提前实施 P06 可独立验证的增量，不要求 P02 实机完成才能开始。每个增量先说明范围、接口依赖、风险和测试，小 PR 精确 head 双平台门禁通过后才合并，独立 main CI 再确认。不将 mock/CI/源码存在当成实机 verified。

P02.07B3 工具已合并，**实机延期**，仍用固定产品 CI #249 / e1ccdec2707f083abcad0da9c7c93197f1a58e8f 两平台原 ZIP，参见 [docs/24 §8](24-phase-02-target-acceptance.md#8-p0207b3-自有-daemon-强退沉默失联与恢复验收工具待实机)。保留两次自有强退、60/300 秒、正常 EXIT 的原始判据和待确认网络；不在办公共享 LAN 上运行发现。另保留真实断链/撤销恢复、普通专用账户、Linux 实机双 NIC、目标飞秋兼容及 Win10 普通账户延期。B1 120/120 和 B2 Windows 隔离仅阶段性证据；不关闭 P02 或提升 C00/C02/C04/C10 状态。新桌面候选不能替代 #249。

## 2. 经确认的功能清单（63 项）

A–F 是本文件的局部 backlog ID，非 docs/01 的 F01–F03 产品 ID。P0 优先、P1 后续、P2 更晚；优先级不是当前实现状态。全部均为待实施候选；已存在的 Daemon IPC、设备模型和日志应复用，不能重复建设。

| ID | 功能 | 优先级 |
| --- | --- | --- |
| A01 | 跨平台 GUI 框架选型与原型 | P0 |
| A02 | 主窗口、最小化、关闭、调整大小 | P0 |
| A03 | 系统托盘 | P0 |
| A04 | 托盘菜单 | P0 |
| A05 | GUI 与 Daemon IPC 通信 | P0 |
| A06 | 窗口位置和大小记忆 | P1 |
| A07 | GUI 单实例运行 | P1 |
| A08 | 高 DPI 及多分辨率适配 | P1 |
| B01 | 设备列表展示 | P0 |
| B02 | 在线、离线、失联状态展示 | P0 |
| B03 | 设备列表实时更新 | P0 |
| B04 | 搜索与过滤 | P1 |
| B05 | 排序 | P1 |
| B06 | 设备详情弹框 | P1 |
| B07 | 双击设备打开聊天窗口 | P0 |
| B08 | 设备右键菜单 | P1 |
| C01 | 独立聊天窗口 | P0 |
| C02 | 消息气泡 | P0 |
| C03 | 文本输入区域 | P0 |
| C04 | Enter 发送、Shift+Enter 换行（不得截断 IME composition） | P0 |
| C05 | 消息时间展示 | P0 |
| C06 | 发送中、已确认、失败状态 | P0 |
| C07 | 失败消息重新发送（明确未确认与重复风险） | P1 |
| C08 | 多聊天窗口管理 | P1 |
| C09 | 消息复制、选择 | P1 |
| C10 | 图片消息展示 | P1 |
| C11 | 文件消息卡片 | P1 |
| C12 | 文件传输进度展示 | P1 |
| C13 | 未读消息数量 | P1 |
| D01 | 信息提示弹框 | P0 |
| D02 | 警告、错误弹框 | P0 |
| D03 | 确认、取消弹框 | P0 |
| D04 | Toast 轻量提示 | P0 |
| D05 | 新消息桌面通知 | P1 |
| D06 | 文件接收确认弹框 | P1 |
| D07 | 文件传输失败提示 | P1 |
| D08 | Daemon 连接中断与恢复提示 | P1 |
| D09 | 退出程序确认弹框 | P1 |
| E01 | 设置窗口与分类导航 | P0 |
| E02 | 用户昵称配置 | P0 |
| E03 | 设备显示名称配置 | P0 |
| E04 | 网卡选择与发现授权界面 | P0 |
| E05 | 配置保存及读取 | P0 |
| E06 | 浅色、深色、跟随系统主题 | P1 |
| E07 | 字体大小 | P1 |
| E08 | 消息通知开关 | P1 |
| E09 | 默认文件接收目录 | P1 |
| E10 | 日志级别及日志目录 | P1 |
| E11 | 开机自动启动（显式 opt-in） | P2 |
| E12 | 关于页面、版本及构建信息 | P1 |

| ID | 核心功能 | 对应阶段 |
| --- | --- | --- |
| F01 | 文本消息编解码 | P03 |
| F02 | 消息 ID 及状态机 | P03 |
| F03 | ACK 确认机制 | P03 |
| F04 | 消息去重、重试、超时 | P03 |
| F05 | CLI /sendtext 命令 | P03 |
| F06 | 图片格式和大小校验 | P04 |
| F07 | 文件元数据模型 | P05 |
| F08 | 文件完整性 SHA256 校验 | P05 |
| F09 | 文件传输进度计算 | P05 |
| F10 | 文件路径安全校验 | P05 |
| F11 | 本地配置管理模块 | 通用 |
| F12 | 自动化 UI 测试基础设施 | P06 |
| F13 | Prometheus 指标（默认关闭） | P07 |

## 3. 八批实施安排

| 批次 | 范围 | 自动化门槛 | 仍需实机 |
| --- | --- | --- | --- |
| 01 | A01、F12：框架比较、共同原型、桌面骨架、测试 | 固定候选依赖/许可，双平台构建、可重复启动退出、交互测试、证据 | 真实 IME/DPI/多屏、资源与体验 |
| 02 | A02–A04、A06–A08、D01–D04/D09：窗口/托盘/弹框 | 窗口状态和响应、事件队列有界、取消/退出及重复实例；按能力运行平台 smoke | 真实托盘/缩放/系统行为 |
| 03 | A05、B01–B08、D08：真实 IPC 设备列表 | 复用 typed client，快照/订阅/断连重查，disabled/empty/stale/offline 区分，GUI 退出不 stop Daemon，mock 与真实本机测试分离 | 实际多主机事件 |
| 04 | E01–E12、F11：设置、主题、持久化 | 默认安全、非法配置、原子保存/恢复、权限与路径、主题切换；E11 可延后 | 实际系统自动启动及配置路径行为 |
| 05 | F01–F05：P03 文本 Core/Daemon/IPC、CLI；与第06批 GUI 按纵向功能增量同步 | 有界 codec、合成夹具/loopback、ACK/重试/去重/超时、CLI 错误码 | 真实 LAN、飞秋实际版本 |
| 06 | C01–C09/C13、D05：聊天 UI、真实文本接线 | 合成展示、正常/失败/取消、输入文本与状态、未读、实际本机 IPC；未确认不显示已送达 | IME、桌面通知、跨设备消息 |
| 07 | F06–F10、C10–C12、D06/D07：P04/P05 图片/文件及 UI | 格式/长度/路径/完整性/授权、进度/取消、流式有界，真实与模拟标记 | 跨系统/飞秋实际图片消息文件 |
| 08 | F13 及 P07/P08、集中验收和体验优化 | 指标默认关闭、资源/稳定性和回归；逐项检查未验收证据 | P02–P08 实机、安全、兼容、安装发布 |

原始批次表保留用于追溯；最新执行顺序以 §0 为准，优先 GUI 最小可用原型并与核心通信纵向推进，逐次只实施当前明确子任务。聊天 UI mock 只供显式开发模式，不出现在正常生产客户端；没有实际消息能力时显示不可用。UI 不独占监听，不直接发送 UDP，不自动选择网络或授权，不以 IP/昵称作为可信身份；不增加私有协议、不自动降级，不开启安全敏感默认行为。

## 4. 第一批拆分

- 01A（EXP-15）：资料评审、可重复的共用小型场景及测量/验收契约，先在实验目录推进；不锁定生产 GUI 依赖。
- 01B：先为 egui/eframe 实现最小场景，Slint 备用；固定版本和锁，实际双平台构建及可控启动/退出、自动化交互；按实测记录候选/失败。
- 01C：根据维护成本、许可、实际结果给出暂定选择及替换条件；若有重大分发许可、性能或架构风险，请维护者决定。随后独立 apps/desktop 骨架、自动化 CI，复用统一日志与真实 typed IPC 的边界（具体设备接线为第03批）。
- 01D：归档证据及后续实机计划；没有真实桌面环境的项目列为未验证。框架结论可修订，不能把初选当正式产品验证。

初始候选评审曾纳入 Qt Widgets；按 §0，当前仅推进 egui/eframe 与有需要时的 Slint，Qt 暂缓；选择基于同一任务、许可、依赖、跨平台构建、中文输入法、托盘、通知、多窗口、拖放、图片/皮肤、高 DPI 与资源开销。CAP C11–C13/C17/C23 不提前 verified，未锁定技术栈。产品、CI 与证据独立：现有 CLI/Daemon Cargo workspace、锁文件、双平台门禁、产物内容和固定 #249 保持不变，除非后续单独小 PR 批准修改。

### 01B1 结论与 01B2A 接线增量（2026-12-25）

- [PR #89](https://github.com/valuetodays/lanlink/pull/89) 已合并，main `1b3ef235d6506171ca8ec6d3e22ca39f23179236`，[Main GUI #4](https://github.com/valuetodays/lanlink/actions/runs/51703715648) 与 [Main 产品 #273](https://github.com/valuetodays/lanlink/actions/runs/51703715670) 均 success。01B1 双平台 headless 10/10、单元 2/2，Ubuntu Xvfb actual native window 正常退出；保留 Windows 实际窗口、中文字体/IME/DPI、资源、许可与分发待核查。详见实验 README；不扩大 P02 结论。
- 01B2A（含 01C 最小 workspace 骨架）：在独立 apps/desktop 中暂用 egui/eframe，真实 readonly status IPC 与统一 Desktop 日志，单请求后台 worker，启动查询一次及手动刷新，连接失败/日志错误显示，关闭不停止 Daemon。保留原始实验和根产品门禁，不自动启用网络。CI 使用专用账号自有 foreground Daemon (discovery disabled) 验证 absent/running/repeat/normal stop/absent，Linux native window 与关闭 GUI 后 Daemon 独立；模型单测、真实 IPC 进程测试和物理 UI 验收独立。当前 draft 待锁文件、双平台 CI，未宣称产品已验收。
- 下一次增量 01B2B/01B3 才接入真实 users 快照、设备状态及更新；不提前做文本收发。

### 01B2A 验收及 01B2B（2026-12-25）

- PR #90 精确 head `0df483637687370bc9006ccf5c2c0444c9f99d00` 的 Desktop #2、产品 #275、原型 #6 双平台 success，Desktop 各 3/3，真实进程 Windows 0.625s、Ubuntu 1.249s exit=0，Linux native 窗口与 Daemon 独立已通过。合并 main `1636e15c0810a51db8aa8325df0a711077c8a3d1` 的 Main Desktop #3、产品 #276、原型 #7 均 success。
- 01B2B 接入现有 typed users IPC 完整快照、手动查询与三态可滚动显示；disabled/空/错误分别显示，刷新时不保留虚假在线，数据不可信且不猜测旧编码，保留同用户 IPC 和网络授权边界。仅合成快照覆盖非空三态，实际本机默认禁用发现与 Daemon lifecycle 验证，真实 LAN 仍延期。无新依赖；实时更新留 01B3。详见 apps/desktop/README.md。

### 01B2B 实际验收及 01B3A（2026-12-25）

- PR #91 精确 head `9598c76bff3475089cef208dea171d828b5eb090`，[Desktop #5](https://github.com/valuetodays/lanlink/actions/runs/51708204680)、[产品 #278](https://github.com/valuetodays/lanlink/actions/runs/51708204664) 双平台 success；首次 #4 仅 Rustfmt 差异，已修正。squash main `aded58d494c127b8c937e9cf4c265897163514f6`，[Main Desktop #6](https://github.com/valuetodays/lanlink/actions/runs/51710540518)、[Main 产品 #279](https://github.com/valuetodays/lanlink/actions/runs/51710540457) 双平台 success。实际 Desktop 7/7 各，主线 process Windows 1.000s、Ubuntu 2.346s exit=0；真实 disabled users、状态查询与 Ubuntu native 窗口独立 Daemon 通过。非空真实 LAN、Windows 实际窗口仍未验证。
- 01B3 拆为 A 订阅桥接与实际连接生命周期，B 真实 GUI 接线。A 复用同账号 typed Subscription，单后台线程、恒定大小 sticky mailbox（连接变化与 peer dirty 信号，合并多个 peer 事件，不传递正文/身份）；连上及断连均置 resync，不能将事件当成完整设备状态。终止/溢出/断连后丢弃旧连接，至少 2s 后重连，不启动/停止 Daemon、不重新授权网络、不回放，不使用 CLI Ctrl+C handler。关闭 worker 发取消信号，不在 UI 线程 join；原 native connect/ACK/receive 的预算保留，不宣称硬实时。仅固定 subscription_changed 日志及结果，不记录 peer/地址/事件正文，日志故障可观察。A 仅通过 --watch-probe 与单测验证，不改变正常 GUI 的手动刷新行为。B 接线时在订阅建立后查询完整快照、事件合并重查、连接失效丢弃旧/在途快照、显示断开/恢复并保持 UI 非阻塞。
- A 新增三项单测（重连 sticky resync、六类 peer 事件合并与 fixture 忽略、错误/日志故障）；扩展 tools/desktop/verify_status.py 真实 Release IPC 专用用户进程场景 absent→connected→owned normal stop→disconnect→restart→connected，成功退出 watcher 后 Daemon 仍运行，固定日志和目录隐私；默认 discovery disabled，不引入产品网络或 fixture。Python AST 本地检查已通过；本地无 Rust 工具链，等待严格 fmt/Clippy/locked test/Release 及产品双平台 CI。真实 peer event 到 GUI 与真实 LAN 仍未验证；固定 #249 不变。

### 01B3A 验收及 01B3B（2026-12-25）

- [PR #92](https://github.com/valuetodays/lanlink/pull/92) 精确 head `4ceb73e46a791b5cce6cdb6446ddcd0ba3da7bd3`，[Desktop #8](https://github.com/valuetodays/lanlink/actions/runs/51713368140)、[产品 #281](https://github.com/valuetodays/lanlink/actions/runs/51713368145) 双平台 success；#7 仅 Rustfmt 两处差异，已修正。实际各 10/10；真实订阅 absent/connect/owned normal stop/disconnect/reconnect，Windows 5.391s、Ubuntu 9.312s exit=0。squash main `b2f2134b61318a1357f35ff2ac16e2878bbc4108`，[Main Desktop #9](https://github.com/valuetodays/lanlink/actions/runs/51713958335)、[Main 产品 #282](https://github.com/valuetodays/lanlink/actions/runs/51713958327) 双平台 success，实际各 10/10，Windows 5.375s、Ubuntu 5.106s exit=0。Linux native window、真实 disabled users 与正常 Daemon 独立生命周期通过；真实 LAN、Windows 实际窗口仍待验收。
- 01B3B：正常 GUI 接入 Watch 与 LiveDevices 控制器。首次订阅成功后查询完整快照；peer 事件合并为有界 dirty 信号，最多每250ms发起一次查询（无事件且未手动刷新不发查询），保留手动 Refresh devices（已连接且无查询在途时启用）。UI 每100ms读取有界 mailbox、非阻塞查询结果；事件不是 row patch，不宣称事件与快照原子同步。订阅中断/重连即清除旧快照，在途结果作废但仍占用唯一查询槽直到结束，重新连接后必取新快照；事件在途可合并触发下一次查询。展示连接、断开重试、日志故障；worker 异常退出则提示重启 Desktop；单次查询失败可手动重试或等待下个事件，不进行无界重试。不启动/停止 Daemon、不授权网络、不修改根 workspace 或 lock。
- 新增四项单测（旧结果丢弃、先订阅再查询及断开、事件合并与限速、两次连接间未绘制仍重查）；保留原三项订阅单测及进程 probe，新增同 GUI 控制器的 --live-probe，真实专用用户默认 disabled Daemon 不存在/连接后快照/停机清除/重启重新查询，检查两次 devices_checked 日志及独立退出。Linux native smoke 接入真实订阅和快照。Python AST 本地通过，Rust 无本地工具链，待双平台 CI（预计总14项 Desktop 单测）；非空真实 peer 与 GUI 使用体验仍待实机，固定 #249 不变。

### 01B3B 验收及 01B4（2026-12-25）

- [PR #93](https://github.com/valuetodays/lanlink/pull/93) 精确 head `fbb68f56d0ad61485a770a795f0e8bf40bc037a2`，[Desktop #11](https://github.com/valuetodays/lanlink/actions/runs/51714771161)、[产品 #284](https://github.com/valuetodays/lanlink/actions/runs/51714771121) 双平台 success；#10 仅一处 Rustfmt 差异，已修正。Desktop 各 14/14；实际 status/users、watch-probe、live-probe、默认 disabled Daemon 正常退出与重连、独立生命周期通过，Windows 9.750s、Ubuntu 9.710s exit=0。squash main `6e670805eab290a646ff0a930d9d8a7ad5d3a754`，[Main Desktop #12](https://github.com/valuetodays/lanlink/actions/runs/51715279319)、[Main 产品 #285](https://github.com/valuetodays/lanlink/actions/runs/51715279191) 双平台 success，实际各 14/14，Windows 9.703s、Ubuntu 10.622s exit=0；Linux native smoke 已接入订阅。真实非空 LAN 与 Windows 实际窗口待实机。
- 01B4（B04/B05）：对完整快照做本地搜索、状态筛选、排序的索引投影，不修改 Core/Daemon/IPC 或额外查询。搜索名称、主机名、IP/端口，去除首尾空白、ASCII 大小写不敏感；名称仍为可逆 ASCII 转义，不猜旧编码或把名称当身份；输入限制256字符。筛选 All/Online/Stale/Offline；默认状态 Online/Stale/Offline 再名称排序，可选名称或数值端点排序，同值使用原快照索引确定顺序。仅快照接受或控件变化重建，最多原快照行数索引，排序键临时分配；不每帧对全表排序、不存储额外 peer 副本。显示当前数量/总数，区分 disabled、无观测、无匹配。失效/查询前清除旧投影，控制值在当前窗口保留并用于新快照，不持久化、不记录搜索词；保留原订阅、限流、手动刷新、退出独立性和日志边界。
- 新增五项投影模型单测（名称/主机/端点与转义搜索，三态与组合筛选，名称/状态/数值端点稳定排序，替换快照保留控件，空与无匹配）及一项 DevicesPanel 接受快照/失效/复查与合成非空 headless 绘制单测。预计 Desktop 累计20项；保留真实 Release 本机 IPC 及 Linux native smoke。合成非空和 headless 不代替物理 UI/实际 LAN，Rust 无本地工具链，待精确 head 双平台门禁。无新依赖，固定 #249 不变。

## 5. 恢复实机验收

维护者回家后先恢复 docs/24 当前 §8：核对当次授权私有网络、网卡编号、IP/prefix、账号和固定 ZIP，Ubuntu observer、Win11 subject；预计7–9分钟（未实测）。两端日志 exit=0 和七步状态完整通过后另行归档，后续普通账户、真实断链及飞秋兼容仍单独列项。不得提交原始网络映射/正文/秘密。

### 01B4 实际验收及产品回归修正（2026-12-25）

- PR #94 已合并；Desktop [PR CI #13](https://github.com/valuetodays/lanlink/actions/runs/51715900084) 两平台各 20/20，真实进程 Windows 9.813s、Ubuntu 10.776s。产品 [PR CI #286](https://github.com/valuetodays/lanlink/actions/runs/51715900061) attempt 1 Ubuntu 既有并发启动失误（exit 4），同 SHA attempt 2 两平台通过；[Issue #95](https://github.com/valuetodays/lanlink/issues/95) 仍跟踪，不宣称重跑已修复。Main `5aea6a4bf0ff6c8faf9aa0e9961fdfd93f881261`，[Desktop #14](https://github.com/valuetodays/lanlink/actions/runs/51718946727) / [产品 #287](https://github.com/valuetodays/lanlink/actions/runs/51718946747) 双平台 success。
- 优先独立小 PR 处理 Issue #95 Linux IPC 端点原子发布与并发启动回归（docs/19），双平台门禁后再推进 01B5 设备详情弹框；不扩展 LAN、不改变 #249，实机验收仍延期。

### Issue #95 实际验收及 01B5（2026-12-25）

- PR #96 精确 head `6834161279ef3baaaf840d57aa0e9c4e5a3f794a`，[产品 #289](https://github.com/valuetodays/lanlink/actions/runs/51719681429)、[Desktop #16](https://github.com/valuetodays/lanlink/actions/runs/51719681428) success；main `12414eb499667307c74093683c75c48f94263d6b`，[产品 #290](https://github.com/valuetodays/lanlink/actions/runs/51722503814)、[Desktop #17](https://github.com/valuetodays/lanlink/actions/runs/51722503786) 双平台 success。四项 Linux native regression 与下载版/构建版各10轮并发启停通过，Windows 各1轮通过、Desktop 各20/20，Issue #95 关闭。详见 docs/19。原偶发根因无法事后唯一确定；原子发布修正已验证。
- 01B5（B06）：点击设备列表行打开单一只读详情弹框，展示可逆转义名称/主机、IPv4/端口、接口范围、观测状态、最近 packet number、session elapsed 毫秒值及原始 discovery options（不解释未知标志、不冒充墙钟/在线时长或认证身份）。长字段可滚动，窗口关闭清除选中键。仅保留一份完整 PeerKey（scope/endpoint/raw name/raw host），行响应 ID 按该键构建，查找已接受的完整有序快照而非搜索/排序索引；过滤不改变选中对象。普通刷新时保留键但隐藏旧字段，新快照只在精确键仍存在时展示最新状态；缺失/disabled/失败、worker 终止、断开与重连 epoch 清除选中键，不自动重开。无新查询、网络报文、依赖、日志或持久化，不改变 Daemon/IPC、候选 #249 或权限边界。
- 新增6项 Desktop 单测：排序/过滤/重新索引、同端点不同完整键、刷新隐藏旧数据及失败、missing/disabled/断连/在途旧结果、字段转义与时间语义、合成非空详情 headless 绘制。预计累计26项，保留原真实本机 status/users/watch/live 和 Linux native smoke；合成非空 UI 不等同真实 LAN 或 Windows 实际窗口操作，仍待家庭实机。

### 01B5 实际验收及 01B6（2026-12-25）

[PR #97](https://github.com/valuetodays/lanlink/pull/97) 精确 head `6cb56ea9497066deedc6af975730b3a313cfe2b5`，[Desktop #19](https://github.com/valuetodays/lanlink/actions/runs/51727557619)、[产品 #292](https://github.com/valuetodays/lanlink/actions/runs/51727557595) 双平台 success，各26/26；Desktop #18 初次 Clippy fixture 初始化失败，修正后通过（未跳过门禁）。实际 Release IPC Windows 9.719s、Ubuntu 9.762s。squash main `5683dedd2c97b21958b8189b62b0e06f7dcae69c`，[Main Desktop #20](https://github.com/valuetodays/lanlink/actions/runs/51728172455)、[Main 产品 #293](https://github.com/valuetodays/lanlink/actions/runs/51728172453) 双平台 success，各26/26，真实进程 Windows 9.797s、Ubuntu 10.365s exit=0，Linux native smoke 通过。

01B6：在设备列表行提供右键菜单（Device details / Copy IP address / Copy endpoint），保留单击详情。动作仅来自当前快照中精确 PeerKey 与 egui popup ID 对应的可见行；刷新开始/结束、快照失效、断开、连接 epoch、查询控件变化或行不再绘制均关闭旧菜单，禁止旧索引或同端点不同键误操作。仅用户明确点击复制时向 egui 发送纯数值 IP 或 IP:port 的剪贴板命令，不复制名称、主机、日志或任何正文；不自动读取剪贴板，不增加网络通信、IPC、依赖、日志或持久化。未实现的聊天/发送动作不提供占位按钮。

新增4项 Desktop 测试：完整键与 popup ID、刷新/替换/断连失效、显式复制命令内容与详情选择、合成右键交互及失效后不重开。预计累计30项。继续保留真实本机 Release IPC、Linux native smoke 和产品 CI。测试仅核验 headless egui 输出命令，不声称已验证真实 OS 剪贴板、Windows 实际窗口或真实 LAN；Rust 编译与门禁待 CI。固定候选 #249 和 P02 实机延期范围不变。

### 01B6 实际验收及 01B7（2026-12-25）

[PR #98](https://github.com/valuetodays/lanlink/pull/98) 精确 head `626978945ac50155813c532616321ccb5dd27c47`，[Desktop #21](https://github.com/valuetodays/lanlink/actions/runs/51728786253)、[产品 #294](https://github.com/valuetodays/lanlink/actions/runs/51728786306) 双平台 success；Desktop 各30/30，真实进程 Windows 9.750s、Ubuntu 9.715s exit=0。squash main `2e99b376a4c4fd80b2603c9912f9351c5e27b825`，[Main Desktop #22](https://github.com/valuetodays/lanlink/actions/runs/51729271528)、[Main 产品 #295](https://github.com/valuetodays/lanlink/actions/runs/51729271370) 双平台 success、各30/30，实际进程 Windows 9.781s、Ubuntu 10.615s exit=0；Linux native smoke 通过。实际系统剪贴板和物理窗口仍待实机。

01B7 (B07, C01 最小会话容器)：单击仍进入详情（等待 egui 双击判定窗口），同一完整 PeerKey 的双击打开单一独立 egui 会话窗口，右键 Open conversation 也可进入。会话窗口仅展示当前观察的名称、端点、接口、状态和明确的“Messaging is not available in this build.”；没有消息、输入框或发送占位操作。复用完整快照匹配，刷新中隐藏旧字段，精确键消失/disabled/失败、连接失效或关闭清除会话。待判定单击在刷新、断连、排序/筛选变化、行移出绘制范围时取消；双击不触发详情，不把不同键的两次点击当作同一设备。只保留一个会话，后续 C08 再独立推进多窗。无新 IPC、网络、依赖、日志或持久化；B07/C01 仅窗口骨架，非真实消息功能。

新增5项 Desktop 单测：单击/双击/不同完整键及取消、实际 egui 合成双击事件、会话动作选择且无复制命令、快照替换及失联、会话窗口 headless 绘制与刷新/disabled；预计累计35项。保留原产品和 Desktop 双平台 CI 及实际本机 Release IPC 门禁。Rust 本地工具链不可用，尚未编译/执行新增测试；物理双击/剪贴板/实际 LAN 待家庭实机。固定 #249 不变。

### 01B7 实际验收及 02A（2026-12-25）

[PR #99](https://github.com/valuetodays/lanlink/pull/99) 精确 head `3212719360ec9bf62d22ebe58750c7ce965211d7`，[Desktop #24](https://github.com/valuetodays/lanlink/actions/runs/51730730891)、[产品 #297](https://github.com/valuetodays/lanlink/actions/runs/51730730898) 双平台 success，各35/35；Desktop #23 初次在 Rustfmt 一处换行检查失败，已修正并完整重跑。实际进程 Windows 9.734s、Ubuntu 9.594s exit=0。squash main `de889148d3e4edbd96c0e4cc7c0cddeb0d898c9c`，[Main Desktop #25](https://github.com/valuetodays/lanlink/actions/runs/51731719604)、[Main 产品 #298](https://github.com/valuetodays/lanlink/actions/runs/51731719933) 双平台 success，各35/35，实际进程 Windows 9.797s、Ubuntu 10.525s exit=0，Linux native smoke 通过。实际桌面单击/双击、剪贴板、真实 LAN 仍待实机。

02A（D01/D02 最小状态弹框）：主界面 Status details 按钮由用户主动触发单个 egui Modal。复用真实 StatusPanel.Reading，不发起额外 IPC/网络查询；按实际 Status 与日志失败分类 Information（未检查、检查中、最近查询成功）、Warning（Daemon 未运行或日志不可用）、Error（权限、超时、协议等错误），日志异常不覆盖真实状态或降低错误级别。内容为固定文本和下一步操作提示，不显示秘密、路径、设备/消息正文。不自动启动或停止 Daemon，不修改权限，不自动在后台失败/重连时弹出。弹框随最新读取结果更新，OK/Escape/点击背景关闭，既有状态查询与订阅继续后台轮询。无新依赖、日志或持久化，确认/退出、Toast 留后续独立批次。

新增3项 Desktop 测试：状态分级、日志失败叠加不掩盖错误、headless modal 显示及 Esc 关闭/后台失败不重开。预计累计38项。当前新增代码未执行，待精确 head 双平台 CI；CI headless 不等于实际桌面验证。保留固定 #249 与 P02 实机延期范围。

### 02A 实际验收及 02B（2026-12-25）

[PR #100](https://github.com/valuetodays/lanlink/pull/100) 精确 head `e8920f91dd7bada8305b4308914704681e9540ec`，[Desktop #26](https://github.com/valuetodays/lanlink/actions/runs/51732381297)、[产品 #299](https://github.com/valuetodays/lanlink/actions/runs/51732381312) 双平台 success，各38/38；实际进程 Windows 9.734s、Ubuntu 12.679s exit=0。squash main `5223fd60c425b81dad8fe38add8cebda34413802`，[Main Desktop #27](https://github.com/valuetodays/lanlink/actions/runs/51733073034)、[Main 产品 #300](https://github.com/valuetodays/lanlink/actions/runs/51733073030) 双平台 success、各38/38，真实进程 Windows 9.781s、Ubuntu 11.765s exit=0；Linux native smoke 通过。实际弹框、系统剪贴板和 LAN 仍待实机。

02B（D03/D09 退出确认）：拦截正常 Desktop 根 viewport close_requested，在未确认时发 CancelClose，单一 Modal 显示退出 Desktop 不会停止本机 Daemon。状态 Idle / Pending / Approved，重复关闭请求合并；Cancel / Escape / 点击背景均取消，只有明确 Exit Desktop 确认才将状态置 Approved 并发送一次 Close。退出确认优先于状态对话框与设备 popup，不修改 IPC、权限、网络、配置、日志和 Daemon 生命周期。保留原后台轮询；显式 --window-smoke 无人工参与，沿同一状态机自动确认，仅用于本机 CI 原生窗口和独立 Daemon 回归（不声称验证真实人工 X/Alt+F4）。下一步 02C Toast 独立实现。

新增3项 Desktop 单测：合成根 viewport Close 请求拦截/合并与取消再请求，只有 Pending 明确确认后发 Close 且只发一次，headless Modal Escape 取消不退出。预计累计41项；待双平台 fmt/Clippy/test/Release 及实际本机 IPC 和 Linux native smoke。未验证物理桌面、系统强制结束等场景；固定 #249 与实机延期边界不变。

### 02B 实际验收及 02C（2026-12-25）

[PR #101](https://github.com/valuetodays/lanlink/pull/101) 精确 head `c2ec1c8fca29862bfd82625f4958dcaa559ac082`，[Desktop #28](https://github.com/valuetodays/lanlink/actions/runs/51739724256)、[产品 #301](https://github.com/valuetodays/lanlink/actions/runs/51739724309) 双平台 success、各41/41；实际进程 Windows 9.797s、Ubuntu 10.327s exit=0。squash main `cd584732d451f749f8984e2ae2d13c65740b0152`，[Main Desktop #29](https://github.com/valuetodays/lanlink/actions/runs/51745355372)、[Main 产品 #302](https://github.com/valuetodays/lanlink/actions/runs/51745355319) 双平台 success、各41/41，实际进程 Windows 9.781s、Ubuntu 9.654s exit=0，Linux native smoke 通过。真实 X/Alt+F4、退出确认、系统剪贴板及 LAN 仍待实机。

02C（D04，D08 局部）：新增单槽 Toast，固定 3 秒单调时钟到期，后到不同事件替换旧事件、相同活跃事件不延长、不排队、不持久化。仅显式 IP/endpoint 复制动作发送 egui CopyText 后显示 copy requested（没有 OS 剪贴板成功确认，不声称已复制），实际设备更新订阅由非 Connected→Connected 及 Connected→非 Connected 时分别显示连接/断开提示；失败重试、同态事件不反复提示，真实状态仍以现有持续标签为准。右下固定非交互 Area，不接收点击；状态/退出弹框或 popup 打开时不绘制，时间仍流逝。提示不含实际地址、名称、路径或正文，无新增 IPC/网络/日志/依赖；不影响 Daemon 生命周期。

新增5项 Desktop 单测：重复通知不延时及到期边界、新事件替换不排队、headless 绘制/到期、仅显式复制动作触发对应反馈、订阅连接变化映射。预计累计46项。新增测试未执行，待精确 head 双平台完整门禁；真实剪贴板、Toast/窗口体验及真实 LAN 未验收，固定 #249 不变。

## 6. Desktop 63 项实现核对（2026-12-30）

以 57d2dc92 的 §2 为索引，逐行保留编号、名称和优先级。44 项已接入当前范围，6 项部分覆盖，13 项待做。此处统计代码入口和自动化范围，不能作为实机通过率。部分项有具体实现或平台缺口。待做项中 11 项属于图片和文件，另两项为 E11、F13，均不在本批启动。C01 按独立系统窗口的较严口径列为部分，现有 egui 浮窗满足单会话操作，不据此决定增加原生多窗。

下表源码相对 apps/desktop/src，编号指 docs 对应文档。核查入口含 [会话与回归](27-desktop-06a-conversation.md)、[托盘与窗口](28-desktop-02d-window.md)、[偏好](29-desktop-04a-preferences.md)、[设置](30-desktop-04b-settings.md)、[文本综合验收](31-phase-03-integrated-acceptance.md) 和 [Desktop CI](../.github/workflows/desktop.yml)。所有文本正例均受授权和平台限制。Windows 私网、真实双机、第三方兼容和桌面体验继续暂缓。

| ID | 功能 | 优先级 | 基线 | 实现与边界 |
| --- | --- | --- | --- | --- |
| A01 | 跨平台 GUI 框架选型与原型 | P0 | 已接入 | 框架原型与真实窗口，main.rs，§0 |
| A02 | 主窗口、最小化、关闭、调整大小 | P0 | 已接入 | 主窗与退出、最小化，shell.rs，实机待验 |
| A03 | 系统托盘 | P0 | 已接入 | 托盘与不可用回退，shell/tray，真实 Shell 待验 |
| A04 | 托盘菜单 | P0 | 已接入 | 显示、最小化、退出，私有 D-Bus 有证据 |
| A05 | GUI 与 Daemon IPC 通信 | P0 | 已接入 | 只读状态、订阅、收发均走 IPC，status.rs、watch.rs、inbox |
| A06 | 窗口位置和大小记忆 | P1 | 已接入 | 正常尺寸与可用位置，shell/geometry，多屏待验 |
| A07 | GUI 单实例运行 | P1 | 已接入 | 同账户互斥和唤回，shell/instance，真实激活待验 |
| A08 | 高 DPI 及多分辨率适配 | P1 | 部分 | 逻辑尺寸与合成缩放已有，多屏和真实 DPI 未确认 |
| B01 | 设备列表展示 | P0 | 已接入 | 完整快照虚拟列表，devices.rs |
| B02 | 在线、离线、失联状态展示 | P0 | 已接入 | Online、Stale、Offline，真实断链待验 |
| B03 | 设备列表实时更新 | P0 | 已接入 | watch 合并变化后重查，live_devices.rs |
| B04 | 搜索与过滤 | P1 | 已接入 | 名称、主机、端点及状态，刷新中可编辑，方向键显式选择，见 27 §21 和本文 §20～21 |
| B05 | 排序 | P1 | 已接入 | 状态、名称、数值端点，device_list.rs |
| B06 | 设备详情弹框 | P1 | 已接入 | 按完整设备键展示只读详情，支持打开会话与复制地址，§4、§16～19 |
| B07 | 双击设备打开聊天窗口 | P0 | 已接入 | 双击打开单会话，devices.rs |
| B08 | 设备右键菜单 | P1 | 已接入 | 会话、详情和复制地址，系统剪贴板待验 |
| C01 | 独立聊天窗口 | P0 | 部分 | 独立 egui 浮窗，非独立系统窗口，27 §1 |
| C02 | 消息气泡 | P0 | 已接入 | 收发气泡，inbox/history.rs |
| C03 | 文本输入区域 | P0 | 已接入 | 有限草稿及切换保护，draft.rs，27 §16～19 |
| C04 | Enter 发送、Shift+Enter 换行（不得截断 IME composition） | P0 | 已接入 | 输入法合成保护和组合键，真实中文输入法待验 |
| C05 | 消息时间展示 | P0 | 已接入 | 时间及 UTC 回退，inbox/history.rs |
| C06 | 发送中、已确认、失败状态 | P0 | 已接入 | 按编号关联状态，ACK 不代表已读，inbox/outbox.rs |
| C07 | 失败消息重新发送（明确未确认与重复风险） | P1 | 已接入 | Retry 暂存并单独确认，27 §24～25 |
| C08 | 多聊天窗口管理 | P1 | 部分 | 多草稿单窗口切换已实现，多窗并排暂缓 |
| C09 | 消息复制、选择 | P1 | 已接入 | 选择和复制请求，真实剪贴板待验 |
| C10 | 图片消息展示 | P1 | 待做 | 图片阶段 |
| C11 | 文件消息卡片 | P1 | 待做 | 文件阶段 |
| C12 | 文件传输进度展示 | P1 | 待做 | 文件阶段 |
| C13 | 未读消息数量 | P1 | 已接入 | 按完整键统计保留收件，27 §22～23 |
| D01 | 信息提示弹框 | P0 | 已接入 | 状态详情，dialogs.rs |
| D02 | 警告、错误弹框 | P0 | 已接入 | 状态警告与错误引导，dialogs.rs |
| D03 | 确认、取消弹框 | P0 | 已接入 | 退出确认与取消，dialogs.rs |
| D04 | Toast 轻量提示 | P0 | 已接入 | 单条限时提示，toast.rs |
| D05 | 新消息桌面通知 | P1 | 部分 | 应用内提醒与窗口关注请求，未接原生通知中心 |
| D06 | 文件接收确认弹框 | P1 | 待做 | 文件阶段 |
| D07 | 文件传输失败提示 | P1 | 待做 | 文件阶段 |
| D08 | Daemon 连接中断与恢复提示 | P1 | 部分 | 已有断开与重连提示，旧状态读数仍可能误导，见下文 |
| D09 | 退出程序确认弹框 | P1 | 已接入 | 取消、最小化、退出桌面，守护进程独立 |
| E01 | 设置窗口与分类导航 | P0 | 已接入 | 分类和跨页草稿，preferences/editor.rs |
| E02 | 用户昵称配置 | P0 | 已接入 | 本机昵称，不改网络身份 |
| E03 | 设备显示名称配置 | P0 | 已接入 | 本机设备别名，不改线上 HOST |
| E04 | 网卡选择与发现授权界面 | P0 | 部分 | 显式网卡复核与发现启动，Windows 正例待验，不授权文本 |
| E05 | 配置保存及读取 | P0 | 已接入 | 文件校验、原子保存、恢复，30 §9～10 |
| E06 | 浅色、深色、跟随系统主题 | P1 | 已接入 | 三种主题，preferences/model.rs |
| E07 | 字体大小 | P1 | 已接入 | 默认或 12～24 逻辑点，字体实机待验 |
| E08 | 消息通知开关 | P1 | 已接入 | 默认关闭、显式保存，preferences.rs |
| E09 | 默认文件接收目录 | P1 | 待做 | 文件阶段 |
| E10 | 日志级别及日志目录 | P1 | 已接入 | 级别与目录、环境覆盖，preferences/logging.rs |
| E11 | 开机自动启动（显式 opt-in） | P2 | 待做 | 尚未接入 |
| E12 | 关于页面、版本及构建信息 | P1 | 已接入 | 关于和离线构建信息，about.rs |
| F01 | 文本消息编解码 | P03 | 已接入 | 文本编解码，26、31，飞秋待验 |
| F02 | 消息 ID 及状态机 | P03 | 已接入 | 会话编号和状态机，26、31 |
| F03 | ACK 确认机制 | P03 | 已接入 | ACK 匹配与隔离对端，31 |
| F04 | 消息去重、重试、超时 | P03 | 已接入 | 去重、超时和有界重试，26、37 |
| F05 | CLI /sendtext 命令 | P03 | 已接入 | CLI sendtext 与显式订阅，README、31 |
| F06 | 图片格式和大小校验 | P04 | 待做 | 图片阶段 |
| F07 | 文件元数据模型 | P05 | 待做 | 文件阶段 |
| F08 | 文件完整性 SHA256 校验 | P05 | 待做 | 文件阶段 |
| F09 | 文件传输进度计算 | P05 | 待做 | 文件阶段 |
| F10 | 文件路径安全校验 | P05 | 待做 | 文件阶段 |
| F11 | 本地配置管理模块 | 通用 | 已接入 | 偏好模型与存储，29、30 |
| F12 | 自动化 UI 测试基础设施 | P06 | 已接入 | egui、进程、Xvfb 和隔离专项，desktop.yml |
| F13 | Prometheus 指标（默认关闭） | P07 | 待做 | 监控阶段，CI 测量不等同产品指标 |

## 7. D08 连接变化后的状态读数（实施前）

主窗和 Status details 读取独立 status 查询结果。设备更新订阅恢复后，原先的 NotRunning 仍可能引导用户再次启动 Daemon。断开时也可能保留旧 Running，在途回复可能重新填回旧状态。

1. 保留启动查询和显式 Refresh status。由 live_devices.rs 向 main.rs 报告连接边界，区分初次建立、掉线、恢复、两帧间重连和普通设备事件。不能从订阅成功推断 status 成功，也不能从断流推断进程退出。
2. status.rs 标记旧读数失效。旧请求占用唯一槽至结束，丢弃其状态但保留日志错误。主窗和 dialogs.rs 统一提示重新检查，只有新查询产生新读数。不增定时查询，保持协议和权限边界。
3. 用可控通道覆盖迟到回复、发送端消失、重连合并、手动刷新与详情引导。再核查 PR 和独立 Main 双平台产品及 Desktop 作业，复用现有进程重连与安全拒绝。固定候选与阶段状态不变。

## 8. D08 自动化证据与清单变化

[PR #257](https://github.com/valuetodays/lanlink/pull/257) 先记录核对表和设计 71d399ec，再实施 78e54d69。PR 合成 f0496f19 的[产品 #687](https://github.com/valuetodays/lanlink/actions/runs/52707337323) 和 [Desktop #312](https://github.com/valuetodays/lanlink/actions/runs/52707337291) 通过。独立 Main `3d8038e0898bad7f8dbf596767c6d85bfeabf524` 的[产品 #688](https://github.com/valuetodays/lanlink/actions/runs/52709832601) 和 [Desktop #313](https://github.com/valuetodays/lanlink/actions/runs/52709832571) 八个作业全部通过。

- 两轮 Desktop 常规测试均为 [Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52709832571/job/163129061906) 150 项通过、[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52709832571/job/163129061796) 154 项通过，Ubuntu 常规运行另忽略 8 项。四项新增测试覆盖订阅连接边界、迟到状态与日志错误、查询通道异常结束、状态详情引导。首次建立和普通设备事件不触发失效。掉线、恢复或两帧间重连后，请待原查询结束再点 Refresh status。
- 实际进程回归在两平台强退测试自有 Daemon 后重新连接，重启前后 CLI 文本请求均拒绝。[Ubuntu 06G](https://github.com/valuetodays/lanlink/actions/runs/52709832571/job/163129061451) 继续通过。迟到结果和弹框文案分别由通道与模型测试验证，未做物理断链或真实窗口观察。

§6 保留修复前统计。D08 从部分转为已接入，更新后 45 项已接入、5 项部分覆盖、13 项待做。A08、E04 仍需实机证据，C01、C08、D05 保留当前单会话浮窗、多草稿和窗口关注机制。系统多窗、原生通知中心及后续阶段均未在本批实施。P02 #249 与 P03 #535/#224 保持原样，两阶段仍开放。

## 9. Desktop 06K 会话切换补充

[06K 设计和自动化证据](27-desktop-06a-conversation.md#28-desktop-06k-单窗口会话列表实施前) 见 §28～29。当前单个 egui 聊天浮窗支持从左栏直接切换已观察的会话，窄窗改为上下布局。C01 与 C08 的独立系统窗口和多窗并排仍未实施，§8 统计不变。

## 10. Desktop 06O 设备变化与会话操作

[06O 设计与证据](27-desktop-06a-conversation.md#37-desktop-06o-双平台复现与恢复验证) 见 §36～37。B02～B05、B07～B08、C03～C04、C07、C13 和 D08 的交叉回归已补充。刷新排队时旧行立即隐藏，失联和退出分别提示。同键恢复只沿用仍有效的编辑状态，重新上线不能恢复授权。其他设备即使占用相同端点也不会取得原草稿和未读。未扩展原生窗口、系统通知或授权入口。§8 统计仍为 45 项已接入、5 项部分覆盖、13 项待做。

下一项建议核查设备筛选后的找回操作。当前 Clear 只清搜索词，状态筛选仍可隐藏带草稿或未读的设备。优先验证从无匹配结果恢复到全部设备时能否保留排序、会话和草稿，不自动取消用户的筛选，也不把刷新中或资源拒绝当作零匹配。后续实现与验证见 §11～12。

## 11. Desktop 01B4b 找回被筛选的设备（2026-12-31，实施前）

基线 4d1d5ff0。现有 Clear 只清搜索框，切换状态筛选也不会清搜索。两者独立有用，但只看到部分设备或没有匹配时，用户无法直接判断遗漏了多少未读消息和草稿。补充一个主动找回入口，保留两项单独操作。范围限 B04/B05 与现有会话联动。

1. 仅在完整设备快照中显示行数小于总行数时，在数量旁提供 Show all。点击后清搜索、将状态设为 All states，同帧按原排序重建本地索引，取消待决点击并关闭旧行菜单。保留精确键绑定的详情、会话、普通和重发草稿。不会代替用户打开聊天、切换收件人、清未读、发送、重新查询或授权。点击 Clear 仍只清搜索词。
2. 当隐藏设备有未读或草稿时，同时显示被筛掉的本地未读消息条数与非空草稿份数。复用 device_list.rs 的匹配逻辑和 devices/conversations.rs 中按完整键去重及快照确认的会话来源。只核对有界会话，不逐帧重建全表，不计同端点异键、缺失键或仅滚出可视区域的行。无正文预览、不增加持久化或日志。
3. devices.rs 中保留完整快照无观测、无匹配、Checking、RESOURCE_LIMIT、发现关闭和其他错误的区分。无有效快照不提供找回按钮或隐藏计数，不展示旧行。沿用 [01B4a、06F/G、06O](27-desktop-06a-conversation.md) 的搜索编辑、草稿暂存、手动恢复和排队失效规则。
4. 用合成设备快照和 egui 指针按下、释放验证零匹配、部分匹配、Clear 区别、数值排序、完整键隔离、刷新或拒绝打断点击及恢复。再核对双平台 PR 和独立 main 产品、Desktop 作业以及 Linux 06G。只增加本地操作，保留两组固定候选、实机待验项及阶段状态。

## 12. Desktop 01B4b 自动化证据

[PR #269](https://github.com/valuetodays/lanlink/pull/269) 按顺序提交设计 29f01488、实现与用户说明 608a8d71、四项测试 2740631f。原 Clear 行为保留，本批是增加操作入口，没有把缺少新按钮记作既有功能失败。PR 合成 83f2ea4c 与独立 main `7cb2dd17a1d239ea5bd8e951673dde47ce140f9e` 各八个作业通过。两轮均执行格式、严格 Clippy 和 `cargo test --manifest-path apps/desktop/Cargo.toml --locked`。

| 运行 | 产品 | Desktop | Windows 2022 常规 | Ubuntu 22.04 常规 | Linux 竞争 |
| --- | --- | --- | --- | --- | --- |
| PR | [#715](https://github.com/valuetodays/lanlink/actions/runs/52907139019) | [#328](https://github.com/valuetodays/lanlink/actions/runs/52907139036) | [170 通过](https://github.com/valuetodays/lanlink/actions/runs/52907139036/job/163795542213) | [174 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52907139036/job/163795542187) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52907139036/job/163795542157) |
| Main | [#716](https://github.com/valuetodays/lanlink/actions/runs/52909141527) | [#329](https://github.com/valuetodays/lanlink/actions/runs/52909141489) | [170 通过](https://github.com/valuetodays/lanlink/actions/runs/52909141489/job/163802092554) | [174 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52909141489/job/163802092639) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52909141489/job/163802092742) |

- [新增 egui 测试](../apps/desktop/src/devices/tests/filters.rs) 用完整合成快照和指针事件操作设备面板。零匹配时点 Clear，两台设备中只显示符合 Online 条件的一台，再点 Show all，恢复 2/2 并保留数值端点排序，按钮消失。另一用例在零匹配时直接点击数量栏按钮，保留详情、会话、两份重发稿和一条未读，取消菜单和待决点击。该用例单独绘制数量栏，避免测试浮窗挡住按钮。
- 同端点不同主机的两个键中，隐藏键有两条未读、一份草稿。可见键的未读和草稿、快照中不存在的另一接口键的未读均未计入隐藏数量。找回后不自动开窗，三个设备键的未读数各自保持不变。按钮按下后开始刷新再释放，状态筛选保持不变。资源拒绝、发现关闭、查询拒绝与空快照均无按钮或零匹配误报，后续完整快照继续套用原条件。
- 两轮均通过 01B4a 连续搜索、06O 排队保护、双平台 IPC 稳定性及自有 Daemon 强退重连。Ubuntu 06C 手动重发与独立 ACK、GUI 和 CLI 共享会话、E4e 旧 ACK 和重启均通过。06G 两轮均为 `busy=2 restored=2 enter=2 cli=1`。隔离专项沿用原操作，未在真实私网点击 Show all。
- §8 的 45/5/13 统计不变。未修改授权、消息与草稿生命周期、日志、网络调度或候选。P02 #249、P03 #535/#224 保留，实机继续暂缓，两阶段保持开放。

后续建议核查 D05 与 E08 的联动。main.rs 在编辑设置时仍轮询收件，但跳过设备面板绘制。当前窗口关注命令随设备面板绘制发出。先验证设置窗口打开、失焦收件、重新聚焦、取消或保存设置时的请求与复位顺序，再判断是否需要调整。尚未复现漏提醒，未接入系统通知中心。

## 13. Desktop 06P 设置与提醒联动

§12 的待核查项已复现并修复，见 [06P 设计与双平台证据](27-desktop-06a-conversation.md#39-desktop-06p-双平台复现与自动化证据)。编辑设置期间，后台新收件依当前运行开关请求窗口关注。重新聚焦时复位，不清未读，关闭设置不重放。未接入系统通知中心，D05 仍部分覆盖，E08 与 §8 统计不变。

下一步建议核查退出确认框与聊天窗口的交互。主窗在退出确认期间禁用中央面板，聊天浮窗由独立 egui Window 绘制。建议先验证确认框打开当帧和持续显示期间，后台聊天是否误清未读或处理 Enter，再检查取消退出和最小化后的恢复。仅记录待验证场景，尚未认定缺陷。

## 14. Desktop 06Q 退出确认与最小化

[PR #273](https://github.com/valuetodays/lanlink/pull/273) 解决了 §13 提出的退出确认遮挡期间清未读、关闭当帧 Enter 被后台编辑器处理，以及最小化与焦点标志不同步时清未读的问题。见 [06Q 设计与双平台复现](27-desktop-06a-conversation.md#41-desktop-06q-退出确认与最小化复现及自动化证据)。取消退出后保留有效草稿，需重新聚焦编辑器。重发仍须手动确认，订阅结束仍清稿。未接入系统通知中心，§8 统计不变。

下一步建议核查 Status details。main.rs 中状态弹框与退出确认都在工作区之后绘制，状态弹框有独立的打开与关闭路径。验证打开当帧、持续遮挡及点击 OK 或按 Escape 后的未读、键盘和恢复行为。当前仅列为待验证场景。

## 15. Desktop 06R 状态详情与聊天交互

[PR #275](https://github.com/valuetodays/lanlink/pull/275) 已解决 §14 提出的状态详情遮挡问题。打开当帧至关闭当帧暂停后台聊天交互，保护未读与草稿。点击 OK、按 Escape、点击背景和退出确认接管均有自动化覆盖。见 [06R 复现与恢复记录](27-desktop-06a-conversation.md#43-desktop-06r-状态详情双平台复现与恢复证据)。§8 统计仍为 45 项已接入、5 项部分覆盖、13 项待做。

后续建议回到 B06～B08 日常操作。当前单击设备可查看只读详情，打开聊天需回到列表双击或使用右键菜单。可评估在详情中直接提供 Open conversation，复用现有会话切换与完整设备键校验。重点验证刷新中、按下与释放之间换键以及已有草稿和未读时的行为。本批未实施该入口。

## 16. Desktop 01B5b 从设备详情打开会话设计

基线 `da8d35e3ef2c2abc9172d556e2df64ebb9fa22bc`。§15 核查显示，B06 详情只能查看观测字段，B07 双击和 B08 右键菜单已能打开会话。本批增加详情中的本地导航入口。既有详情缺少此入口属于功能缺口，未认定原有双击或右键路径存在缺陷。

### 16.1 交互和边界

- 在 Device details 的身份警告之后、可滚动字段之外提供 Open conversation。仅当 selected_row 从当前已接受的完整快照精确解析选中设备时显示。按完整 PeerKey 构建控件 ID，覆盖接口范围、IPv4 与端口、原始名称和主机字节。搜索或排序变化不重定向，按下后改选另一键不能把释放动作交给新设备。
- 刷新排队及查询中只显示原刷新提示。释放时没有有效行则不打开。新快照重新确认同键后可以主动打开，缺失、发现关闭、失败和断开沿用原失效规则。禁止从旧快照、过滤后索引或相同端点推断目标。
- 有效点击关闭详情，取消待决单击及设备菜单，沿用唯一聊天浮窗、最近会话和按完整键绑定的草稿。重复打开同一设备不新建会话。导航本身不清未读，后续仍由聊天的可见性、焦点和阅读位置门禁决定。保留重发确认及既有清稿条件。
- 与双击及右键一致，Online、Stale、Offline 均可进入会话。后两种仍暂停发送。打开不授予权限、不启动订阅、不触发请求、复制、自动发送或重发。保留 06Q、06R 交互保护，不变更 IPC、Daemon、调度、日志和候选。

### 16.2 实施与验证顺序

1. 在 apps/desktop/src/devices/tests/details_chat.rs 先写实际 egui 按下与释放的测试，验证入口缺失及正常打开，覆盖切换键、同端点替换、刷新、筛选、草稿和未读边界。复用既有完整快照和合成收件，不向真实网络发送。
2. 在 devices.rs 增加入口，复用 selected_row、draw_conversation 与 Draft.bind。检查三种观测状态及失效分支，验证已有会话和被暂存的重发稿，保留原双击和菜单测试。
3. 产品及 Desktop 双平台 PR 门禁全绿后合并，独立核对 main 两套工作流和实际日志。证据写入本文件。自动化不替代真实桌面、输入法和跨设备实机，§8 的统计口径不变。

## 17. Desktop 01B5b 自动化证据

[PR #277](https://github.com/valuetodays/lanlink/pull/277) 按[设计](https://github.com/valuetodays/lanlink/commit/b3730f79cb0bbd7e6a8567d11155352a995602b4) 为详情增加 Open conversation。[产品改动](https://github.com/valuetodays/lanlink/commit/9dc1960df2decd5861064e74b5d54e2eb292d153) 仅在 devices.rs 的 draw_details 中从当前完整快照解析行，用完整键构建按钮 ID。有效点击撤销待决行操作和菜单，将选中键转给唯一会话，随后由既有绘制路径绑定草稿并检查未读。未新增设备查询、订阅或发送操作。

### 17.1 实施前与门禁记录

- [Desktop #339](https://github.com/valuetodays/lanlink/actions/runs/52975658618) 的状态断言与 [#340](https://github.com/valuetodays/lanlink/actions/runs/52976741477) 新增的粘贴输入调用需要按 rustfmt 换行。两轮均在格式检查停止，未作为功能复现证据。
- [测试提交](https://github.com/valuetodays/lanlink/commit/75302195d1c349a70a9acb87c6e07b93a1743982) 的 PR 合成 `d9313d1bfa540a5c5359199e5c95d97c4f94c7d0` 通过[产品 #736](https://github.com/valuetodays/lanlink/actions/runs/52976856321)。[Desktop #341 Windows](https://github.com/valuetodays/lanlink/actions/runs/52976856230/job/164026131655) 与 [Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52976856230/job/164026131625) 原有 190 和 194 项常规测试均通过。新增六项中一项检查按钮可见性失败，五项找不到按钮。六项均指向同一个未实现入口。以上版本均未单独合并。
- 产品实现未修改[六项测试](../apps/desktop/src/devices/tests/details_chat.rs)。PR 合成 `735cf8d831119ab64a69d63fdebec9859404feed` 与独立 main `6c6554e2a516b94a8d32ee47e14fe7aa337ed538` 分别运行格式检查、严格 Clippy、`cargo test --manifest-path apps/desktop/Cargo.toml --locked`、实际进程与隔离专项。

| 运行 | 产品 | Desktop | Windows 2022 常规 | Ubuntu 22.04 常规 | Linux 竞争 |
| --- | --- | --- | --- | --- | --- |
| PR | [#737](https://github.com/valuetodays/lanlink/actions/runs/52977234710) | [#342](https://github.com/valuetodays/lanlink/actions/runs/52977234702) | [196 通过](https://github.com/valuetodays/lanlink/actions/runs/52977234702/job/164027403160) | [200 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52977234702/job/164027402781) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52977234702/job/164027402805) |
| Main | [#738](https://github.com/valuetodays/lanlink/actions/runs/52979674440) | [#343](https://github.com/valuetodays/lanlink/actions/runs/52979674553) | [196 通过](https://github.com/valuetodays/lanlink/actions/runs/52979674553/job/164035478175) | [200 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52979674553/job/164035477774) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52979674553/job/164035478258) |

### 17.2 覆盖边界

- 用 egui 实际按下和释放按钮，Online、Stale、Offline 均可打开对应会话，关闭详情，无复制命令、Enter 提交意图或设备查询。无发送工作线程，后两种状态保留等待重新发现提示。未授予通信权限。
- 按下后分别改变原始主机、名称、接口和端口，旧释放均不能改开新目标，重新点击可以打开。刷新中隐藏入口，完整快照重新确认同键且状态变为 Stale 后需重新点击。原设备被同端点另一键替换、空快照、发现关闭、权限或资源拒绝、连接失效均未误开，恢复快照不自动重开。
- 零匹配时，从详情主动打开经完整快照重新确认的设备可恢复资源拒绝后暂存的重发稿。单独绘制详情检查导航后两个键仍各有一条未读，再绘制可见会话只清当前键。已有聊天切换用例分开绘制浮窗避免互相遮挡，验证同端点不同主机的普通稿与重发稿往返切换、重复打开去重、待决点击与菜单取消。
- 两轮双平台 IPC 稳定性、自有 Daemon 强退重连均通过。Ubuntu 06C 手动重发及独立 ACK、共享会话异常退出、E4e 恢复通过，06G 均为 `busy=2 restored=2 enter=2 cli=1`。这些专项沿用原流程，未在真实私网操作新按钮。P02 #249、P03 #535/#224 不变，实机继续暂缓，两阶段仍开放。§8 统计仍为 45/5/13。

后续建议核查详情页复制地址的操作路径。当前只有设备行右键菜单提供 Copy IP address 和 Copy endpoint，可评估复用同一纯数值复制与提示逻辑，避免设备行被搜索条件隐藏后必须返回列表重新定位。本批未增加复制入口。

## 18. Desktop 01B5c 从设备详情复制地址（2027-01-01，实施前）

基线 `5b2d208dc3830ca90bc0c012fc88931d78d11792`。B06 详情可在列表被筛选后保留，B08 的复制入口却需要重新找回设备行。本批补齐这一操作路径。尚无证据表明原菜单复制有缺陷。

### 18.1 行为与数据边界

- 在 Device details 的身份警告下方、滚动字段外保留 Open conversation，增加 Copy IP address 和 Copy endpoint。按钮按可用宽度换行，长名称和主机名仍在字段区内。三种观测状态 Online、Stale、Offline 均可复制，地址只代表最近一次完整观测。沿用聊天发送限制。
- 只从 devices.rs 的 selected_row 在当前完整快照中解析目标。控件按接口范围、IPv4 与端口、原始名称及主机字节和不同动作隔离。列表搜索、筛选、排序和虚拟行复用均不得改变目标。不得缓存可稍后执行的复制内容。
- live_devices.rs 排队或启动查询时，begin_refresh 立即撤下操作。即使两次绘制之间同键恢复，也要使旧按下失效。设备消失、同端点换键、发现关闭、权限拒绝、资源拒绝、断线及重连沿用 poll / invalidate 的清理规则。恢复后需重新明确操作。退出确认、状态详情、最小化及设置期间沿用主窗交互保护。
- 复用右键 RowAction 的数值格式和 Toast。每次明确激活只发一条 egui CopyText，内容严格为 IPv4 或 IPv4:port。提示只用 IP address copy requested 或 Endpoint copy requested，不确认系统写入。无剪贴板读取、自动复制、设备名称、主机名、正文或附加字段。无效释放不发命令或新提示。
- 复制保留详情、已有会话、草稿、重发确认与未读，取消可能改选设备的待决行操作。既有可见阅读和连接失效规则不变。不改授权、订阅、网络、IPC、日志、配置、持久化与调度。

### 18.2 小批次与验收

1. 先在 devices/tests 下用合成快照和 egui 实际按下、释放、后续空帧检查命令数量、精确内容、提示、三种状态和隐藏行。以未实现时的结果校验测试。若发现现有功能缺陷，先保留双平台回归证据。
2. 在 devices.rs 接入共用动作，验证不同键各字段、相同端点、刷新排队与在途、跨刷新同键、失效与恢复。检查普通稿与重发稿、未读、窄窗换行和长名称。通过 Desktop.draw 检查退出确认及状态详情遮挡。保留 Open conversation、双击和菜单回归。
3. 按现有工作流执行格式、严格 Clippy、锁定依赖的常规测试及进程和隔离专项。PR 产品和 Desktop 双平台全绿后再合并，独立复核 main 的两套运行和测试日志，再补充本文件的 B06 与证据。§8 统计口径不变。P02 #249、P03 #535/#224 保留，两阶段仍开放。系统剪贴板、真实桌面和跨设备实机继续暂缓。

## 19. Desktop 01B5c 设备详情复制自动化证据

[PR #279](https://github.com/valuetodays/lanlink/pull/279) 先提交[设计](https://github.com/valuetodays/lanlink/commit/ee32e75d24367f54304abc6050e2ce54ab64892a)和[七项测试](https://github.com/valuetodays/lanlink/commit/83018eb2c73e244ae5e64cd39af2e629315caf6b)，再提交[实现](https://github.com/valuetodays/lanlink/commit/52ee7aa7d23675653f9b2044a1e345f983eb89bc)。设备详情和右键菜单共用复制按钮、RowAction、数值格式与 Toast。详情操作区在滚动字段之前，宽度不足时换行。刷新开始或连接失效时更新控件 ID 中的序号，避免相同完整键在释放前重新出现时接续先前的点击。序号仅用于当前进程的界面交互。

### 19.1 先测后实现

- 测试提交的 PR 合成 `995f56bf81ef0827a3e027f78fe676483c803c17` 通过[#741](https://github.com/valuetodays/lanlink/actions/runs/53080182565) 产品检查。[Desktop #344 Windows](https://github.com/valuetodays/lanlink/actions/runs/53080182543/job/164367829256) 原有 196 项通过，[Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/53080182543/job/164367829222) 原有 200 项通过，另 8 项常规忽略。两平台均只有新增 7 项失败，其中 6 项未找到按钮，窄窗用例找不到 Copy endpoint 的文字位置。此结果确认原版缺少入口，未单独合并。
- 原样复跑 [详情复制测试](../apps/desktop/src/devices/tests/details_copy.rs) 和 [主窗遮挡测试](../apps/desktop/src/devices/tests/status_details.rs)。PR 合成 `22faaf91282c2ed927d0be7ee7e9e461a6928e1f` 和独立 main `fb6f0d7ebed6d2891c52376541f1b01552da9dba` 均执行格式检查、严格 Clippy、`cargo test --manifest-path apps/desktop/Cargo.toml --locked`、实际进程及隔离专项。两轮各 8 个作业成功。

| 运行 | 产品 | Desktop | Windows 2022 | Ubuntu 22.04 | 快照专项 | 文本专项 |
| --- | --- | --- | --- | --- | --- | --- |
| PR | [#742](https://github.com/valuetodays/lanlink/actions/runs/53080631497) | [#345](https://github.com/valuetodays/lanlink/actions/runs/53080631533) | [203 通过](https://github.com/valuetodays/lanlink/actions/runs/53080631533/job/164369289196) | [207 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/53080631533/job/164369289025) | [快照与竞争](https://github.com/valuetodays/lanlink/actions/runs/53080631533/job/164369289342) | [首发与单向文本](https://github.com/valuetodays/lanlink/actions/runs/53080631533/job/164369289350) |
| Main | [#743](https://github.com/valuetodays/lanlink/actions/runs/53082305502) | [#346](https://github.com/valuetodays/lanlink/actions/runs/53082305539) | [203 通过](https://github.com/valuetodays/lanlink/actions/runs/53082305539/job/164374695606) | [207 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/53082305539/job/164374695528) | [快照与竞争](https://github.com/valuetodays/lanlink/actions/runs/53082305539/job/164374695541) | [首发与单向文本](https://github.com/valuetodays/lanlink/actions/runs/53082305539/job/164374695683) |

### 19.2 操作范围和限制

- 在 Online、Stale、Offline 上逐帧检查按下、释放及后续空帧。明确激活一次只请求一条 CopyText，示例为 `192.0.2.1` 或 `192.0.2.1:2425`，不含其他字段。只显示对应的 copy requested 提示。详情仍打开，不触发聊天或提交。240 × 520 逻辑尺寸、名称与主机各 32 字节时检查换行并实际点击端点按钮。
- 分别改变名称、主机、接口范围、IP 和端口，旧按下不能提交，新操作才可复制。刷新排队、受控在途查询以及两帧之间同键刷新完毕都使旧操作失效。同端点换键、空快照、发现关闭、权限拒绝、资源受限与连接失效后没有命令或新复制提示。新快照不会重开旧详情。
- 将搜索、状态筛选和端点排序同时应用到两台设备，列表零匹配时仍复制所选第二台的地址。该用例独立绘制详情，保留第一台聊天、重发确认、两份草稿与两台各一条未读，取消待决单击。聊天正常可见时仍按 06H、06Q、06R 判断阅读。主窗测试在释放当帧分别打开退出确认和状态详情，关闭后重新点击才有命令，已有会话和普通稿保留。原详情聊天、双击和右键菜单测试通过。
- 两轮均通过双平台 IPC 稳定性、自有 Daemon 强退重连与 Ubuntu 06C 显式重发、独立 ACK、GUI/CLI 共享会话、E4e 恢复。06G 均为 `busy=2 restored=2 enter=2 cli=1`。隔离专项沿用既有流程，未操作真实系统剪贴板。未变更网络策略、授权、日志、配置或固定候选。P02 #249、P03 #535/#224 继续保留，两阶段仍开放。§8 保持 45 项已接入、5 项部分覆盖、13 项待做。

## 20. Desktop 01B4c 搜索结果键盘操作（2027-01-01，实施前）

基线 `fb6f0d7ebed6d2891c52376541f1b01552da9dba`。回看 §6～8 的 63 项，图片、文件和原生多窗等仍暂缓。日常从查找设备到核对身份、再进入已有会话的路径中，B04 支持连续输入，B05 负责排序，B06 已有详情操作，但搜索框与结果间缺少显式键盘选择。优先补这一段，避免把每个匹配自动当成操作目标。

### 20.1 维护者决定与操作

- 搜索只过滤列表，单一结果也不预选。搜索框持有焦点时，第一次按 ↓ 选中当前投影首行，↑ 选中末行。继续按键按当前筛选和排序移动，到边界停留。非空、空查询与零结果使用同一规则。高亮和滚动仅供定位，方向键不打开窗口。
- 只有先用方向键明确选中，随后单独按 Enter 才打开该设备详情。再次打开会话或复制地址仍需明确操作。无选择时 Enter 不打开设备、不发送、不让搜索框失焦。已有鼠标单击、双击和右键操作保留。提示文字说明按键，保留 Tab 等常规焦点操作。
- 键盘目标与已打开的详情、会话分开，用完整 PeerKey 绑定。搜索编辑、清空、筛选或排序变化、Show all、刷新排队与查询、快照替换、连接失效和焦点离开时取消高亮。恢复时不自动选中。不得从旧位置、同端点其他键或同帧新结果推断。选择后打开详情取消待决设备行点击。
- 不接管聊天、设置、弹框、菜单及最小化期间的操作。保护输入法合成、提交和取消，忽略重复 Enter 与修饰键组合，不在一次输入中同时选中并打开。沿用 06O、06Q、06R 交互边界。保留草稿、重发确认和未读规则，不增 IPC、持久化、授权或日志。

### 20.2 分批验证

1. 在 devices/tests 下用真实 egui 焦点、按键、输入法事件和合成快照测试。检查唯一匹配直接 Enter 无动作、上下移动和边界、过滤与数值排序、同端点不同键、焦点和失效恢复。验证较长虚拟列表中的目标能滚入视野。
2. 在 devices.rs 与 devices 子模块内处理搜索框局部输入，复用 device_list.rs 的投影与既有详情，不引入第二份设备列表。若发现既有缺陷，先保留双平台复现，再修复复跑。
3. PR 和独立 main 分别检查产品与 Desktop 双平台、常规日志及隔离专项。实机中文候选、系统焦点与真实多屏继续暂缓，不替换 P02、P03 候选。

## 21. Desktop 01B4c 键盘搜索复现与自动化证据

[PR #280](https://github.com/valuetodays/lanlink/pull/280) 按[设计](https://github.com/valuetodays/lanlink/commit/e1decdc884f37f258567a698b27f2dff34cace46)先提交[六项测试](https://github.com/valuetodays/lanlink/commit/39371b31a0640848c194445cd4646f93ad636ff5)。按键输入经 egui 处理，框架会从按下和释放序列计算 repeat，故[长按测试](https://github.com/valuetodays/lanlink/commit/97c4b4d9e63937faa025788d09a8aa49bfe9b99c)改为在第一次 Enter 尚未释放时再次按下，避免依赖手填的重复标志。

### 21.1 失败与修正

- 改动前的 Desktop [#347](https://github.com/valuetodays/lanlink/actions/runs/53083407226) 和 [#348](https://github.com/valuetodays/lanlink/actions/runs/53083578895) 结果一致。[Windows](https://github.com/valuetodays/lanlink/actions/runs/53083578895/job/164378718502) 原有 203 项通过，[Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/53083578895/job/164378718825) 原有 207 项通过，另 8 项常规忽略。两边均只有新增的 6 项失败。5 项停在未选中就按 Enter 后的焦点断言，另 1 项按 ↑ 后第 32 行仍不在裁剪区域内。这些断言只证明旧搜索框丢失焦点和缺少键盘定位，未发现原版自动打开聊天的证据。
- [实现](https://github.com/valuetodays/lanlink/commit/b07c3181e379e12c3a787e33b9e6e703174ff68a)后的 [#349](https://github.com/valuetodays/lanlink/actions/runs/53084159546) 在 Windows 通过 208 项、Ubuntu 通过 212 项，各剩 1 项失败。测试误将三行中连续两次 ↑ 的预期位置写为末行，实际第一次选末行，第二次上移到中间行。[修正测试](https://github.com/valuetodays/lanlink/commit/38d02a2b168738303bbe701621708b15ee4bbfe7)保留两次 ↑ 的操作，按设计核对中间行，并补充单次 ↑ 以及 ↑ 后按 ↓ 均选末行。未改产品逻辑。上述失败版本均未单独合并。

### 21.2 完整门禁与边界

PR 合成 `76010ee65f4828506e42a6b1eaf90a039e60b557` 和独立 main `c3fac91b51904cc00795ef0740ce50e073987c11` 各通过产品 2 个作业和 Desktop 6 个作业。执行格式检查、严格 Clippy、`cargo test --manifest-path apps/desktop/Cargo.toml --locked` 和现有进程及隔离专项。两轮都核对了 6 项键盘用例和 §19 的 7 项详情复制用例。

| 运行 | 产品 | Desktop | Windows 2022 | Ubuntu 22.04 | 快照专项 | 文本专项 |
| --- | --- | --- | --- | --- | --- | --- |
| PR | [#747](https://github.com/valuetodays/lanlink/actions/runs/53084435474) | [#350](https://github.com/valuetodays/lanlink/actions/runs/53084435482) | [209 通过](https://github.com/valuetodays/lanlink/actions/runs/53084435482/job/164381428113) | [213 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/53084435482/job/164381428379) | [快照与竞争](https://github.com/valuetodays/lanlink/actions/runs/53084435482/job/164381428471) | [首发与单向文本](https://github.com/valuetodays/lanlink/actions/runs/53084435482/job/164381428491) |
| Main | [#748](https://github.com/valuetodays/lanlink/actions/runs/53086189595) | [#351](https://github.com/valuetodays/lanlink/actions/runs/53086189498) | [209 通过](https://github.com/valuetodays/lanlink/actions/runs/53086189498/job/164386990849) | [213 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/53086189498/job/164386990860) | [快照与竞争](https://github.com/valuetodays/lanlink/actions/runs/53086189498/job/164386990575) | [首发与单向文本](https://github.com/valuetodays/lanlink/actions/runs/53086189498/job/164386990839) |

- [键盘输入和定位](../apps/desktop/src/devices/search.rs)只在搜索框有焦点时处理。完整键用于匹配，行号仅用于本次滚动。选中后按 Enter 打开详情，清除键盘选择。已有会话、设备行双击、右键菜单、详情复制与显式打开聊天仍走原路径。
- [合成按键测试](../apps/desktop/src/devices/tests/search_keys.rs)覆盖空结果、唯一匹配、筛选排序、同端点不同主机、两端停止、输入修改、同端点换键、刷新中与恢复后、离开焦点、合成输入、按住 Enter 和同帧混合输入。900 × 320 逻辑尺寸下按 ↑，验证第 32 行文字中心进入裁剪区，随后 Enter 命中该设备。测试未产生复制或聊天 Enter 提交意图。
- 两轮双平台 IPC 稳定性与强退重连通过，Ubuntu 06C、共享会话、E4e 通过，06G 均为 `busy=2 restored=2 enter=2 cli=1`。这些专项不替代实机输入法、剪贴板、真实跨机和多屏验收。P02 #249 和 P03 #535/#224 保留，两阶段开放。B04、B06 均属已有功能，§8 统计仍为 45/5/13。

### 21.3 下一步核查

下一批优先检查从发现设备到收发文本的完整操作流程。普通启动和仅发现模式都不开启文本，Windows 私网正例仍待验。当前设备在线、Daemon 的消息状态和 Desktop 是否已订阅分别由设备快照、text_status.rs 和 inbox.rs 提供。设备能打开详情或会话，不能据此判断已获发送权限。

建议在已有测试环境核对以下路径。先复核实际显示与可操作项，再判断是否需要修改。

1. 普通启动、仅发现、消息状态检查失败时，用户能否区分地址可见、消息未启用与本次查询失败。
2. 在授权的隔离环境中，CLI 保持或释放订阅时，GUI 显式开始接收、停止并清空后，能否区分本地订阅与 Daemon 会话状态。
3. 断线或权限撤销后，能否明确判断需要重新检查和主动订阅，并保留结果未知警告。禁止自动恢复授权、订阅或发送。

本批未改动上述流程，未将核查项认定为缺陷。

## 22. Desktop 06S 从设备发现到收发与恢复

§21.3 核查结果见 [会话设计和双平台证据](27-desktop-06a-conversation.md#45-desktop-06s-双平台复现与共享会话验证)。[PR #282](https://github.com/valuetodays/lanlink/pull/282) 将接收按钮绑定到当前读数，明确区分 Daemon 已激活和 Desktop 已订阅，修复订阅结束后旧发送线程仍被显示为正在提交的问题。Ubuntu 隔离专项增加了 CLI 保持订阅、Desktop 停止并手动重新加入的反向验证。§8 仍为 45 项已接入、5 项部分覆盖、13 项待做。

下一步建议结合实际工作流评估多人消息收发时的目标识别。同名设备、不同接口及同端点换键已按完整键隔离，核查用户在搜索、最近会话、草稿恢复和手动重发时能否看清正在操作的设备。保留未认证警告，不将显示名称或地址当作身份。此处为后续核查方向，尚未认定误发。

## 23. Desktop 06T 收件人核对与跨会话操作保护

[PR #284](https://github.com/valuetodays/lanlink/pull/284) 对 §22 的核查已有[双平台复现与修复记录](27-desktop-06a-conversation.md#47-desktop-06t-收件人核对与跨会话操作验证)。共用端点的会话列出接口及主机。按住发送、确认重发或清稿时切换目标，旧操作不会落到新收件人。合成测试截获提交意图，未向真实设备投递。未改变 63 项统计或实机边界。

下一步建议回到设置与发现的完整流程，核查在应用设置、CLI 改变发现状态或 Daemon 重启后，主窗口和网络设置页能否及时反映实际状态，是否仍要求重新核对网卡与显式授权。仅列核查方向，尚未认定缺陷。Windows D2c 的实机正例仍单独保留。
