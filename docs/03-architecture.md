# 03 · 架构设计

状态：候选架构，尚未实现。先实现实验，再根据证据收敛接口。

## 分层

```mermaid
flowchart TD
    UI[Desktop UI / Tauri 候选] --> CORE[Application Core]
    CLI[CLI] --> CORE
    CORE --> DISC[Discovery]
    CORE --> MSG[Messaging]
    CORE --> FILE[File Transfer]
    CORE --> STORE[Local Storage]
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

初期不必立即拆成多个 crate；在接口稳定后再形成 Cargo Workspace，避免空壳模块和过度抽象。实验用 std::net 和同步 IO；后续比较 Tokio 的必要性和资源成本。桌面候选 Tauri + Vue 3 + TypeScript；选型需通过 DPI、安装、内存测试。

## 数据流

发现 → 候选设备 → 手动选择或已配对匹配 → 建立安全连接 → 协商协议版本 → 发送消息/文件 → 应用确认 → 本地状态更新。发现地址可以变化，设备身份不能以 IP 作为唯一标识。连接状态、在线推断和消息交付状态各自独立。

## 设计约束

- 核心默认绑定必要接口；实验端口可配置，不开放公网。
- 所有 IO 设置合理超时、取消机制和资源上限。
- 日志记录事件 ID、阶段、时间、结果；不得记录私钥或默认记录聊天正文。
- 协议、安全、存储、UI 边界明确；旧协议适配器隔离且不得自动降级。
- 重大技术选择记录在 docs/adr/（需要时建立），说明背景、候选、证据、决策与反转条件。
