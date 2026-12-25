# 03 · 架构设计

状态：V0.1 组件边界已确定，技术实现候选，尚未实现。Core / Daemon / CLI / Desktop 分离；Windows、Linux 首批，macOS 后续。

## 分层

```mermaid
flowchart TD
    UI[Desktop UI adapter] --> IPC[Local IPC]
    CLI[CLI] --> IPC
    IPC --> DAEMON[Daemon]
    DAEMON --> CORE[Application Core]
    CORE --> DISC[Discovery]
    CORE --> MSG[Messaging]
    CORE --> FILE[File Transfer]
    CORE --> STORE[Local Storage]
    CORE --> METRICS[Optional Metrics]
    CORE --> COMPAT[FeiQ compatibility adapter]
    DISC --> NET[Network Transport]
    MSG --> PROTO[Protocol Codec]
    FILE --> PROTO
    PROTO --> SEC[Secure Transport]
    SEC --> NET
    NET --> OS[OS sockets / LAN]
    DAEMON --> PLATFORM[Platform Adapter]
    IPC --> PLATFORM
    PLATFORM --> OS
```

发现报文只提供候选端点，不代表可信身份。连接经身份验证后才能执行受保护操作。

## 模块职责

| 模块（候选） | 职责 |
| --- | --- |
| lanlink-network | socket、地址、网卡、超时、连接生命周期 |
| lanlink-protocol | 版本、帧、编解码、大小限制、协议错误 |
| lanlink-discovery | UDP 广播/组播研究、设备表、TTL、去重 |
| lanlink-security | TLS、配对、密钥存储、信任变更 |
| lanlink-messaging | 消息 ID、应用 ACK、状态、去重 |
| lanlink-transfer | 文件元数据、流式传输、校验、取消、恢复 |
| lanlink-storage | 配置、聊天记录、传输状态；SQLite 候选 |
| lanlink-core | 应用编排、事件、稳定接口 |
| apps/daemon | 常驻通信服务，单一网络监听所有者、生命周期、IPC、事件分发 |
| apps/cli | 正式产品入口、参数解析、请求响应、事件订阅、机器可读输出 |
| apps/desktop | UI、托盘、通知，不直接管理网络 |
| platform adapter | 隔离网卡枚举、IPC、配置路径、托盘/通知、剪贴板等 OS 差异；按需实现 |

P00 建立最小 Cargo Workspace，先实现必要骨架，领域模块按阶段加入，不为候选模块批量创建空壳 crate。实验用 std::net 和同步 IO；后续比较 Tokio 的必要性和资源成本。桌面候选 egui/eframe 首选、Slint 备用（Qt Widgets 暂缓），暂不锁定；Direct2D 等单平台 API 仅可作为适配实现或对照实验，不作唯一 GUI 方案。优先开发便利度，以统一功能样例实测资源占用、皮肤、图片混排、中文输入法（包括五笔）、文件拖放、100–200% DPI 及多屏切换。若未来重新考虑 Qt，需评估 Rust/C++ 桥接、构建和许可；不强制原生系统控件外观或自行实现完整渲染。UI 通过本地 IPC 接收事件并发出命令，核心不感知 UI。初期可分别构建 UI 版本，未来按实验结果考虑重启切换，不要求同时携带多套运行库。

## GUI、CLI 与后台进程边界

- GUI 是主要且优先的产品入口；CLI 是调试、自动化和无桌面环境的正式辅助入口。二者共用同一 Core/Daemon/typed IPC 契约，不能以 CLI 已实现替代 GUI 用户场景，也不因 GUI 实现不完整阻塞可独立验证的核心逻辑。暂缓视觉美化，而非可用 UI 与必要状态、授权。

