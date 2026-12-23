# 23 · P02 局域网设备发现及在线状态实施计划

状态：in-progress（2026-12-23，P02.01 / P02.02 自动化验证完成；P02.03 loopback UDP transport 实现、CI 待验）；基线 main `d85f4c7b7ef50d76c08ecfca7429fc445d4e2b2b` [CI #107](https://github.com/valuetodays/lanlink/actions/runs/51257478389)，Windows Server 2022 / Ubuntu 22.04 均 success。[P01.06](22-phase-01-target-acceptance.md) Win11 / Ubuntu 实机已通过；P01.06-WIN10 延期，不扩展 CI 矩阵。P02 不提前开发文字/图片/文件或 GUI。

## 1. 产品目标及完成口径

- 同一允许互通的 IPv4 LAN 内，Windows / Linux LanLink 能相互发现；目标飞秋版本实测后能双向发现、正常退出、异常离线并恢复。用户可经同一 Daemon 查询已观察设备/在线状态、订阅变化，无需另启网络监听。
- 不把 IP、用户名、机器名、昵称或旧协议声明当成可信身份；发现只表示候选，非已认证、可投递或消息送达。没有心跳证据则不虚报在线，明确 unknown/stale 与 offline 的区别。
- IPv6、跨 VLAN/路由器、NAT 穿透、中心服务器、主动枚举/端口扫描、远程 IPC、安装防火墙规则均非 P02 目标。显式授权受控接口/子网，默认不自动向 VPN、虚拟网卡或未知网络广播。不引入自有新协议，不静默降级。
- 现有 /start /stop /status /listen /receive、权限、日志、退出码和产物契约必须回归。网络功能在未明确配置启用前关闭；旧协议启用显式标注未经认证的明文风险。最终 UX/默认配置若涉及公开真实身份、网络边界改变，需维护者确认。测试只用合成名称。

## 2. 增量计划

| 子任务 | 交付内容 | 主要验收 |
| --- | --- | --- |
| P02.01 | 公开协议基线与有界发现 envelope codec（不接网络） | 规范/源头、合成字节夹具、版本/数字/长度/未知命令负例；无外部依赖 |
| P02.02 | 设备表与在线状态纯逻辑、单调时钟 | 端点变化/冲突、重复报文、更新/退出、失联与重现、容量/时间边界；不依据名字合并身份 |
| P02.03 | IPv4 UDP transport、本机受控 socket 验证 | 端口 0 loopback 多端、源地址、报文边界、超长拒绝、取消/绑定冲突、定向广播实验分离；不动系统防火墙 |
| P02.04 | 网卡选择及发现调度（授权的同网段 IPv4 接口） | Windows/Linux 网卡与掩码、用户选择、定向广播、禁止未选接口、应答速率/容量/超时、多网卡与变更退化 |
| P02.05 | Daemon 接入、IPC users/listen 事件和 CLI | 默认关闭网络/显式启用、单监听、端口占用稳定错误、查询快照与增量事件一致、文本/JSON/JSONL、Ctrl+C、日志隐私 |
| P02.06 | 双平台 CI 实际进程综合回归与产物验收 | 下载当次 Release、多进程受控 loopback/不同端口、异常/并发/清理；不声称真实 LAN、真实飞秋通过 |
| P02.07 | 维护者真实 LAN 与目标飞秋验收、证据/交接 | Win11↔Ubuntu、各自与目标飞秋双向发现/退出/失联、接口隔离、≥30 次发现样本（p50/p95/失败率）；Win10 延期保留 |

每行按小 PR 实施、精确 PR head 双平台 CI 通过后 squash、确认 main CI；依次推进，必要时拆分。C04 ≤3s 为候选目标而非承诺：IP Messenger 规范可能采用随机回应等待，需定义发现计时起点、样本/失败率；不因单机 CI 得出 p95。P02.07 未执行则 P02 不标 verified。P02 计划不要求先把 EXP-00~15 全做完，只依实际需要复用 EXP-02/03/06/09/14。用户环境目前仅 Win11/Ubuntu；不扩大 GitHub Runner 矩阵。

## 3. 设计边界（增量细化）

- Core 保存 byte-level 互操作 codec、设备候选/状态机；transport 实际 socket 及 OS 网卡差异隔离；Daemon 独占网络及在线表，CLI 通过已鉴权本机 IPC。现有 IPC v1 严格 schema 逐项扩展，不复用 synthetic fixture 类型作真实网络事件。
- 候选命令 `users` / `/users`（只读快照，文本及 --json）、候选 `peer.discovered` / `peer.updated` / `peer.offline`（实际 schema 在 P02.05 冻结）；与现有 listen/receive 语义一致，不承诺跨重启持久化。
- UDP 是无连接/可能丢失、重复、乱序；首阶段仅显式上线声明、回应、退出、状态变化；不假定所有飞秋版本有心跳。时间及序号回绕、重启、延迟退出、多个接口同名等要有反例。待状态机研究冻结 TTL 与节流预算，当前不承诺具体秒数。
- 接收最大长度、完整数据报判断、表容量、每轮处理与回应速率、退避、防回应循环、错误日志节流均需可测试；默认日志不落真实用户/主机/地址/正文。真实 pcap 留本地，GitHub 仅合成/脱敏。
- 不根据陌生报文触发文本、图片、文件或密钥动作。不向未验证目标自动发送内容；收到未知命令明确忽略。旧协议声明不证明对端可信。

## 4. P02.01 文献基线（2026-12-23）

来源：IP Messenger 作者仓库及官方帮助。核对 upstream master commit `733f2515b34f7a5f84342448540b1a61d9f1dd0b`；下列是 IP Messenger 基础协议，而非目标飞秋抓包证据。

- [英文协议](https://github.com/shirouzu/ipmsg/blob/733f2515b34f7a5f84342448540b1a61d9f1dd0b/prot-eng.txt)、[日文协议](https://github.com/shirouzu/ipmsg/blob/733f2515b34f7a5f84342448540b1a61d9f1dd0b/protocol.txt)：版本 1 的冒号分隔头含版本、报文号、发送者名称、发送者主机、命令值和其余扩展区。扩展区可能包含冒号和 NUL 分隔组等字段，因此只切前五个冒号，保留其余原始字节。头字段不得含控制字符；本阶段不擅自猜测 GBK/UTF-8/其他编码。
- [上游定义](https://github.com/shirouzu/ipmsg/blob/733f2515b34f7a5f84342448540b1a61d9f1dd0b/src/ipmsg.h)：默认端口 2425；32 位命令低 8 位区分类型，其他位是选项。发现基础类型 ENTRY=1、EXIT=2、ANSENTRY=3、ABSENCE=4；UTF8OPT=0x00800000，CAPUTF8OPT=0x01000000。ENTRY 触发对端回应，ANSENTRY 与 ABSENCE 不应回回应；EXIT 不保证送达。UTF8OPT 与能力标志并非同义，不把未知选项自动映射为已支持特性。
- [官方帮助](https://ipmsg.org/help/ipmsghlp_eng) 说明路由器可能阻断定向广播；[RFC 919](https://datatracker.ietf.org/doc/html/rfc919) 与 [RFC 8085](https://www.rfc-editor.org/rfc/rfc8085) 说明广播非可靠且对全子网有成本；[Rust UdpSocket](https://doc.rust-lang.org/std/net/struct.UdpSocket.html) 的 recv_from 可能截断过长报文，后续 transport 须确保不会把截断前缀当合法数据；[Winsock SO_BROADCAST](https://learn.microsoft.com/en-us/windows/win32/winsock/sol-socket-socket-options) 须显式启用发送。
- 现代 IP Messenger 和飞秋的版本/扩展可能不同。待 P02.07 用实际目标飞秋版本、明确授权接口、最小合成账号抓包核对报文格式、数字、编码、flags、响应和离线推断；此处不选择目标飞秋版本、不声称兼容性。

### P02.01 实现约束

仅支持基础发现 envelope 的双向字节编解码，不创建 socket、不发送网络报文、无 Daemon/CLI 入口；不新增依赖。输入长度候选上限 8192 bytes（不是规范最大值），名称/主机分别最多 255 bytes（不是规范承诺），非空且拒绝 ASCII 控制字节；数字十进制严格解析且不溢出；版本仅 1，命令只接受上述四种低位值，其余 flags 原样保留，未知 flags 不是已支持的行为。扩展区保留任意字节（含 NUL、冒号和非 UTF8），后续语义层要严格验证后再显示或回应；仅此 codec 成功不能作为可直接处理报文的依据。

## 5. P02.01 验证记录

[PR #32](https://github.com/valuetodays/lanlink/pull/32) 精确 head `7938a2dc6e214978a1c7db9a851af283ba7d8dbe`，[PR CI #109](https://github.com/valuetodays/lanlink/actions/runs/51261164076) 两端 success（8 个新增 codec 单测均通过），squash main `153ff99fae54e8fe570028ed29c350bc8481a266`，[main CI #110](https://github.com/valuetodays/lanlink/actions/runs/51261773817) 两端成功。详见 [最终验收](https://github.com/valuetodays/lanlink/pull/32#issuecomment-7981652710)。仅基础字节 codec 的 V0/V1 自动化验证，不是实际网络/飞秋兼容验收。

## 6. P02.02 有界设备候选表与时间状态机

### 6.1 对象和状态

- `lanlink-core::peer_table`：仅纯逻辑；输入为完整 UDP datagram 的字节、实际来源 IPv4/端口、调用方提供的接口 scope（本地标识，不能由报文指定）及同一单调时钟的 elapsed Duration。调用方在后续 transport 层确认完整报文、自身过滤、接口授权和源地址合理性。当前拒绝零端口、未指定地址、组播及有限广播源地址；定向广播/子网检查不在此层。
- 观察键 = (接口 scope, 源 IP:port, 原始 sender_name, 原始 sender_host)。相同名字不同端点或接口不合并；同端点不同声明名字也不合并。地址变化产生独立候选，旧记录自然失效；这不是持久设备 ID，更不是可信身份。仅保留有界名称、选项、报文号、时间和状态；不复制/解释 opaque extension，不记录真实网络数据或日志。
- Online 表示在观察窗口内收到有效非退出声明（ENTRY/ANSENTRY/ABSENCE）；ABSENCE 是协议状态变化，不是离线判定，当前不解释扩展或具体离开模式。Stale 表示缺乏近期证据，不表示已知下线；Offline 表示最近收到被接受的 EXIT 声明（仍未经认证）；忘记记录表示 unknown。仅沉默从 Online → Stale → Forgotten；可在 Stale 或 Offline 接受新证据恢复 Online。
- 默认候选工程参数：容量 1024（可配置 1–4096）；60 秒 stale，300 秒 forget（从最后接受的报文起算）；Offline 60 秒保留（从最近接受的 EXIT 起算）。超时大于等于阈值触发；无实际心跳假设，无延迟/在线率承诺，P02.04/P02.07 按观察修订。单调时间输入必须非递减，拒绝回拨；不使用 wall clock 或线程 sleep。大幅跳时直接 Forgotten，避免生成虚构的中间状态。
- 严格按同观察键内最后报文号保守过滤相等/较小的报文（含迟到 EXIT）；重复不刷新时间，不会产生重复事件。Stale 允许较小 ENTRY 建立新观察 epoch（兼顾重启/回绕）；Offline 保留期内低号不接受，过期可重新发现。未知 EXIT 忽略。此策略不是协议规定或防重放机制，无法识别所有延迟报文、伪造或重启（例如重启后旧高号退出仍可能影响新记录），目标飞秋报文号行为必须实测，不能据此建立可信身份。
- 容量满拒绝新键而不驱逐存活/保留中的已有记录；到期优先回收、并允许已有键更新。由调用方定时 advance，observe 也先推进时钟，返回有界事件列表（最多容量+1）；无效来源/报文不推进时钟，调用方仍须定期 advance。BTreeMap 稳定遍历顺序，仅单所有者使用，暂无并发共享/IO。事件只表示表级变化：Discovered / Updated（选项改变） / Stale / Offline / Reappeared / Forgotten；刷新无实质变化不发事件；不是 P02.05 IPC schema。快照以只读引用提供，后续 Daemon 决定脱敏/编码及输出。

### 6.2 测试及验收

新增 9 个纯逻辑单元测试覆盖新发现/刷新/选项变更、重复/迟到 EXIT、时间边界及回收、未知/已知 EXIT、重现及回绕、网卡/端点/同名冲突、容量与回收、无效输入及时间回拨、无效参数及大幅时间推进。使用合成 datagram 和显式 Duration，零 sleep、零 socket。验证命令：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`cargo test --workspace --all-targets --all-features --locked` 及既有 Release/实际 IPC 回归门禁；以精确 PR head 两平台 CI 和合并后独立 main CI 为准。本会话无本地 Rust 工具链，CI 未完成前不标 verified；不改 CI 矩阵、不开发 UDP transport、Daemon/CLI 网络命令或消息。

### 6.3 P02.02 验证记录

[PR #33](https://github.com/valuetodays/lanlink/pull/33) 精确 head `73494873f45aa0f44c0ff37737a71493ea1b375e`，[PR CI #112](https://github.com/valuetodays/lanlink/actions/runs/51271688400) Windows Server 2022 / Ubuntu 22.04 均 success，新增 peer_table 9/9 两端通过；squash main `488c178175ee69f0ed61faee6d2d7e4da0a09b04`，[main CI #113](https://github.com/valuetodays/lanlink/actions/runs/51272248079) 两端成功。详见 [最终验收](https://github.com/valuetodays/lanlink/pull/33#issuecomment-7983308152)。仅 V0/V1，真实网络、目标飞秋序号/失联推断未验证。

## 7. P02.03 IPv4 UDP 传输层与本机验证

### 7.1 设计与边界

- `lanlink-core::udp_transport` 隔离实际 socket（std::net::UdpSocket，同步 IO，无新增依赖、unsafe 或 OS 专属代码）；与 envelope codec、peer_table 分离，后续需要时再拆 crate。当前仅允许显式 IPv4 loopback 绑定与目标地址（发送端口非 0）；测试使用 127.0.0.1:0 由 OS 分配端口。禁止 wildcard、IPv6、广播与外部目标，不设置 reuse，不安装防火墙规则，不启动后台线程或改变 CLI/Daemon；P02.04 才引入显式授权网卡与定向广播。
- UDP 保留数据报边界；单次 send_to 成功不能证明对端接收或处理，零长度数据报合法（codec 会拒绝空 envelope）。发送上限 8192 bytes，写超时 1s，不重试；receive 至多返回一个封包或拒绝结果，携带 OS 提供的源 IPv4:port，不能将其当作已认证身份。
- [RFC 8085 §1](https://datatracker.ietf.org/doc/html/rfc8085#section-1) 给出普通 IPv4 最大 UDP payload 65507 bytes；[Rust UdpSocket::recv_from](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.recv_from) 指出缓冲区不足可能丢弃后缀，而 [Winsock recvfrom](https://learn.microsoft.com/en-us/windows/win32/api/winsock/nf-winsock-recvfrom) 对过长报文可能返回 WSAEMSGSIZE。故每 socket 复用 65535-byte heap buffer，先完整接收再检查协议上限；超过 8192 返回 Oversized（源地址和字节数，不返回任何 payload），不会将合法前缀交给 codec。正常 payload 拷贝至有界 Vec；不承诺大报文在真实 LAN 不分片或可达。未来调度应使用较小报文，并保持有界消费。
- 接收 timeout 最大 30s，0 表示立即 Timeout（不读取，已取消优先）；使用 Instant.elapsed 和最多 50ms 的阻塞片（至少 1ms 避免 OS 毫秒取整为无限等待）；[Rust read timeout](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.set_read_timeout) 明确 Unix/Windows 可能分别报告 WouldBlock/TimedOut，Interrupted 也在总预算内重试；其他 IO error 原样返回而不静默吞掉。AtomicBool 取消在每次等待前及成功接收后检查，可能丢弃同时到达的一包；取消/超时不关闭 socket，资源由所有者 Drop 释放。OS 调度可使最后一次等待略超出目标，50ms 是轮询预算而非硬实时承诺。
- 无固定端口测试、无真实网卡广播、无端口扫描；接口 scope 由上层传入，当前只在测试中将真实来源及完整 datagram 送入 peer_table。未认证、明文、无 ACK；不实现消息、自动应答、发现调度、认证、日志或 IPC schema。

### 7.2 实际 Socket 测试与验收

`crates/lanlink-core/tests/udp_transport.rs` 新增 8 个真实 loopback 集成测试（V2）：双向字节/源地址；空包/边界/最大合法 8192；8193、32768、65507 的超长合法前缀拒绝并继续接收；无效绑定/地址/发送长度/接收预算；空闲/零/亚毫秒超时；协作取消与复用；占用端口冲突和 Drop 后重新绑定；真实接收的发现/退出 envelope 更新 peer_table。所有接收与写入有界，测试只用合成数据、动态端口；不声称 UDP 可靠性、真实 LAN 或飞秋互通已经验证。命令 `cargo test -p lanlink-core --test udp_transport --locked`，以及既有双平台 full workspace fmt/Clippy/test/Release 和 P01 实际进程回归。当前会话无本地 Rust 工具链；以 PR 精确 head 和 squash 后独立 main CI 为证据，结果未出前不标 verified。EXP-02/03 正式独立网络实验及抓包仍未执行，本机集成测试只覆盖其数据报边界部分。
