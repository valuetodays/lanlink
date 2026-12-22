# 03 · 架构设计

状态：候选架构，尚未实现。先实现实验，再根据证据收敛接口。

## 分层

```mermaid
flowchart TD
    UI[Desktop UI adapter] --> CORE[Application Core]
    CLI[CLI] --> CORE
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
| apps/cli | 最先实现的产品入口 |
| apps/desktop | UI、托盘、通知，不直接管理网络 |

初期不必立即拆成多个 crate；在接口稳定后再形成 Cargo Workspace，避免空壳模块和过度抽象。实验用 std::net 和同步 IO；后续比较 Tokio 的必要性和资源成本。桌面候选 Qt Widgets、Slint、Direct2D 等，暂不锁定。优先开发便利度，以统一功能样例实测资源占用、皮肤、图片混排、中文输入法（包括五笔）、文件拖放、100–200% DPI 及多屏切换。Qt 需评估 Rust/C++ 桥接、构建和许可；不强制原生系统控件外观或自行实现完整渲染。UI 通过稳定应用 API 接收事件并发出命令，核心不感知 UI。初期可分别构建 UI 版本，未来按实验结果考虑重启切换，不要求同时携带多套运行库。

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