- CLI 与 GUI 经本机 IPC 访问同一 Daemon；退出 CLI 监听或 GUI 不默认关闭 Daemon。后台不自动对公网开放 IPC，要求本地身份/权限边界、超时、大小和订阅资源上限；跨用户访问及服务生命周期细节在 P01 决定。
- CLI 支持 Windows 风格（例如 lanlink /help、lanlink /sendtext /to:xxx "Hello"），兼顾 Linux 风格（如 lanlink sendtext --to xxx "Hello"）；最终语法、引用规则、目标歧义处理及退出码在 P01 写入契约。
- 候选命令：help、version、start、stop、status、users、sendtext、sendimage、sendfile、listen、receive、inbox。能力随阶段实现，未实现命令不得假装成功。
- 接收：listen 订阅实时事件、Ctrl+C 只退出当前 CLI；receive 等待一个新事件并有超时；inbox 候选为有限内存记录，不等于持久化历史。P01 定义多个订阅者、积压/溢出、事件游标与确认语义。JSON/JSONL 可机读输出；诊断信息与业务输出分离，发送成功不等于远端确认。
- P01 先验证合成事件的本地 IPC，再接入 P02–P05 的网络能力。具体 IPC 机制与进程管理不在 P00 锁定。

## 文件日志（正式工程要求）

参照 Logback 的使用体验，提供统一诊断日志接口和文件 appender，而不是各模块自行拼接文本。P00.03 选型并实现基础；P01/P06 将 Daemon/Desktop 接入。P00.03 采用同步、显式 Result 的统一日志接口，time 处理 UTC 日历/格式，std 文件锁保护协作进程。详见 [工程规范与日志](11-engineering-logging.md)。

- 默认开启本地 UTF-8 文件日志，默认 INFO；支持 TRACE、DEBUG、INFO、WARN、ERROR 和配置级别/路径，默认不记录聊天正文或文件内容。CLI 标准输出仅业务数据（含 JSON/JSONL），诊断输出可选 stderr，不混入机器接口。
- 按进程角色隔离文件，避免多个进程写同一个滚动文件；短命 CLI 的并发写入方案在 P00.03 验证。平台用户数据路径候选：Windows %LOCALAPPDATA%/LanLink/logs，Linux ${XDG_STATE_HOME:-$HOME/.local/state}/lanlink/logs；支持显式目录覆盖，不使用当前工作目录作为默认。macOS 后续验证。
- 支持按日期和大小滚动、保留天数及总磁盘占用上限；初始建议 14 天、单文件 10 MiB、总量 200 MiB（待 P00.03 选型测试及调整）。日志不可写/磁盘不足须给出可识别错误，不隐瞒失败，不无限增长；异步缓冲需有界并在正常退出时 flush，不承诺崩溃时零日志丢失。
- 统一时间戳（带时区）、级别、组件、PID、事件/请求 ID、结果及耗时；启动记录版本、构建信息和运行模式。隐私：不记录密钥、消息/图片/文件正文、完整文件路径或未经处理的敏感网络标识；外部输入避免换行注入。不自动上传日志。日志与聊天历史是不同概念。

## 可观测性（候选）

可关闭的 Prometheus `/metrics` HTTP 入口，默认关闭；开启默认 loopback，远程采集显式配置监听与访问限制。统一进程、业务、UI 指标，标识版本/UI 框架；不输出聊天内容、文件名或联系人、不主动外传。记录 Private Bytes、私有工作集、CPU 累计时间、线程、句柄、启动/窗口耗时、重绘、消息与传输计数和延迟；Grafana 对比版本/框架。评估监控自身开销，关闭时不保留专用监听或采集线程。

## 数据流

发现 → 候选设备 → 手动选择或已配对匹配 → 建立安全连接 → 协商协议版本 → 发送消息/文件 → 应用确认 → 本地状态更新。发现地址可以变化，设备身份不能以 IP 作为唯一标识。连接状态、在线推断和消息交付状态各自独立。

## 设计约束

- 核心默认绑定必要接口；实验端口可配置，不开放公网。
- 所有 IO 设置合理超时、取消机制和资源上限。
- 日志记录事件 ID、阶段、时间、结果；不得记录私钥或默认记录聊天正文。
- 协议、安全、存储、UI 边界明确；旧协议适配器隔离且不得自动降级。
- 重大技术选择记录在 docs/adr/（需要时建立），说明背景、候选、证据、决策与反转条件。
