# 23 · P02 局域网设备发现及在线状态实施计划

状态：in-progress（2026-12-23，P02.01–P02.03 自动化验证完成；P02.04A 已通过双平台 CI；P02.04B1 原生 IPv4 快照已通过双平台 CI）；基线 main `d85f4c7b7ef50d76c08ecfca7429fc445d4e2b2b` [CI #107](https://github.com/valuetodays/lanlink/actions/runs/51257478389)，Windows Server 2022 / Ubuntu 22.04 均 success。[P01.06](22-phase-01-target-acceptance.md) Win11 / Ubuntu 实机已通过；P01.06-WIN10 延期，不扩展 CI 矩阵。P02 不提前开发文字/图片/文件或 GUI。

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

### 7.3 P02.03 验证记录

[PR #34](https://github.com/valuetodays/lanlink/pull/34) 精确 head `ae7c9691fc8aa6de738619400b58beee983d4160`，[PR CI #114](https://github.com/valuetodays/lanlink/actions/runs/51273641757) 双平台 success、8/8 真实 loopback 测试；squash main `44b69493aa7957b8f09db5381ddf1f9fe6eafffa`，[main CI #115](https://github.com/valuetodays/lanlink/actions/runs/51274155874) 两端 success，见 [最终验收](https://github.com/valuetodays/lanlink/pull/34#issuecomment-7983601793)。未验证 LAN、广播、目标飞秋或 Win10。

## 8. P02.04 网卡授权与发现调度

考虑实际 OS 入站接口归属与定向广播隔离，拆小 PR 保留 P02.04 总验收目标：

| 子任务 | 内容 | 验收 |
| --- | --- | --- |
| P02.04A | Core 纯逻辑：显式选网卡地址/前缀、子网与入站校验、限流与调度、重配置 | 全合成快照/报文/单调时钟，无 Socket 或真实广播；V0/V1 |
| P02.04B | OS 网卡枚举与真实 scoped transport、集成调度（如有必要再拆 Linux/Windows） | 两平台真实枚举、接口元数据与出站约束、受控本机端口/变更负例；真实 LAN/Broadcast 证据在 P02.07 |

### 8.1 为什么不能用源 IP 代替网卡标识

- Linux [getifaddrs](https://man7.org/linux/man-pages/man3/getifaddrs.3.html) 提供接口地址、掩码及 flags（区分 broadcast 与 point-to-point）；[IP_PKTINFO](https://www.man7.org/linux/man-pages/man2/in_pktinfo.2type.html) 在 recvmsg 给出实际入站 index 与目的地址，sendmsg 可指定出站接口/源地址，但需核对多地址时路由优先级。
- Windows [GetAdaptersAddresses 的 IPv4 前缀](https://learn.microsoft.com/en-us/windows/win32/api/iptypes/ns-iptypes-ip_adapter_unicast_address_lh) 及适配器状态/索引可供选择；[IP_PKTINFO](https://learn.microsoft.com/en-us/windows/win32/winsock/ip-pktinfo) 与 [IN_PKTINFO](https://learn.microsoft.com/en-us/windows/win32/api/ws2ipdef/ns-ws2ipdef-in_pktinfo) 获取目的地址和入站 index、指定发送接口。不能仅凭 std recv_from 的来源 IP 或绑定本地单播 IP 推断入站广播接口；B 需实际验证 OS 入/出站 metadata，禁止缺失 metadata 时回退到猜网卡。
- [RFC 2644](https://www.rfc-editor.org/info/rfc2644/) 禁止默认跨路由转发 directed broadcast；这里只允许明确授权的同链路 IPv4 子网。B 应验证路由/接口约束与接收过滤，不改 OS 路由、防火墙、网卡配置，无授权则不发送。A 不选择第三方依赖或 unsafe 方案；B 另做最小适配选型及依赖锁定。

### 8.2 P02.04A 规则（工程候选值）

- `lanlink-core::discovery_policy` 接收可信 OS snapshot 与用户明确选择的 (interface index, IPv4 address, prefix) 三元组；默认空选择、无广播。最多 256 个快照地址和 8 个已选择接口；一接口限一个地址。选中条目必须存在、up、broadcast-capable、非零 index，地址全局无重复；任意选项无效则整组拒绝。初始支持 /16–/30（限制广播范围，/31/32 无常规广播主机范围，/0–15 暂拒），拒绝网段、广播、loopback、0/8 及组播/保留 224/4 以上地址。不凭名称推断物理/虚拟/VPN；显式选择仍需 OS 适配验证；接口 index 可能复用，B 需检测拓扑/身份变化并重新授权，不把三元组当永久网卡身份。
- Ingress 必须由实际接收元数据提供 index/目的 IP:port，来源必须是选中子网内可用单播 host、端口非零，不能是任何当前已知本地 IPv4。目的必须是该选中地址或其定向广播且端口 2425；拒绝全局广播 255.255.255.255、未选接口、错误目的、来源越界。未认证源仍可伪造，本逻辑不是安全认证。A 的 UDP transport 保持 loopback-only，任何 action 都只是计划，不是真实发送。
- 启动首次 active tick 产生每个选中接口一个 ENTRY 定向广播，随后至少 30s 间隔；不补发错过的周期。仅接受的 ENTRY 可以产生一个 ANSENTRY 单播到实际来源，ANSENTRY/ABSENCE/EXIT、重复/乱序、坏包、未授权和表满均无回应。每滚动 1s 全局最多 8 个回应，同一 source IP 每 1s 最多一个（更换源端口不绕过）；无积压、无自动重试。止机一次 EXIT/接口，不承诺送达。广播与周期为候选，B/实机前须审查抖动/响应放大和真实客户端行为；A 不发送数据、不解码显示名称、不定义生产身份。调度输入使用同一单调时钟，回拨拒绝。
- 每次刷新从最新 snapshot 重新验证授权，失败关闭整个集合；任意授权集合或已知本地地址改变，保守忘记全部旧候选（Forgotten，不是 Offline）。保持公告与回答限流历史，不因刷新增加突发；下一次 tick 按间隔处理。调用者负责定期 tick 和刷新、立刻消费计划，不得缓存跨刷新 action；B 需要在发送点重新验证接口身份/地址/路由，并在变更上 fail closed，实际 OS 测试前不得宣称已实现接口隔离。

### 8.3 测试

新增 10 个纯逻辑集成测试：/16、/30、错误前缀/host；显式选择、重复/歧义/失效、容量；真实 metadata 契约的合成负例；多接口定向广播计划/无 catchup/停止一次；仅 ENTRY 应答及重复/回环；每 IP 及滚动全局预算、端口变化；非法源/报文与表满；失效刷新/清理/保持限流；单调时钟与 stale/forget。命令 `cargo test -p lanlink-core --test discovery_policy --locked`，以及既有双平台 fmt/Clippy/full test/Release/P01 IPC、P02.03 实际 loopback 回归。此会话未安装本地 Rust，实际精确 head CI 待完成；不改网络配置、CI 矩阵或 Daemon。P02.04 仍 in-progress，真实枚举和广播适配属于 B。


### 8.4 P02.04A 验收与 B1/B2 拆分

[PR #35](https://github.com/valuetodays/lanlink/pull/35) 已合并至 `4835bc5a246204d41b6efbf6ea60b749b636f885`，[main CI #118](https://github.com/valuetodays/lanlink/actions/runs/51276988971) 双平台 success，[最终证据](https://github.com/valuetodays/lanlink/pull/35#issuecomment-7984035538)。B 拆为 B1（只读原生网卡快照）及 B2（真正按接口约束的 UDP 发送/接收及拓扑刷新）；B1 不启用网络或改变 Daemon/CLI。

### 8.5 P02.04B1 原生 IPv4 快照

- 新 workspace crate `lanlink-network`，Core 仍禁止 unsafe。沿用已有 IPC 的窄范围原生 FFI，避免增加第三方依赖；仅针对 Windows x64 MSVC、Linux x64 glibc ABI 实现。Linux 使用 [getifaddrs/freeifaddrs](https://man7.org/linux/man-pages/man3/getifaddrs.3.html) 与 [if_nametoindex](https://man7.org/linux/man-pages/man3/if_nametoindex.3.html)，RAII 释放链表；校验连续掩码、index、UP/RUNNING、BROADCAST、非 loopback/point-to-point 且 OS broadcast 等于计算值。Linux 此 API 不提供 IPv4 DAD/tentative 等完整地址状态，B2 必须另行核实。
- Windows 使用 [GetAdaptersAddresses](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getadaptersaddresses)、[IP_ADAPTER_ADDRESSES_LH](https://learn.microsoft.com/en-us/windows/win32/api/iptypes/ns-iptypes-ip_adapter_addresses_lh)、[IP_ADAPTER_UNICAST_ADDRESS_LH](https://learn.microsoft.com/en-us/windows/win32/api/iptypes/ns-iptypes-ip_adapter_unicast_address_lh)。AF_INET，只读，15 KiB 起始对齐缓冲、最多 1 MiB/3 次调用，检查长度与嵌入指针范围，不解引用返回的原生指针；Operational Up、DAD Preferred、valid lifetime 非零、非 transient 为可用状态候选，Ethernet/IEEE80211 仅为广播能力候选，不证明实际链路、物理网卡或路由。
- 保留每个 IPv4 地址（包括 down/loopback）用于全本地地址过滤；index、地址、前缀、状态及不透明 OS adapter identity（Linux name bytes / Windows AdapterName），稳定排序且保留重复行，最多 256 行/4096 链表节点，异常返回错误而非部分快照。身份不是永久设备 ID；不输出原始接口/地址。接口可能在枚举之后变化，授权与发送点仍须重新验证，绝不从快照自动选择接口。
- 新增掩码及 Windows buffer 合成解析单测、真实系统 IPv4 loopback 枚举集成测试（禁止授权 loopback，空选择有效）；CI 执行 workspace locked fmt/Clippy/check/test/release 与既有进程、产物回归。B1 不增加任何 socket、报文或 CLI，故无新的 Daemon 进程业务入口；实际接口隔离、网卡变更、广播收发、多机及飞秋互操作未验证。当前会话无本地 Rust 工具链，以精确 PR head CI 和独立 main CI 为验收证据。

### 8.6 P02.04B1 验收及 P01 维护插曲

[PR #36](https://github.com/valuetodays/lanlink/pull/36) 精确 head `9c8f1bdbe323b1c6e6418d1132c10f96bfcb4eec`，[PR CI #120](https://github.com/valuetodays/lanlink/actions/runs/51279187845) 双平台最终 success（Ubuntu 重试）；squash main `64f465aedea7058f4bf376bd1b7948e6c5c86cbf`，[main CI #121](https://github.com/valuetodays/lanlink/actions/runs/51280053326) 首次双平台 success，[最终验收](https://github.com/valuetodays/lanlink/pull/36#issuecomment-7984527787)。两平台各 1 原生模块单测 + 1 真实 loopback 枚举集成测试通过。未验证网卡隔离、广播、真实 LAN 或飞秋。

CI #120 首次 Ubuntu 的旧 IPC 权限测试偶发失败，独立登记 [Issue #37](https://github.com/valuetodays/lanlink/issues/37)。[PR #38](https://github.com/valuetodays/lanlink/pull/38) 处理 Linux ownership lock 的 RAII 释放，见 [生命周期文档](18-daemon-lifecycle.md)。在此 PR 双平台及 main CI 通过后恢复 P02.04B2；不将修复 IPC 视为网络功能进展。

### 8.7 P02.04B2 拆分与 B2a Linux 原生 Socket metadata

Issue #37 已通过 [PR #38](https://github.com/valuetodays/lanlink/pull/38)，main `e77c9bd1bced0563b6d72c17ed331c8e7a59043c` [CI #124](https://github.com/valuetodays/lanlink/actions/runs/51282410798) 两端 success，[最终验收](https://github.com/valuetodays/lanlink/pull/38#issuecomment-7984898664)。恢复 P02.04B2，拆为 B2a Linux 原生 metadata 收发、B2b Windows 原生 metadata 收发、B2c 生产授权接口约束/拓扑刷新和受控验证。B2a/B2b 仅 loopback 验证 OS 原语，不自动选择网卡，不允许 LAN 或广播；不将其宣称为真实 LAN 隔离。B2c 需单独审查 Linux 地址状态、出口选择/路由、Windows 适配条件及授权失效处理。

B2a 新增 `lanlink-network::linux_udp::LinuxLoopbackUdp`（Linux x64 glibc），std UdpSocket 持有 FD（RAII），非阻塞，限定 127.0.0.1，明确给出实际 loopback index；允许端口 0、禁止 wildcard、广播和地址越界，无端口复用。绑定时校验快照唯一、up、非广播能力，发送前重新查 identity/index/address，失败拒绝；目前不证明完整 Linux 地址状态或动态路由安全。使用 `setsockopt(IP_PKTINFO)`、`recvmsg`、`sendmsg`，最小 FFI，无依赖；固定 glibc x64 msghdr/iovec/control 对齐及编译期布局断言。`recvmsg` 的 ipi_ifindex 为实际入站接口，ipi_addr 为 IP 头目的地址，不使用 ipi_spec_dst 代替目的（后者可不同）；结合 OS 实际 bind 端口构造 Ingress。检查 sockaddr、单一完整 cmsg 类型/长度/index，缺失/截断/错误范围拒绝，不以来源 IP 猜网卡；完整大小 buffer，超协议上限不交付前缀。每次非阻塞收发最多一个 datagram，无重试；发送控制信息指定 ifindex 及本地源地址，不调用普通 send_to 作为回退。只对 loopback 有证据，Linux 路由表选路语义、多地址接口及定向广播仍需 B2c 实测/约束，不能因成功 sendmsg 就声明出站 LAN 隔离。

验证：1 个合成 control header/flags/目的地址/接口/源端口负例单测，3 个真实集成测试（双向原生 sendmsg/recvmsg、空/最大 datagram 边界与实际 metadata、无数据、越界/广播/未选 index/超限发送拒绝、重复绑定与释放、超限接收丢弃后仍可接收）。只在本机 127.0.0.1 的 OS 分配端口测试，不动系统路由/网卡、防火墙或权限；有界等待 2s；按精确 PR head 双平台 workspace fmt、严格 Clippy/test/check、Release 和既有 P01 真实进程验证，main 独立 CI 通过后才标记 B2a 完成。Windows 本次只运行既有全套回归，不声称 Windows pktinfo 实现。P02.04 整体仍 in-progress。

依据：[IP_PKTINFO](https://man7.org/linux/man-pages/man2/IP_PKTINFO.2const.html)、[in_pktinfo](https://man7.org/linux/man-pages/man2/in_pktinfo.2type.html)、[recvmsg](https://man7.org/linux/man-pages/man2/recvmsg.2.html)、[cmsg](https://man7.org/linux/man-pages/man3/cmsg.3.html)。此会话直接通过 GitHub 提交、未在本机执行 Rust；证据使用 GitHub Actions。


### 8.8 P02.04B2a 验收与 B2b Windows 原生 Socket metadata

[PR #39](https://github.com/valuetodays/lanlink/pull/39) 已合并至 `d6edaa2a23ca095e9d5a3ec0ed257b84f1e7b44a`，[main CI #127](https://github.com/valuetodays/lanlink/actions/runs/51289353829) 双平台成功，[最终验收](https://github.com/valuetodays/lanlink/pull/39#issuecomment-7985982807)。Linux 原生 loopback 通过，真实 LAN 未验证。

B2b 新增 `lanlink-network::windows_udp::WindowsLoopbackUdp`（Windows x64 MSVC），与 Linux 对等但独立 ABI。std UdpSocket 持有 socket、关闭 broadcast，启用 IP_PKTINFO，通过 WSAIoctl/SIO_GET_EXTENSION_FUNCTION_POINTER 查询与 socket provider 对应的 WSARecvMsg、WSASendMsg 指针，校验返回长度和非空；同步非阻塞调用，编译期校验 WSABUF、WSAMSG、WSACMSGHDR/IN_PKTINFO 对齐和大小，无第三方依赖，不退回普通 send_to。入站使用 IN_PKTINFO.ipi_addr（真实目的 IPv4）与 ipi_ifindex（实际入站 index），结合本机端口及真实源 sockaddr；拒绝缺失、额外、截断或错误 metadata、越界源/目的/index，WSAEMSGSIZE 不交付部分数据。发送通过 IN_PKTINFO 指定本地地址及接口，发送点重新检查唯一、up、非广播 loopback 行及 opaque identity；仅允许 127.0.0.1，动态端口，单次调用，不重试。完整接收缓冲及协议字节数限制与 Linux 一致，资源由 Drop 释放。

新增 1 个合成 cmsg 负例单测、3 个真实 loopback 集成测试（双向原生收发、实际 metadata、零/最大合法 datagram、无数据、越界/广播/index/超限发送拒绝、重复绑定及释放、超限接收后恢复）。现有 Linux native 测试及全 workspace fmt/严格 Clippy/check/test/Release/P01 进程回归不变。直接通过 GitHub 提交，未本地运行 Rust；实际验收以精确 PR head 与合并后独立 main CI 为准。B2c 仍需单独处理真实授权、地址状态、路由与拓扑变化；不打开真实 LAN、广播、Daemon/CLI 网络入口，不声明 Windows 10/11 实机已验证。

依据：[WSARecvMsg](https://learn.microsoft.com/en-us/windows/win32/api/mswsock/nc-mswsock-lpfn_wsarecvmsg)、[WSASendMsg](https://learn.microsoft.com/en-us/windows/win32/api/winsock2/nf-winsock2-wsasendmsg)、[WSAMSG](https://learn.microsoft.com/en-us/windows/win32/api/ws2def/ns-ws2def-wsamsg)、[IN_PKTINFO](https://learn.microsoft.com/en-us/windows/win32/api/ws2ipdef/ns-ws2ipdef-in_pktinfo)。

### 8.9 P02.04B2b 验收与 B2c1 原生授权生命周期

[PR #40](https://github.com/valuetodays/lanlink/pull/40) 精确 head `0b2c69a97c3efc1cf1e64a98d132a73117f3dc2a`，[PR CI #129](https://github.com/valuetodays/lanlink/actions/runs/51290956418) 双平台 success；squash main `76687aacbda682de8454d9e5c06f87f09b42c093`，[main CI #130](https://github.com/valuetodays/lanlink/actions/runs/51291508945) 双平台 success，Windows 与 Linux 各 1 个单测 + 3 个真实 loopback 集成测试通过，[最终验收](https://github.com/valuetodays/lanlink/pull/40#issuecomment-7986320683)。

B2c 拆小：B2c1 原生快照授权生命周期及收发 scope 门禁；B2c2 只读 OS 地址状态/路由查询（Linux rtnetlink、Windows GetBestRoute2 等，先独立验证 ABI 和负例）；B2c3 scoped UDP 实际收发、OS 出站约束、调度集成和隔离测试。保持 P02.04 in-progress，P02.07 才进行维护者真实多机/LAN 验收。

B2c1 新增 `lanlink-network::authorization::NativeAuthorization`，公开 authorize 只读取真实 OS snapshot，复用 Core 的选网卡规则，默认无授权；暂额外限制选中接口仅有一个 IPv4 地址，拒绝不透明 adapter identity 跨 index 歧义，不接受用户提供的合成快照作为生产入口，不自动选网卡。完整快照（包含未选中网卡、所有 IPv4、prefix/index、状态、广播能力、opaque identity）按全字段排序后比较；重排不影响授权，任何观察到的变化或快照读取失败永久 revoke 当前实例。即使恢复原拓扑也不恢复权限，重新授权必须显式创建新实例。调用者也可以在路由故障、socket 故障或关闭时主动 revoke。没有记录或输出原始网卡 identity。

每次 check_ingress/check_action 都先刷新快照；入站复用 Core admit，出站必须与完整已选三元组匹配：ENTRY/EXIT 只允许该子网 directed broadcast:2425，ANSENTRY 只允许该子网非本机 host 和非零端口，ABSENCE 暂不产生，不接受全局广播、网络地址、其他子网或未选接口。此检查只验证 action 范围，不证明远端身份、action 来自调度器或时间新鲜性；不得缓存 action 跨 refresh 或实例。真实发送前必须结合实际 codec/调度约束、OS 地址状态、路由和出口约束。快照是点时观察，无法检测两次采样之间恢复的变化，也不原子绑定后续 socket 调用；不能声称已经解决路由变化竞态或真正的 LAN 隔离。B2c2/3 须明确这些边界及失败关闭策略，路由查询参考 [rtnetlink](https://man7.org/linux/man-pages/man7/rtnetlink.7.html) 和 [GetBestRoute2](https://learn.microsoft.com/en-us/windows/win32/api/netioapi/nf-netioapi-getbestroute2)。

验证：5 个合成单测覆盖空选择/无效整体选择、别名/身份歧义、模式/地址/端口约束、拓扑全字段变更/顺序无关、快照失败与 sticky revoke；1 个使用真实 OS snapshot 的双平台集成测试验证 localhost 禁止授权、空授权入/出站均拒绝及 revoke 后不能恢复。没有打开 LAN Socket，不改变网卡、路由、防火墙、Daemon/CLI 或 CI 矩阵，不在 CI 自动选择未知真实接口。按现有 workspace fmt/严格 Clippy/check/test/Release/实际 IPC 进程及产物回归，精确 PR head 与独立 main CI 成功后验收；此会话未本地运行 Rust。

### 8.10 P02.04B2c1 验收与 B2c2a Linux 原生地址状态和路由查询

[PR #41](https://github.com/valuetodays/lanlink/pull/41) 精确 head `51b47be1d1474edea28f8a3468d8f1095aabe0e8`，[PR CI #132](https://github.com/valuetodays/lanlink/actions/runs/51293881098) 两端成功；squash main `a87b908854258ed2980174742bda63d5068ed655`，[独立 main CI #133](https://github.com/valuetodays/lanlink/actions/runs/51294430689) 两端成功（5 单测 + 1 真实 snapshot 集成测试/平台），[最终验收](https://github.com/valuetodays/lanlink/pull/41#issuecomment-7986766986)。B2c2 拆为 B2c2a Linux、B2c2b Windows，随后 B2c3 scoped UDP。不同 OS 的 ABI 和路由语义独立验证，避免一次改动跨过真实通信边界。

B2c2a `lanlink-network::linux_route`（Linux x64 glibc）使用 AF_NETLINK/NETLINK_ROUTE，独立 FD，CLOEXEC、RAII、仅单播给 kernel（无 multicast subscription），只发 RTM_GETADDR dump 和 RTM_GETROUTE lookup，不改地址/路由，不发 IP 数据报。最小 FFI，不增加第三方依赖。每次请求独立 FD 与序号，校验源 sockaddr_nl 为 kernel、消息长度/对齐/序号/类型/多段状态、拆分 attribute 及重复关键字段；内核 errno 不吞掉，dump interrupted、datagram truncated、超量或意外响应拒绝整个结果。64 KiB 接收缓冲，最多 32 datagram、256 记录，收/发各 1s syscall timeout，2s 查询预算（非硬实时，单次系统调用可能跨过预算）；不自动 retry。

地址状态使用 RTM_GETADDR 的 IFA_LOCAL（不将可能为 P2P 目的的 IFA_ADDRESS 当本地），IFA_FLAGS 存在时优先于 8-bit header，检查 IFA_CACHEINFO 的 preferred/valid lifetime；拒绝缺失必要信息、异常 prefix/index、重复关键 attribute、preferred lifetime 大于 valid。preferred() 保守排除 secondary/optimistic/DADFAILED/deprecated/tentative 及任一 lifetime 为 0；不等同于网卡 Up 或授权。后续 B2c3 需将完整 snapshot/selection 与该结果组合，未知/缺失/过期/变化 fail closed。

RTM_GETROUTE 传显式 /32 source/destination 和 RTA_OIF；读取实际目的、出口 index、RTA_SRC、RTA_PREFSRC（分别保留，允许缺失）、gateway、route kind，标记 multipath/VIA/NEWDST/encap/nexthop object 等复杂路径。保留 local、unicast、broadcast、other 类型，不把 loopback local route 误作真实 on-link 验证。仅为点时查询结果：不是运行时 egress 绑定，不证明物理链路、实际 IP_PKTINFO 的 source/route 行为或所有 socket option、策略路由/flow selectors；不据此允许发送。B2c3 必须进一步明确哪些返回可接受、结合端口和 OS 强制约束及撤销策略；不能保证检索与发送原子性。

验证：4 个合成单测（IFA_LOCAL 与 peer、扩展 flags、寿命、坏地址、gateway/复杂路径、重复/缺失字段、截断/序号/interrupted dump/errno）；2 个真实本机内核集成测试（RTM_GETADDR 与 getifaddrs 的 localhost 三元组一致、preferred；RTM_GETROUTE 127.0.0.1 源和目的及显式 index、local 类型、无 gateway、非法 index）。不选真实 LAN 网卡、不发广播、不修改 Daemon/CLI/CI 矩阵或网络配置、不记录原始 IP/adapter 信息。Windows 只回归，B2c2b 尚未实施。本会话直接 GitHub 提交，未本地执行 Rust；以精确 PR head 和独立 main 双平台 CI 为准。

依据：[Linux rtnetlink](https://man7.org/linux/man-pages/man7/rtnetlink.7.html)、[rt-addr](https://docs.kernel.org/netlink/specs/rt-addr.html)、[rt-route](https://docs.kernel.org/netlink/specs/rt-route.html)、[if_addr.h](https://github.com/torvalds/linux/blob/master/include/uapi/linux/if_addr.h)。

### 8.11 P02.04B2c2a 验收与 B2c2b Windows 原生地址状态和路由查询

[PR #42](https://github.com/valuetodays/lanlink/pull/42) 精确 head `f373ae8b6515083be0c290533fd52b60e1e10257`，[PR CI #135](https://github.com/valuetodays/lanlink/actions/runs/51295975538) 双端 success；squash main `a9e933633ed47746bf9cd46efa025ab293dff1df`，[独立 main CI #136](https://github.com/valuetodays/lanlink/actions/runs/51296519954) 双端 success，Linux 新增 4 单测 + 2 真实 loopback 内核查询测试通过，[最终验收](https://github.com/valuetodays/lanlink/pull/42#issuecomment-7987097255)。Windows 当时仅回归。

B2c2b 新增 `lanlink-network::windows_route`（Windows x64 MSVC），通过 IP Helper `GetUnicastIpAddressEntry` 查询显式 snapshot selection 的 address/index，并校验返回 address/index/prefix 完整匹配、非零 LUID、合法 AF_INET/DAD/BOOLEAN/lifetime；不使用地址表指针、不以其他地址为回退。保留 DAD、SkipAsSource、ValidLifetime、PreferredLifetime，preferred() 只接受 Preferred、非 SkipAsSource 且两种 lifetime 非零、preferred <= valid。该状态不代替链路状态、NativeAuthorization 或实际路由。LUID 是不透明本机接口观测值，不持久化、不记录，后续需与同次 route 的 LUID/index 比较，不能独立证明身份。

`GetBestRoute2` 传显式 source/destination/index（InterfaceLuid=NULL，AddressSortOptions=0），保留实际 best source、index/LUID、DestinationPrefix/prefix length、IPv4 NextHop、Loopback、valid/preferred lifetime、metric/protocol/origin。Windows 返回匹配路由前缀而非 Linux 的 RTN 类型；校验网络前缀合法且覆盖目标，拒绝缺失/非法 family、非法 index/LUID、非法最佳源、组播/全局广播 next hop、异常 lifetime/BOOLEAN。允许保留 0 lifetime 供后续拒绝，不将 NextHop=0 单独等同于 LAN on-link（loopback 也可能为 0）；不把 route 查询结果视作出站绑定，也不自动用返回的不同 source/index 替换授权。B2c3 必须组合授权、地址状态、best source/index/LUID、route prefix/下一跳/生命周期、实际出口约束与撤销；快照到发包之间的竞态及复杂策略仍需处理。

最小 FFI、编译期 size/alignment/offset 断言（SOCKADDR_INET 28、IP_ADDRESS_PREFIX 32、MIB_UNICASTIPADDRESS_ROW 80、MIB_IPFORWARD_ROW2 104），原生 enum/BOOLEAN 用整数承载并校验。同步 IP Helper 调用只用固定大小初始化栈结构，无 caller-owned table 或 socket；不自行重试、保留原始 Win32 错误。API 没有此处可配置的单次 timeout，不声称与 Linux 2s 查询预算等价；B2c3 需考虑调度线程阻塞。无新第三方依赖，不改变现有网卡快照逻辑。

验证：4 个合成单测（DAD/SkipAsSource/lifetime、地址身份/前缀变化及非法字段、真实前缀与 best source/next hop 分离、非法 route prefix/family/BOOLEAN/Win32 status）；2 个实际 Windows IP Helper loopback 集成测试（与 snapshot 三元组一致，DAD/有效期、错误 prefix/index；实际 route index/LUID/best source/next hop 及非法输入）。Linux 保持既有回归；不选真实 LAN 网卡、不发广播、不改网卡、路由、防火墙、Daemon/CLI/CI 矩阵，未本地执行 Rust；以精确 PR head 与独立 main 双平台 CI 为准。P02.04 仍 in-progress。

依据：[GetUnicastIpAddressEntry](https://learn.microsoft.com/en-us/windows/win32/api/netioapi/nf-netioapi-getunicastipaddressentry)、[MIB_UNICASTIPADDRESS_ROW](https://learn.microsoft.com/en-us/windows/win32/api/netioapi/ns-netioapi-mib_unicastipaddress_row)、[GetBestRoute2](https://learn.microsoft.com/en-us/windows/win32/api/netioapi/nf-netioapi-getbestroute2)、[MIB_IPFORWARD_ROW2](https://learn.microsoft.com/en-us/windows/win32/api/netioapi/ns-netioapi-mib_ipforward_row2)、[IP_ADDRESS_PREFIX](https://learn.microsoft.com/en-us/windows/win32/api/netioapi/ns-netioapi-ip_address_prefix)。


### 8.12 P02.04B2c2b 验收与 B2c3a 原生出站预检

[PR #43](https://github.com/valuetodays/lanlink/pull/43) 精确 head `5fb7f5c9a536bed67ab0b2e1d2b9cbe349fcfc5e`，[PR CI #138](https://github.com/valuetodays/lanlink/actions/runs/51297922370) 双端成功；squash main `fa710e36600e083df1a0a7a7835747942d125d88`，[独立 main CI #139](https://github.com/valuetodays/lanlink/actions/runs/51298441237) 双端成功，Windows 4 新单测 + 2 实际 IP Helper loopback 集成测试均通过，[最终验收](https://github.com/valuetodays/lanlink/pull/43#issuecomment-7987386971)。

B2c3 分为 a 只读预检、b Linux scoped UDP、c Windows scoped UDP、d 调度/隔离集成。a 暂不开放 LAN socket：NativeAuthorization::preflight_action 先刷新完整 snapshot 并检查显式 scope，随后查询 OS 地址/路由、再次检查地址，最后刷新完整 snapshot。任何 native 查询失败或不满足保守条件永久撤销本次授权；scope 不合法则拒绝（沿用原有策略，若 snapshot 变化也撤销）。返回 Ok 仅表示本次连续观测符合条件，不能保存为长期发送许可。无新依赖、无重试、无地址/路由/防火墙修改。

- Linux：selected index 必须恰好一条 IPv4 地址状态且三元组完全匹配、preferred；ENTRY/EXIT 仅 RTN_BROADCAST，ANSENTRY 仅 RTN_UNICAST；目标/index 完全匹配，无 gateway、无复杂下一跳；RTA_SRC 与 RTA_PREFSRC 至少一个存在，所有存在的值均须等于显式源。若某内核缺少证据则拒绝，不猜测、不放宽。
- Windows：显式 address/index/prefix/Preferred、有效 lifetime；route 返回 index/LUID 与当前地址观测一致、best source 精确匹配、IPv4 next hop=0、非 loopback、route lifetime 有效；匹配前缀覆盖目标且不宽于已选子网（可为 /32）。第二次地址查询 LUID 仍须一致。Windows 没有 Linux RTN 类型，前缀检查不证明广播出口；LUID 只在此次观测中比较，不保证跨调用身份持续性。
- 两端均保留时序竞态：只读 route 查询不是实际 socket 出口绑定/flow lookup；不能保证物理 egress，查询间短暂变化可能未观察到，Windows 同步 API 无单次可配置 timeout。b/c 必须明确受 OS 约束的发送路径、源端口与实际 metadata、不允许失败后退回普通 send_to；d 才接入调度、撤销后清理与受控测试。若平台无法满足隔离要求，保持关闭，不以预检替代隔离。

测试：每平台 2 个合成 preflight 单测（地址/路由匹配与拒绝）、1 个共用授权撤销单测、1 个实际 native snapshot 空授权集成测试；既有 native loopback 查询、元数据 Socket、Daemon/CLI 全工作区回归。合成正例仅证明判断逻辑；没有真实 LAN 正例或发送、没有修改 CI 矩阵。实际执行以 PR 和 main CI 为准，未本地运行 Rust。P02.04 / P02 整体依然 in-progress，产品能力矩阵不升级。


### 8.13 P02.04B2c3a 验收与 B2c3b Linux scoped UDP

[PR #44](https://github.com/valuetodays/lanlink/pull/44) 精确 head `8c0b9cddcce16f43dd39a246441781a76b8ddf9c`，[PR CI #140](https://github.com/valuetodays/lanlink/actions/runs/51303132962) 双平台 success；squash main `7c15dfcc5edb0190ffc796537b2725f8b5525c62`，[main CI #141](https://github.com/valuetodays/lanlink/actions/runs/51303685580) 双平台 success，每平台 3 单测 + 1 native 空授权集成测试通过，[最终验收](https://github.com/valuetodays/lanlink/pull/44#issuecomment-7988201185)。

B2c3b：Linux x64 新增 LinuxScopedUdp，显式单个 InterfaceSelection、NativeAuthorization（不允许 loopback 或未知/歧义网卡），构造前后预检该子网 ENTRY 路由。私有原生 socket(AF_INET, SOCK_DGRAM|SOCK_NONBLOCK|SOCK_CLOEXEC)，OwnedFd 转 UdpSocket 保证每次失败释放。在 bind 端口之前设置 SOL_SOCKET/SO_BINDTOIFINDEX（Linux x86-64 UAPI 62），getsockopt 读回必须为同一非零 index；不使用名称解析，不回退到无设备限制的 socket。IP_PKTINFO 与 SO_BROADCAST 显式设置；为接收 directed broadcast，设备绑定完成后才 wildcard bind UDP/2425，无 REUSEADDR/REUSEPORT，端口冲突直接失败。LinuxLoopbackUdp 也复用这套私有创建及数据报 FFI，保留 localhost-only、动态端口、禁止广播条件。

发送：检查 action 属于本 socket selection 且完整 envelope 的 mode 匹配；每次验证 kernel 设备绑定、NativeAuthorization::preflight_action，再 sendmsg（IP_PKTINFO index 和显式 source，MSG_DONTROUTE 指定直接链路发送），源端口由上述唯一 socket 绑定决定；不允许任意 UDP/普通 send_to 回退。Linux ipi_ifindex 非零时接口 primary 地址可参与路由选择，因此前序只接受该接口唯一、preferred 地址。MSG_DONTROUTE 不等于重新验证地址或 FIB；在指定 oif 时内核可能直接按 on-link 处理，故保留预检与失败关闭。物理出口、桥/VLAN/VRF、策略及 NAT、接口 index 重用和变更竞态仍须在隔离环境确认；不能将 socket option 的成功读回等同于全部物理路径隔离。系统不支持选项、权限不足时返回 OS 错误，不自动提升权限/重新绑定/重试。

接收：单次非阻塞 recvmsg，校验完整 packet/control，并保留真实 ingress index、IP 头目的地址、来源地址与端口；NativeAuthorization 根据完整快照和 Core admit 拒绝未授权/self/off-subnet/非本地或定向广播目的。坏 metadata、超长报文消耗后拒绝，不自动撤销避免远端坏包造成授权丢失；scope 拒绝不交付；native snapshot/设备绑定/实际发送或接收 IO 错误永久 revoke 并立即关闭 FD。调用者显式 revoke 也关闭；以后不得重新使用。轮询前刷新完整 snapshot，无异步调度/自动重启，后续 d 需处理多接口全局撤销、预算、日志与取消。

依据：[Linux socket(7)](https://man7.org/linux/man-pages/man7/socket.7.html)、[Linux UAPI](https://github.com/torvalds/linux/blob/master/include/uapi/asm-generic/socket.h)、[kernel sock.c](https://github.com/torvalds/linux/blob/master/net/core/sock.c)、[in_pktinfo](https://man7.org/linux/man-pages/man2/in_pktinfo.2type.html)、[send(2)](https://man7.org/linux/man-pages/man2/send.2.html)、[kernel route.c](https://github.com/torvalds/linux/blob/master/net/ipv4/route.c)。

验证：新增 2 个实际 kernel socket 单测，仅用 loopback index、动态端口（设备绑定/读回、无效 index 拒绝、重复绑定、MSG_DONTROUTE 实际收发及 metadata；生产构造拒绝 localhost、撤销后端口释放）；新增 1 公开 API 集成测试（拒绝 localhost 与零 index）；原有 1 metadata 单测与 3 实际 loopback 集成回归；不发送 LAN 报文、不选 runner 非 loopback 接口、不更改系统配置/CI 矩阵；Windows 仅回归。Linux adapter 未接入 Daemon 或 CLI；正式 LAN 正向与跨网卡隔离、固定端口多接口同绑尚未验证，后续 d/P02.07 必须测试后才开启产品通信。未在此会话本地执行 Rust，实际证据以精确 PR head 及独立 main CI 为准。


### 8.14 P02.04B2c3b 验收与 B2c3c Windows scoped UDP

[PR #45](https://github.com/valuetodays/lanlink/pull/45) 精确 head `beea0d7fa0100b3debaf3b5165c1ac490d9c4920`，[PR CI #144](https://github.com/valuetodays/lanlink/actions/runs/51305952983) 双平台 success；squash main `0d2cd62f6e335b7cf153b76b7a3abb390928f5fd`，[main CI #145](https://github.com/valuetodays/lanlink/actions/runs/51306478223) 双平台 success，Linux 2 新实际 kernel socket 单测 + 1 public API 集成测试及既有回归通过；#142 rustfmt、#143 FFI ABI 声明不一致已修复，[最终验收](https://github.com/valuetodays/lanlink/pull/45#issuecomment-7988642990)。

B2c3c Windows x64 MSVC 单接口 candidate：使用显式 NativeAuthorization，构造前后预检 ENTRY，Winsock 2.2 startup 引用由 RAII 配对 cleanup，WSASocketW 非继承 IPv4 UDP handle 交给 UdpSocket 所有。先设置 SO_EXCLUSIVEADDRUSE、IP_IFLIST + IP_ADD_IFLIST（host IF_INDEX）、IP_UNICAST_IF（set network order、get host order，限制 24-bit index）、IP_TTL=1、IP_PKTINFO、SO_BROADCAST、非阻塞，再 bind wildcard UDP/2425 并读回选项，缺失或不匹配/权限/端口冲突直接失败。IP_GET_IFLIST 必须恰好一个 index；不接受其他接口。Windows IP_IFLIST 限制接收而非发送，IP_UNICAST_IF 指定默认出站而非独立广播证明；WSASendMsg 仍为每个 datagram 设置明确 IN_PKTINFO 源和 index，并结合前序路由/地址预检。TTL=1 仅减少经路由器转发范围，不证明链路或物理出口。无普通 send_to 回退，无权限提升、重试或系统配置修改。

接收使用完整 WSARecvMsg metadata 与 Core scope，坏包拒绝且不撤销；native 查询/option/IO 失败永久 revoke 并立即关闭 socket；显式 revoke 一样。沿用现有 loopback 层 ABI/完整 datagram 检查，公共 LAN adapter 拒绝 localhost 和未知选择。Windows 的 exclusive wildcard bind 禁止第二个同端口 socket，即使网卡不同，因此不复制 Linux 按设备分别绑定方案；d 阶段必须采用 Windows 单所有者 socket 与显式集合方案或保守拒绝多选，不能开启端口复用来绕过。IFLIST Windows 10 1803 起支持（早于指定最低版本时 fail closed）；真实 LAN 正向、IP_PKTINFO directed broadcast 是否严格按指定接口、物理出口与变更竞态、多网卡及权限待隔离/维护者验收。当前不接入 Daemon/CLI、不自动发包，保持关闭。

验证计划：2 个实际 Winsock loopback 动态端口单测（options 读回、独占冲突、实际 metadata 收发、撤销后端口释放），1 个 public API 负例集成测试，既有 loopback/全 workspace/CLI/Daemon/IPC 双平台回归；不选择非 loopback 网卡，不发 LAN 广播，不更改 CI 矩阵。实际证据以 PR 和独立 main CI 为准；本会话不本地跑 Rust。

依据：[IPPROTO_IP](https://learn.microsoft.com/en-us/windows/win32/winsock/ipproto-ip-socket-options)、[IN_PKTINFO](https://learn.microsoft.com/en-us/windows/win32/api/ws2ipdef/ns-ws2ipdef-in_pktinfo)、[WSASendMsg](https://learn.microsoft.com/en-us/windows/win32/api/winsock2/nf-winsock2-wsasendmsg)、[SO_EXCLUSIVEADDRUSE](https://learn.microsoft.com/en-us/windows/win32/winsock/so-exclusiveaddruse)、[WSADATA](https://learn.microsoft.com/en-us/windows/win32/api/winsock/ns-winsock-wsadata)。


### 8.15 P02.04B2c3c 验收与 B2c3d1 单接口发现调度会话

[PR #46](https://github.com/valuetodays/lanlink/pull/46) 精确 head `089e42bfcdb0bd04f4f988da2c3a73a076650144`，[PR CI #147](https://github.com/valuetodays/lanlink/actions/runs/51312105424) 双平台 success；squash main `6806ddc27267becc9deab6534f05a4f476bfebb4`，[main CI #148](https://github.com/valuetodays/lanlink/actions/runs/51312620693) 双平台 success，[最终验收](https://github.com/valuetodays/lanlink/pull/46#issuecomment-7989604314)。#146 rustfmt 失败已修复；Windows 实际 loopback socket 证据不等于 LAN 证据。

D 分为 d1 调度会话与 d2 隔离验证。d1 新增同步 caller-driven DiscoverySession，将 Core DiscoveryScheduler 和同一原生授权实例的 scope 连接到现有 Linux/WindowsScopedUdp。两端统一仅支持一个显式 interface，空/多选、无效 identity/耗尽序列先于 bind 拒绝；不自动选网卡、重新授权或开启端口复用。Windows 单所有者端口限制尚未解决。调用方提供 elapsed monotonic time 和 packet seed；身份仅为受限字节头、无扩展、不声明 UTF8 等可选能力，不保证跨重启序列唯一。仅由 Scheduler 产生 ENTRY/ANSENTRY/EXIT，逐包递增序列、无缓存重试和溢出回绕；真实 scope 与预检仍由 adapter 执行。

每次 poll 先推进过期/ENTRY（30s，晚到不补发），再最多 32 次 native receive；坏 metadata 未撤销时继续，scope 丢弃或无数据均结束本轮，下一轮再处理；Core 丢弃 malformed／duplicate／未授权内容并限制 ANSENTRY。预算限制调用次数而非真实耗时；同步系统查询仍可能阻塞，尚不具备 Daemon 的取消时限。返回本轮 peer changes，peers() 为当前有界、未认证观察；任何 terminal error（包括 native 撤销、发送错误、时钟回退、序列耗尽）立即 revoke/关闭并丢弃整张表，不发 EXIT，丢弃部分 changes；调用方必须清除旧缓存。显式 stop 尝试一次 EXIT 后关闭（无论结果），abort/Drop 只关闭不发送；无自动恢复。无额外日志（不记录身份、IP 或报文），产品日志/稳定 IPC 错误及取消由后续集成定义。

验证计划：6 个会话单测（合成 transport：ENTRY/ANSENTRY/重复/过期/EXIT、32 次预算/坏 metadata、接收异常、发送异常/时间回退/stop 失败、abort/序列耗尽、无效构造）及 1 个公开 API 实际 native loopback selection 拒绝集成测试；两平台既有真实 Socket/CLI IPC/Daemon 测试回归。未本地运行 Rust，不发送 LAN 广播、不修改 runner 网卡/路由/防火墙、不启用 Daemon/CLI LAN 入口。d2 需独立隔离环境证明真实单接口正向发现、跨接口负例、撤销和端口释放；真实 Windows 10 验收仍延期。保持 P02.04 in-progress，能力矩阵不升级。


### 8.16 P02.04B2c3d1 验收与 B2c3d2a Linux 虚拟链路隔离验证

[PR #47](https://github.com/valuetodays/lanlink/pull/47) 精确 head `2607b9defd4f19de54e177def605cdd421263a77`，[PR CI #149](https://github.com/valuetodays/lanlink/actions/runs/51314121825) 双端 success；squash main `81f9e8f663334026b195dc95bbd5a207cc4f7b8d`，[独立 main CI #150](https://github.com/valuetodays/lanlink/actions/runs/51314717914) 双端 success，每端 6 个新增会话单测 + 1 个实际原生 loopback 拒绝用例通过，[最终验收](https://github.com/valuetodays/lanlink/pull/47#issuecomment-7989930649)。

d2 分 Linux d2a、Windows d2b。d2a 假设：在隔离的 Linux 内核虚拟链路上，正式单接口 DiscoverySession 应真实发出定向 ENTRY/EXIT、观察合法 peer 并发送 ANSENTRY，不应接受第二条链路的报文或向它发送；拓扑变化须清空观察、关闭端口、禁止隐式恢复。不同于合成 transport 或 loopback；不等同物理设备、Windows 或飞秋互通。

测试拓扑：新建 user + network namespace，无默认路由、仅 loopback 与两对 veth；每对对端在各自独立 netns（进程生命周期管理），仅使用文档专用合成地址 192.0.2.1/24 ↔ 192.0.2.2/24、198.51.100.1/24 ↔ 198.51.100.2/24。选前者，拒后者；UDP/2425 只在隔离 namespace，固定端口不影响宿主。Rust example 调用正式 DiscoverySession，worker 通过 stdin/stdout 握手，Python stdlib UDP 对端校验实际 IP、端口与 envelope；第二链路 AF_PACKET 仅匹配合成刺激，不保存帧。观察到负例刺激后检验设备表及未授权对端在有限观察窗口无收到报文。stop 验证 EXIT 与原进程仍存活时新会话重绑；新会话先发现 peer，再将 selected veth down，检查 peer 表失效；恢复 link 后旧实例仍拒绝 poll，检查无继续发包，新的显式 bind 成功。无生产代码、Daemon/CLI、真实网卡、系统防火墙修改。

执行（Linux x64，需要 unshare、iproute2、Python 3、内核支持 user/network namespace、veth、AF_PACKET；不使用 sudo/不放宽宿主设置）：

```bash
cargo build -p lanlink-network --example isolated_discovery --locked
python3 tools/p02-04/verify-linux-isolation.py target/debug/examples/isolated_discovery
```

必需 Ubuntu job 增加隔离验证步骤（现有 job 名、runner、权限、Ruleset 不变）；Windows 仍执行原有完整回归，不执行 Linux fixture。新 user/net namespace 初始接口/路由检查、拒绝宿主 namespace、只创建虚拟接口；各命令及等待有界、40s 总预算、私有进程组清理，不连接公网、不记录原始包；若环境不支持则失败而非跳过或回退到宿主。测试 example 不进入正式产品归档。实际执行证据以精确 PR head 与独立 main CI 为准，未本地运行。d2b 需设计 Windows 隔离拓扑；物理出站、复杂路由/NAT/竞态等仍需后续实机；P02.04 保持 in-progress，不提升产品能力矩阵。


### 8.17 P02.04B2c3d2a 验收与 d2b1 Windows 私有实验 fixture

[PR #48](https://github.com/valuetodays/lanlink/pull/48) 精确 head `ebd7cb6616f1970c7c44ce6b2ccebba2a2070576`，[PR CI #151](https://github.com/valuetodays/lanlink/actions/runs/51316233838) 双平台 success；squash main `936f8b397f9a7cb007ba873fe8ee147bb6819646`，[main CI #152](https://github.com/valuetodays/lanlink/actions/runs/51316795796) 双端 success。真实 Linux veth 四组 PASS，PR 2.219s/main 2.220s，exit=0，[最终验收](https://github.com/valuetodays/lanlink/pull/48#issuecomment-7990243605)。Windows 仅常规回归。

Windows 选择独立三 guest 私有网络：GitHub-hosted runner 的嵌套虚拟化不受官方支持，Docker Windows 默认 NAT 有宿主/外联路由，transparent 会连接物理网，均不能直接视为无外联隔离。Hyper-V Private switch 仅 guest 间连通，无宿主管理 vNIC；可使用同等可审计的其他 hypervisor 内部网络。参考 [GitHub-hosted runners](https://docs.github.com/en/actions/concepts/runners/github-hosted-runners)、[Windows 容器网络驱动](https://learn.microsoft.com/en-us/virtualization/windowscontainers/container-networking/network-drivers-topologies)、[Hyper-V networking](https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/plan/plan-hyper-v-networking-in-windows-server)。

d2b1 不在普通 runner 创建/配置网络、安装 Hyper-V、启动 Docker 或发 LAN 报文。新增只读 Windows 能力探测（Hyper-V feature、VM/switch cmdlet、vmms 状态、Docker CLI presence；不输出网卡/地址/主机身份），能力 presence 不构成 private lab 证据。CI 双端新增 3 组 Python fixture 单测（严格地址清单、报文与来源、控制行上限和 EOF）；Windows 实际构建 example 并证明未显式 opt-in 时拒绝，Linux 原有 veth 回归，保留双端必需 gate。无新 Rust 或 Python 外部依赖。

实际隔离工具 `tools/p02-04/verify-windows-isolation.py`：控制端 Windows x64 guest 与两个 Ubuntu guest 各在独立 Private switch 上，仅合成地址 192.0.2.1/24 ↔ 192.0.2.2/24、198.51.100.1/24 ↔ 198.51.100.2/24，无 NAT、网关、桥接、外联网卡、路由转发或其他 IPv4 地址；严禁在真实办公网络运行。故障前先从 hypervisor 确认 switch 类型和全部 guest NIC 连接关系，IP 清单和无默认路由不能单独证明物理隔离。客机已有防火墙必须仅允许此实验链路的 UDP/2425 与控制 TCP/2426；工具不改变防火墙、网卡、路由、服务或权限，不公开控制端口，不下载或暴露实际数据。控制协议不认证，仅用于完全离线、独占临时 guest，限制固定合成源地址、行长度、超时和命令集合；不得用于产品。

在断开外网前准备同一精确 commit 的 Rust example、Python 文件（需要 Python 3，Rust 仅构建机）；离线后启动两个 peer，再在 Windows guest 执行。三个终端分别：

```bash
# Ubuntu guest on allowed private switch
python3 tools/p02-04/verify-windows-isolation.py --private-lab --peer allowed
# Ubuntu guest on excluded private switch
python3 tools/p02-04/verify-windows-isolation.py --private-lab --peer excluded
```

```powershell
# Windows isolated guest; example built beforehand
python tools/p02-04/verify-windows-isolation.py --private-lab --controller target/debug/examples/isolated_discovery.exe
```

预期四组 PASS：先无 scope 的独占 UDP baseline 证明 excluded 侧真实可达，再关闭 baseline 后启动 scoped session；正向 ENTRY/ANSENTRY、来源端口和唯一 allowed peer；excluded 发同样合成报文，有限窗口内不观察/应答；EXIT、旧进程保持存活时重绑；abort 不发 EXIT、sticky refusal、再重绑。负例 baseline 不是对 restricted socket 同时抓包的证据，d2b2 仍需 hypervisor guest 链路监测确认实际刺激到达与无泄漏，且另外测试 selected NIC 断开/恢复导致已有 peer 清空、sticky revocation、新显式 bind；当前自动脚本只验证显式 abort，不把它冒充拓扑撤销。可使用 example 的 stdin poll/stop/abort/quit 进行受控故障，不能在普通 CI 修改真实网卡。所有新工具未实际执行 LAN 场景；CI 仅验证单测/拒绝/能力探测及既有回归。等待独立私有拓扑，保持 P02.04 in-progress，产品入口关闭，Win10 实机延期。不得将 Windows Server CI 当作 Win11 实机证据。


### 8.18 P02.04B2c3d2b1 验收与 d2b2a Windows Hyper-V 私有拓扑实验

[PR #49](https://github.com/valuetodays/lanlink/pull/49) 精确 head `44a5f30cb144c6a3c74023b268e18c7790eb6dfa`，[PR CI #154](https://github.com/valuetodays/lanlink/actions/runs/51328164354) 双端 success（#153 rustfmt 已修复）；squash main `e076b77f195ca2f0075345cf36e265bb03c8a43c`，[独立 main CI #155](https://github.com/valuetodays/lanlink/actions/runs/51328788732) 双端 success。Windows 两次只读探测均显示 Hyper-V feature、VM/switch cmdlet、Docker CLI 可用，vmms Running，private_lab_proven=false；3 组 fixture 单测、真实 opt-in 拒绝及 Linux veth 回归通过。[最终验收](https://github.com/valuetodays/lanlink/pull/49#issuecomment-7992113297)。

d2b2a 先实测实际 hosted runner 能否创建两个独立 Private switch 并启动三台嵌套 VM；不直接获取、复制或启动未经确认的 OS 镜像，也不将 Docker NAT 视为隔离。实验使用三个 Gen2 无 VHD/无 DVD 镜像、各 256 MiB/1 vCPU、静态内存、UUID 命名临时 guest；controller 两条虚拟链路，两 peer 各一条。只创建 Private switch，不创建 Internal/External/NAT/宿主 vNIC，不绑定或改变物理接口、不更改防火墙/路由，不使用真实身份或 IP。由于无 guest OS，可能出现仅限 Private switch 的固件启动流量，不发送 LanLink 数据。检查 2 个 Private switch、4 个虚拟接口的精确连接关系、无管理 OS vNIC、无额外 guest、无磁盘/启动介质；三 VM 同时 Running 后仅对 controller 的 selected 虚拟接口断开并恢复，验证 excluded 连接未变；最终只删除本次唯一命名资源与临时目录，核对无残留。若创建、启动、断开或清理失败，显式失败并保留 stage/category/HResult，不降级到常规网卡。5 分钟 job 界限（VM 状态等待 20s）；异常终止时 finally 清理尽力而为，hosted 临时 VM 生命周期是最终边界。

执行：`tools/p02-04/probe-hyperv-private-topology.ps1 -HostedExperiment`，仅在显式授权的 disposable GitHub-hosted Windows CI 环境运行。独立路径触发/手工触发 workflow `.github/workflows/windows-private-topology-experiment.yml`（windows-2022、只读 contents、不保留 checkout 凭证，同 repo PR，timeout 5min），不改原 Toolchain 双必需状态、规则、产物或生产代码；嵌套虚拟化不受官方保证，所以实验单独报告红绿而非作为稳定产品 gate，也不以原 gate 绿替代实验。技术依据：[New-VM -NoVHD](https://learn.microsoft.com/en-us/powershell/module/hyper-v/new-vm?view=windowsserver2022-ps)、[Private switch](https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/get-started/create-a-virtual-switch-for-hyper-v-virtual-machines)、[Disconnect-VMNetworkAdapter](https://learn.microsoft.com/en-us/powershell/module/hyper-v/disconnect-vmnetworkadapter)、[Hosted runner](https://docs.github.com/en/actions/concepts/runners/github-hosted-runners)。

验收界限：即使全部拓扑/固件状态 PASS，仍为 `guest_os_booted=false`、`lan_test_executed=false`，不能证明 Windows IP_PKTINFO、UDP 正负例或拓扑触发会话撤销；d2b2b 需可用、合法、可追溯的 Windows/Ubuntu 私有 guest 系统及离线传输测试。无可用镜像/资源时留待维护者集中验收，不开启产品 LAN、不扩展 Win10 实机范围。实际 PR 与 main CI/实验结果待执行后记录。


### 8.19 P02.04B2c3d2b2a 验收与 d2b2b Ubuntu 来宾启动资格实验

[PR #50](https://github.com/valuetodays/lanlink/pull/50) 已合并；main `c48de9b0d3df2c823d7b389f4a8bfb5e581de46a`，[main CI #157](https://github.com/valuetodays/lanlink/actions/runs/51331229813) 双端 success，[独立 Hyper-V topology #2](https://github.com/valuetodays/lanlink/actions/runs/51331229801) success（16s），[最终验收](https://github.com/valuetodays/lanlink/pull/50#issuecomment-7992475135)。实际仅验证三台无盘固件 VM、两个 Private switch、断开/恢复及清理；没有启动来宾系统或发送 UDP。

d2b2b 分开验证镜像资格与实际 OS/UDP。首先使用 Canonical 官方、有日期的 [Ubuntu Minimal 24.04 amd64 云镜像](https://cloud-images.ubuntu.com/minimal/releases/noble/release-20261211/)；Ubuntu 24.04 标准 runner 安装发行版签名的 ubuntu-cloudimage-keyring、qemu-utils、genisoimage，先验证签名校验和清单及精确镜像 SHA256，再转换独立动态 VHDX（拒绝 backing file，虚拟容量上限 16GiB，动态文件上限 2GiB）。NoCloud seed 不含凭证、无包更新与网络配置，运行时确认 Linux/24.04 与仅 loopback，向 COM1 写入当前运行 ID/attempt 的固定合成标记。两份媒体的 SHA256 随同单次运行 artifact 传输（保留 1 天，不是产品产物，固定 action SHA）；Windows 下载后重新核验精确文件集及摘要。

独立 workflow `.github/workflows/windows-ubuntu-guest-experiment.yml`，不改变 required Toolchain 双平台门禁。仅同仓 PR、main path 触发或手动触发；Windows 2022 hosted runner 读取可用 RAM/磁盘并检查边界；创建本次唯一命名的 Gen2 guest（1GiB、1 vCPU，无 NIC，Secure Boot 仅实验 guest 关闭），从 VHDX 启动、DVD 附加 NoCloud seed。在有界 named pipe 等待中只匹配实际运行时产生的标记；不输出原始串口、主机身份或地址。失败显式退出，finally 删除唯一 VM 与介质；未达标不以拓扑固件状态冒充 OS 启动。宿主不更改网络、防火墙或路由，不启动 LAN、Daemon、CLI、不增加付费 runner。CI 验证工具本身及实际启动，尚未执行的结果不得记为 verified。

[Microsoft Windows Server 2022 Evaluation](https://www.microsoft.com/en-us/evalcenter/evaluate-windows-server-2022) 提供注册后的评估介质、有时限与激活要求；不替维护者注册、接受许可、复制 hosted OS 或获取来源不明确的 Windows 镜像。[标准 hosted runner 规格](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) 与 [Windows Server 系统要求](https://learn.microsoft.com/en-us/windows-server/get-started/hardware-requirements) 还需结合实际剩余资源判断，不能假设可同时启动三个完整系统。此 PR 不准备 Windows 镜像，不进行任何 UDP 测试；即使 Ubuntu 启动成功，Windows 私有隔离 UDP、链路撤销、Win11 实机与真实 LAN 均未验证。P02.04 保持 in-progress，能力矩阵和产品范围不变。

第一次 PR #51 实验：[run #1](https://github.com/valuetodays/lanlink/actions/runs/51333822484)，head `775df8adb9672c2834f0cc7b36ac871e93842970`。prepare success，Canonical key `D2EB44626FDDC30B513D5BB71A5D6C4C7DB87C81` 签名、镜像摘要、上传/下载 ZIP 摘要、两个介质摘要都通过；实际 Windows host free RAM 13630 MiB、disk 224311 MiB，Gen2 无 NIC guest 创建通过。串口运行时证明未取得（guest_boot RuntimeException，23.237s exit=1）；清理通过，ubuntu_guest_os_booted=false。此结果不证明 OS 未启动，只证明当前观测未达到验收；复测区分启动、pipe connect、pipe read/EOF，输出有界计数、内核/cloud-init 文本出现布尔值和 VM 心跳而非原始串口内容，并将 seed 运行时标记独立成行。仍要求完整标记才可 PASS。


第二次诊断及最终复测：[run #2](https://github.com/valuetodays/lanlink/actions/runs/51334236266)、[run #4](https://github.com/valuetodays/lanlink/actions/runs/51334311152) 均在读到 30054 bytes 后 EOF，出现 Linux kernel 文字，未出现 cloud-init，VM Running/Heartbeat NoContact；最终 run #4 26.221s exit=1，清理成功，head `c1900cce9ad722a2dc50d728b518585338778c45` [双端必需 CI #161](https://github.com/valuetodays/lanlink/actions/runs/51334311194) success。故未合并，不能断定镜像损坏、无法启动或客机已可用（[诊断记录](https://github.com/valuetodays/lanlink/pull/51#issuecomment-7992950765)）。

下一轮鉴别实验：同一次 prepare 的精确 VHDX/NoCloud ISO，在标准 Ubuntu 24.04 hosted runner、发行版签名 qemu-system-x86/ovmf 下独立执行 QEMU TCG UEFI（参考 [QEMU invocation](https://www.qemu.org/docs/master/system/invocation.html)）。使用临时 qcow2 overlay、独立 OVMF vars、无 NIC、无 monitor/display、1GiB RAM/2 vCPU；验证精确三文件与 SHA256，启动只读源媒体，最多 240 秒/4MiB 串口，在每次轮询只观测完整 nonce 合成运行时独立行；不输出或归档原始串口，停止进程、删除 overlay，重新校验原媒体不变。3 组单测覆盖完整/不完整标记、命令回显和媒体摘要错误。自测独立；实际启动脚本明确 opt-in hosted 环境约束。QEMU 与 Hyper-V 为不同独立实验 job，原 required Toolchain 不变；QEMU PASS 只能证明相同介质在另一虚拟硬件可启动，不能替代 Hyper-V 或 UDP 验收。

Hyper-V 同时在原 180 秒/4MiB 界限内对 EOF/pipe IO 断连尝试重连（最多 12 次，每次 connect 最多 10s，500ms 间隔，接续流重置 tail），仅输出标记、内核、panic、root wait、initramfs、systemd、cloud-init/NoCloud 等布尔值和计数；完整独立运行时行才算通过。即使观察到 panic/root wait 等也仅是排查线索，不把字符串存在当成充分因果结论。两边仍不得连接 guest NIC、发送 UDP、启用产品 LAN、扩展 Win10 或增加付费 runner。实际结果见 PR #51，若失败继续保留 PR 不合并。


第二轮实际证据：[实验 #8](https://github.com/valuetodays/lanlink/actions/runs/51336910198)，head `a81bd312523b3c1b63eefa465b54aabee5d6efe1`，[必需 CI #165](https://github.com/valuetodays/lanlink/actions/runs/51336910181) 双平台 success。prepare 与 QEMU 三组单测通过；Hyper-V 60521 bytes/timeout/两次连接一次断开、Running/NoContact、kernel/panic 文本=true、systemd/cloud-init/NoCloud=false，189.934s exit=1，清理成功。QEMU 52077 bytes/timeout、kernel/systemd=true、panic/cloud-init/NoCloud=false，240.199s exit=1，进程/overlay 清理及原介质摘要不变；[实验 #7](https://github.com/valuetodays/lanlink/actions/runs/51336827388) 相同阶段失败。未获得完整来宾运行时 marker；[最终记录](https://github.com/valuetodays/lanlink/pull/51#issuecomment-7993463632)，不合并。

第三轮先作静态鉴别，保持相同官方、日期固定的镜像与原 seed 语义，无来宾系统变更。QCOW2/VHDX 均采用显式格式、比较虚拟长度与 [qemu-img compare](https://www.qemu.org/docs/master/tools/qemu-img.html) 逻辑数据而非分配布局；不一致时拒绝上传。新增 `inspect-ubuntu-media.py`（2 组单测：GPT 范围及重叠、内核配置/模块名精确识别）只在授权 hosted Linux CI 中运行。转换 VHDX 为临时稀疏 raw（16GiB 上限），用 [sfdisk JSON](https://manpages.ubuntu.com/manpages/noble/man8/sfdisk.8.html) 校验 GPT 范围/数量/重叠；blkid 在指定偏移只读检测 ext 文件系统，逐一提取临时 sparse partition（非 loop device，不 mount，不加载宿主 nbd）。[debugfs](https://manpages.ubuntu.com/manpages/jammy/man8/debugfs.8.html) 未使用写模式，查找唯一 root、cloud-init 二进制与禁用标志、boot kernel/config/initrd；仅输出版本、白名单 kernel CONFIG flags 与 [lsinitramfs](https://manpages.ubuntu.com/manpages/noble/man8/lsinitramfs.8.html) 模块存在布尔值（模块可内建，未列出不必然缺驱动）。临时文件在完成/异常时清理；不能找到 root/kernel 时显式失败，不冒充通过。先在 genisoimage 生成后用 isoinfo 验证 CIDATA 卷标、三文件精确列表及逐文件字节相等，验证 YAML 预期结构/nonce/配置和 shell -n，不执行 guest 命令或验证完整 cloud-init schema。QEMU 和 Hyper-V 增加固定串口分类（VFS/root/unknown-block、init、OOM、Hyper-V 驱动、systemd 等待/失败、cloud-init），不输出原始日志；分类文本仅线索，继续以完整 marker 为 PASS。无产品入口、真实 LAN、guest NIC、Windows 镜像、付费 runner 或 Win10 扩展。后续按实际静态与运行结果决定修复，不盲目延长等待或更换镜像。


第三轮实际证据：head `aa1d93b24f59c4888e597986b1dd818f66d77873`，[CI #171](https://github.com/valuetodays/lanlink/actions/runs/51340627904) 双平台 success；[实验 #14](https://github.com/valuetodays/lanlink/actions/runs/51340627772) prepare success，两个启动 job failure。Canonical 签名、QCOW2/VHDX 虚拟长度和逻辑数据一致、2 组静态单测、CIDATA 内容均 PASS；GPT 4 分区、3758096384 bytes、1 root/2 ext/1 kernel，`6.8.0-155-generic config_hyperv=m config_hyperv_storage=m config_hyperv_utils=m config_scsi=y config_blk_dev_sd=y config_virtio_blk=y initrd_present=false`，cloud-init binary 存在且未发现 disabled 文件。仅指未找到匹配版本 initrd，非证明没有其他 initrd。Hyper-V 65767 bytes/timeout/2 connect/1 disconnect、Running/NoContact、kernel/panic/VFS/unknown-block=true、storvsc/vmbus/systemd/cloud-init=false，190.368s exit=1，清理 PASS；QEMU 52078 bytes/timeout、kernel/systemd=true、panic/VFS/unknown-block/cloud-init/NoCloud 均 false，240.181s exit=1，3 组单测与清理 PASS。VFS 不能挂载根文件系统证据与模块/initrd 静态线索吻合，但不能证明已穷尽所有根因。[实际最终记录](https://github.com/valuetodays/lanlink/pull/51#issuecomment-7994075053)。#13 新增 seed 卷标检查引号错误已在 #14 修正。两边完整 runtime marker false，未执行 Windows guest/UDP，不合并。

第四轮采用 [Canonical 官方 Standard Ubuntu Server 24.04 固定 20261213](https://cloud-images.ubuntu.com/releases/noble/release-20261213/) 的 amd64 QCOW2，官方 manifest 含同一 generic 内核版本及 initramfs-tools。不是随意更换版本：此前 VFS/unknown-block 与内核存储模块证据指向 early boot 路径；参考 [Microsoft Hyper-V 存储驱动排查](https://learn.microsoft.com/en-us/troubleshoot/azure/virtual-machines/linux/troubleshoot-lis-driver-issues-on-linux-vms)。沿用 Canonical 发行版 keyring 验证签名及镜像 SHA256、2GiB 动态 VHDX/16GiB 虚拟盘边界、逻辑数据比较、原 seed/运行时 nonce、相同无 NIC 启动方式与时间预算。静态检查新增 `--require-hyperv-storage` 与单测：当前发现的每个 kernel 的 HYPERV/VMBus、HYPERV_STORAGE、SCSI 与 BLK_DEV_SD 必须各自内建，或对应模块确实存在于该版本 initrd（hv_vmbus/hv_storvsc/scsi_mod/sd_mod），否则拒绝上传启动介质，不将模块存在冒充已加载或 GRUB 实际使用。新镜像不改任何系统文件，无自动回退 Minimal、不启用网络/UDP、不增加付费 runner、不变更产品 CI gate。由实际运行确认 root mount、systemd、cloud-init 与完整运行时 marker，若未达标保留实验与原因。

### 8.20 d2b2b 启动验收不稳定：先测量，再修复（2026-12-24）

[PR #51](https://github.com/valuetodays/lanlink/pull/51) 精确 head `3fde9421769d4b5dee54aeac66d939a4f793d5df`，[必需 CI #175](https://github.com/valuetodays/lanlink/actions/runs/51343718534) 与 [实验 #18](https://github.com/valuetodays/lanlink/actions/runs/51343718541) 均成功，已 squash 到 main `3a00953fd8b158349c4ef7ec118698358b102179`；[main CI #176](https://github.com/valuetodays/lanlink/actions/runs/51345149631) 双端 success，但 [独立 main 实验 #19](https://github.com/valuetodays/lanlink/actions/runs/51345149814) prepare success、QEMU/Hyper-V 均 failure。两次 workflow、prepare 和两个启动脚本 blob 相同；固定镜像签名、逻辑扇区比较、静态检查、介质下载校验及资源清理均成功。

| 实验 | QEMU (240s 读取预算) | Hyper-V (180s 读取预算) |
| --- | --- | --- |
| #18 | marker，238.218s 总启动实验耗时 | marker，COM1 连接到观测约 179.724s，脚本总耗时 189.065s |
| #19 | timeout，240.285s 总启动实验耗时 | timeout，脚本总耗时 195.440s |

两次均观察到 kernel/systemd/cloud-init 字符串及 systemd_failed_text=true、nocloud_text=false；#19 无 panic/VFS/unknown-block 字符串。布尔值不是具体服务成功或失败的证明。#18 成功紧靠截止时间；#19 未获得完整运行时 marker，不能宣称重复通过。Runner 已实际执行 job，失败为实验 exit 1，而非计算额度阻断。P02.04 仍 in-progress，未验证 Windows guest/UDP/真实 LAN。

假设：无 NIC 的 Ubuntu 在 boot 过程中等待网络或其他服务，且 cloud-init 最终运行时标记受阶段依赖约束。参考 [systemd-networkd-wait-online 默认 120 秒](https://www.freedesktop.org/software/systemd/man/256/systemd-networkd-wait-online.service.html)。该文档仅说明机制，尚未证明本镜像具体延迟。

第一轮仅增加宿主观测，不修改 guest、镜像、seed、启动参数、超时、原有完整 nonce 验收或清理。两个探针共享固定 JSON stage 正则白名单（kernel/systemd、network-online、wait-online 开始/完成/失败/超时、cloud-init local/network/config/final）；去除 ANSI CSI 后记录各标签首次被宿主观测的单调毫秒数与未观测标签，不打印原始串口、内容或身份，不将观察时间视为来宾精确时间。QEMU 轮询/Hyper-V 管道读取及分段有观测误差。合成单测覆盖 ANSI、重复事件和非白名单文本。待实际 CI 获取时间线，若没有足够证据继续细化诊断，不盲目增大超时。仅针对明确证实的等待因素进行隔离实验修复；同一修复 head 多轮独立实验及必需双平台 CI 成功后方可合并，再核对 main。不可把离线实验修复应用于实际网络测试或产品生产配置。

**第一轮实际诊断**：[PR #52](https://github.com/valuetodays/lanlink/pull/52) head `1b4874a7cbfce4db83324c9e9b174f22016eb94f`，[必需 CI #177](https://github.com/valuetodays/lanlink/actions/runs/51465063111) 两端 success；[实验 #20](https://github.com/valuetodays/lanlink/actions/runs/51465063079) prepare success、Hyper-V failure、QEMU success。两端新增观察器自测通过。实测宿主首次观测（秒）：

| 阶段 | Hyper-V | QEMU |
| --- | ---: | ---: |
| kernel | 0.899 | 3.002 |
| cloud-init local 完成 | 31.460 | 52.882 |
| wait-online 失败 | 151.917 | 173.826 |
| local 完成至 wait-online 失败间隔 | 120.457 | 120.944 |
| cloud-init network 开始 | 151.984 | 173.826 |
| cloud-init network 完成 | 153.793 | 182.505 |
| cloud-init config 开始 | 156.448 | 182.505 |
| runtime marker | 未观测，180s timeout | 232.867 |

两种虚拟硬件均在 local 完成后约 120 秒观察到 wait-online 失败，再进入 cloud-init network，和 systemd 默认等待时长相符；具体 wait-online 启动行未被观察器捕获，间隔不是精确服务执行时长，但独立双端一致证据支持其为主要瓶颈。QEMU 仍通过而 Hyper-V 未通过，不能仅凭一次绿灯判定稳定。

**第二轮针对性修复（待验证）**：只对明确无 NIC 的一次性离线 guest，先保留 Canonical 原始签名检查、QCOW2/VHDX 逻辑一致及内核存储门禁，再从已验证 VHDX 派生单独实验盘。新增 `derive-offline-guest.py`：使用既有 GPT/分区界限定位唯一 ext root，验证 vendor unit 存在、拒绝覆盖既有 override；仅用 debugfs 在目标 root 创建 `/etc/systemd/system/systemd-networkd-wait-online.service -> /dev/null`，核对 symlink 类型和目的、e2fsck 只读检查、写回精确分区并比较派生 raw/VHDX 逻辑数据、大小界限和原 VHDX SHA256 不变；不 mount、不执行 guest 文件、不修改宿主服务或网络。合成 ext4 fixture 验证 mask、vendor unit 不变与已有 override 拒绝。该 mask 的语义见 [systemd.unit](https://www.freedesktop.org/software/systemd/man/latest/systemd.unit)。派生与原始摘要明确区分；artifact 名包含 offline-no-nic，禁止用于未来带 NIC 的 LAN 实验。其余 guest 配置、NoCloud seed、完整 nonce runtime marker（Ubuntu 24.04/Linux/仅 lo）及 180s/240s 预算不变。后续要求两端实际 marker、清理、无 NIC 与时间线对比，至少连续两轮精确同一修复 head 实验通过，必需双平台 CI 通过才合并，再确认 main 实验和必需 CI。当前尚未验收。

**修复实际验收（首两轮）**：[实验 #22](https://github.com/valuetodays/lanlink/actions/runs/51466161565) head `5b883c700508932f8630d79fdd5dbe1f76784d6d` 与 [实验 #23](https://github.com/valuetodays/lanlink/actions/runs/51466258086) head `ef7156e0d9f71ddef942fa1af47c60c3ed317375` 均 prepare/QEMU/Hyper-V success。后者 commit 仅修改本实施计划，实验实现和 workflow 内容完全一致。#23 对应 [必需双端 CI #180](https://github.com/valuetodays/lanlink/actions/runs/51466258075) success。

| 实验 | 虚拟机 | local 完成 (s) | network 开始 (s) | 两者观测间隔 (s) | 完整 runtime marker (s) | 原读取预算 (s) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| #22 | Hyper-V | 27.436 | 27.509 | 0.073 | 68.563 | 180 |
| #22 | QEMU | 58.435 | 58.435 | 0（同次轮询） | 120.807 | 240 |
| #23 | Hyper-V | 23.020 | 23.078 | 0.058 | 62.761 | 180 |
| #23 | QEMU | 69.748 | 69.748 | 0（同次轮询） | 134.305 | 240 |

以上均为宿主首次观测时间而非来宾精确服务耗时。四次实际启动均无 wait-online failure 标签、systemd_failed_text=false、serial_end=marker，严格 nonce/OS/loopback-only 证据通过，资源清理通过；镜像派生单测、原盘不变及派生逻辑扇区核验成功。与 #20 的约 120 秒阻塞对照支持 wait-online 为主要原因，改善来自离线专用服务 mask，而非放宽超时或跳过 cloud-init。QEMU 使用 TCG，启动其他阶段仍受 runner 性能波动影响，不承诺固定耗时。

已请求 #23 从 prepare 重跑（同一 head、重新生成介质并运行两个依赖 job），作为精确 head 重复验证；最终状态以该 run 的 attempt 2 实际记录和 PR #52 验收为准。合并前仍须检查最终文档提交的两端必需 CI；合并后检查 main 独立实验和必需 CI。Windows 来宾、带 NIC 私有拓扑 UDP、Windows 11 实机、真实 LAN、Win10 仍未由本实验验证，不改变能力矩阵和产品范围。

### 8.21 d2b2b 单来宾 Private NIC 资格实验（2026-12-24）

[PR #52](https://github.com/valuetodays/lanlink/pull/52) 已合并 main `41abd2117e7ea4250044fa3ac9bb5f378d0a402a`；[main CI #182](https://github.com/valuetodays/lanlink/actions/runs/51468337205) 双端 success，[main 离线实验 #25](https://github.com/valuetodays/lanlink/actions/runs/51468337130) success，Hyper-V 72.985s/QEMU 156.988s 完整 marker；[最终验收](https://github.com/valuetodays/lanlink/pull/52#issuecomment-8013874398)。仅无 NIC 派生镜像资格验证。

下一增量只验证 Ubuntu 24.04 在真实 Hyper-V Private switch 上有且仅有一张已配置 guest NIC。假设：原始签名镜像的 systemd-networkd-wait-online 可在显式静态网络配置后成功，不应使用 §8.20 离线 mask。复用 prepare 的签名、原始 QCOW2/VHDX 逻辑扇区及虚拟容量一致、Hyper-V 内核存储资格；新增显式 private-nic profile，不调用离线派生脚本，独立 `private-guest.vhdx`、`private-seed.iso` 文件名和精确 SHA256 清单、独立 artifact，不允许错用无 NIC 介质。

NoCloud seed 匹配合成本地管理 MAC `02:00:00:00:02:01`，网卡 `lanlink0`，文档保留 IPv4 `192.0.2.1/24`；关闭 DHCP4/DHCP6、RA 与 link-local，无 DNS、无网关。参考 [Netplan MAC 匹配](https://netplan.readthedocs.io/en/1.1.1/matching-interface-by-mac-address/)。来宾 Python 以只读 `ip -j`、sysfs 与 systemctl 检查 Linux Ubuntu 24.04、精确 lo/lanlink0、carrier、合成 MAC、唯一 IPv4 地址和前缀、明确直连路由、IPv4/IPv6 所有表无默认路由、wait-online 未 mask 且真实执行成功。只有全部满足才通过 COM1 输出带本次 run/attempt nonce 的完整固定 marker；不执行外部探测、不启用 LanLink、无 UDP 测试。合成单测覆盖额外 NIC、错误 MAC/地址、无 carrier、默认路由、mask 等拒绝。

Hyper-V 宿主仅显式授权 hosted Windows CI，先清除默认 NIC，再创建 UUID Private switch，验证无管理 OS vNIC；只连接本次唯一 guest 的单一固定 MAC NIC，前后核对实际 switch 类型、连接数和所有 guest 连接归属，拒绝任何其他连接；不创建外部/Internal switch、NAT、宿主 vNIC，不改宿主路由和防火墙。参考 [Add-VMNetworkAdapter](https://learn.microsoft.com/en-us/powershell/module/hyper-v/add-vmnetworkadapter)。保持 180s/4MiB 读取界限、原 timing observer、严格 nonce、仅清理自己创建的 VM、磁盘、Private switch 和临时目录。任何异常失败，不用离线或 loopback 降级代替。独立 workflow `.github/workflows/windows-ubuntu-private-nic-experiment.yml`，原 offline workflow 同时回归共用 prepare/探针，required Toolchain 两端与 Ruleset 不变。

本轮不验证双 guest、Windows guest、UDP、真实 LAN、产品 Daemon/CLI 或 Win10；P02.04 仍 in-progress。实际结果待 CI，不将实现视为通过。下一步在单 NIC 资格通过后再考虑两个独立 Private switch 上的多 guest 拓扑及合法 Windows 来宾介质。

**首次实际资格证据**：[PR #53](https://github.com/valuetodays/lanlink/pull/53) head `ca32424072e9e5ff8c2b286d5e64b61515a03509`，[required CI #183](https://github.com/valuetodays/lanlink/actions/runs/51476341611) 双端 success，[Private NIC #1](https://github.com/valuetodays/lanlink/actions/runs/51476341750) prepare/Hyper-V success。签名与原始逻辑扇区比较、存储静态资格、合成 guest 校验负例单测、CIDATA 精确内容检查成功。Windows 实际 Private switch、单 guest NIC、无 host vNIC、介质摘要、COM1 完整 nonce 均通过；`private_nic_proven=true`，VM、介质、Private switch 清理成功。宿主首次观测 cloud-init local 完成 33.100s、wait-online 完成 33.459s、network 开始 33.488s、完整 marker 75.995s，脚本总耗时 87.861s，180s 预算不变。未观察 wait-online failure、systemd_failed_text=false。仅证明这一次单 NIC 资格成功，不能推广为实际 Windows UDP、多 guest 或真实 LAN 合格。原 offline #26 回归和最终精确 PR head checks 仍待核对，合并后核查独立 main CI/实验。最终证据见 PR #53。

**PR #53 最终验收**：已 squash 到 main `d28e45e3760a50fbcab5280123ccd85d0ca46ab1`；[PR 精确 head CI #184](https://github.com/valuetodays/lanlink/actions/runs/51477189834)、[offline #27](https://github.com/valuetodays/lanlink/actions/runs/51477189855)、[private NIC #2](https://github.com/valuetodays/lanlink/actions/runs/51477189840) 全绿。合并后 [main CI #185](https://github.com/valuetodays/lanlink/actions/runs/51477934785)、[offline #28](https://github.com/valuetodays/lanlink/actions/runs/51477934855)、[private NIC #3](https://github.com/valuetodays/lanlink/actions/runs/51477934815) 全绿。第二/第三轮 private NIC 完整 marker 73.143/62.997s，实际 wait-online 成功，脚本总耗时 86.031/76.367s；无 mask、原预算不变、资源清理通过。[最终记录](https://github.com/valuetodays/lanlink/pull/53#issuecomment-8015465251)。

### 8.22 d2b2b 三来宾私有拓扑启动资格（2026-12-24）

假设：同一 hosted Windows runner 可在两个独占 Hyper-V Private switch 上同时启动三个 Ubuntu 24.04 guest，每个 guest 各一张静态网卡；且不会意外附加宿主或其他 guest 网卡。此前 §8.18 已验证无盘三 VM（controller 双 NIC）；§8.21 已验证单 guest/单 NIC。此增量先验证并发 OS 启动与拓扑，不引入双 NIC controller 或数据报测试。未来 Windows 双 NIC controller / UDP 隔离仍需独立验收。

| role | switch | synthetic MAC | IPv4 |
| --- | --- | --- | --- |
| a | X | 02:00:00:00:03:01 | 192.0.2.11/24 |
| b | X | 02:00:00:00:03:02 | 192.0.2.12/24 |
| c | Y | 02:00:00:00:03:03 | 192.0.2.13/24 |

两个交换机均 Private，无 management vNIC、无桥接、无 NAT 或宿主网络修改。使用相同文档保留子网仅为后续局部链路隔离实验准备，此轮不发 UDP/ICMP 探测，不把地址及连接布局等同于已证明报文隔离。复用 §8.21 的签名、原始逻辑扇区比较与静态 storage gate；单独 artifact 含一个只读使用的原始 VHDX 与三份角色 CIDATA ISO、精确 SHA256SUMS。新 `topology-guest-seed.py` 基于既有静态 NIC runtime 校验生成不同 instance-id/MAC/IP/role marker，逐份核对 ISO 卷标、条目、源字节和 YAML；角色交叉 MAC/地址负例单测，不使用离线 mask。

`probe-hyperv-ubuntu-topology.ps1` 仅授权 hosted Windows CI，预检 4GiB 可用内存、8GiB 磁盘，无同名资源；每台使用校验过的独立磁盘副本、1GiB 静态内存/1 vCPU、一个独立 COM1 pipe。精确检查两交换机类型、全部连接、每 guest NIC 数及固定 MAC、无宿主连接（合成正常/缺失连接/重复连接/错误 switch 类型/宿主连接拒绝测试）；三个角色并发读取，每个 180s/4MiB 上限，验证独立 role/run/attempt marker，实际系统网卡/carrier/静态地址/无默认路由及 wait-online 成功。全部 marker 后再次检查全部 VM Running、拓扑未变、源盘哈希未变；finally 清理本次创建的 VM、交换机、临时副本，不破坏原 artifact 以外资源，失败不降级。原无盘探针与单 guest/offline 工作流不变。独立 workflow `.github/workflows/windows-ubuntu-private-topology-experiment.yml`，prepare 8min、boot 9min（包含下载、三 VM 创建、验证、清理；来宾读取 180s 不变）；原双平台 Toolchain 必需 CI 与规则不变。

验证方式：精确 PR head 的双平台 CI、独立 prepare + 三 guest 实验；至少两轮独立执行（如需重跑必须重新 prepare），均成功后合并，复查 main CI 与实验。实际日志只输出合成 role、宿主首次观测耗时、资源检查，不打印原始串口。未运行前状态 implemented / 待验证；不改变 C00/C02/C04，P02.04 仍 in-progress。下一步：该拓扑资格通过后再独立验证同 switch UDP 与隔离 switch 负例，随后双 NIC 与合法 Windows guest；不提前实施真实 LAN/GUI。

**首次实际拓扑资格证据**：[PR #54](https://github.com/valuetodays/lanlink/pull/54) head `c1c1067ec95fc3f61fa0f961ba6d7e5051459947`，[必需 CI #186](https://github.com/valuetodays/lanlink/actions/runs/51480398559) Windows/Linux success；[独立实验 #1](https://github.com/valuetodays/lanlink/actions/runs/51480398678) prepare/Hyper-V success（jobs 159091280644/159091870592）。准备阶段官方签名、镜像逻辑扇区与 storage gate、原 single-NIC 自测、新角色交叉 MAC/IP 负例、三份 CIDATA 精确检查及四件介质 SHA256 全部通过；Windows topology guard 自测通过，可用内存 13739MiB、磁盘 148686MiB。两 Private switch 的 A/B、C 连接关系与无宿主 vNIC 检查通过。

| role | 宿主首次观察完整 runtime marker (s) | 串口读取字节 |
| --- | ---: | ---: |
| a | 86.908 | 65489 |
| b | 85.794 | 65504 |
| c | 86.968 | 65464 |

三 guest 同时 Running、实际拓扑不变、源盘哈希不变、VM/switch/临时副本清理通过；`private_topology_proven=true`、`udp_test_executed=false`、`windows_guest_os_booted=false`，脚本 125.208s exit=0。时间是从对应 VM Start-VM 返回后至宿主读到 marker 的观察值，不是来宾精确启动/服务时间。第一轮成功不代表稳定性、双 NIC、UDP 隔离、实际 Windows 来宾或真实 LAN 合格。此提交只追加文档，实验实现不变；最终 head 的双端 CI、独立重复实验及 main 结果仍待核查。

**PR #54 最终验收**：已 squash 到 main `62b71db60c84156c11f1d859ff34035a720aaa20`。精确 PR head `4f3422d91713f100c810c5f0cb114c65c8a5fdc4` [CI #187](https://github.com/valuetodays/lanlink/actions/runs/51481157307) 与 [拓扑 #2](https://github.com/valuetodays/lanlink/actions/runs/51481157319) success。合并后 [main CI #188](https://github.com/valuetodays/lanlink/actions/runs/51483768999) Windows/Linux success，[拓扑 #3](https://github.com/valuetodays/lanlink/actions/runs/51483768991) prepare/Hyper-V success。#2 a/b/c marker 65.239/65.292/64.852s，105.624s exit=0；#3 a/b/c 86.686/85.927/85.117s，124.133s exit=0；两轮均实际并发 Running、精确连接关系、无宿主 vNIC、源盘不变及资源清理通过。三次独立启动通过，180s/4MiB 原预算不变；[最终验收](https://github.com/valuetodays/lanlink/pull/54#issuecomment-8016399288)。仅 Ubuntu 三来宾单 NIC 拓扑资格，非 UDP、Windows guest 或真实 LAN 验收。

### 8.23 d2b2b Ubuntu 来宾 UDP 广播与跨交换机隔离（计划，2026-12-24）

假设：保持 §8.22 的三 Ubuntu guest、两独占 Private switch、A/B 同 X，C 独立 Y（同文档保留 IPv4 子网，不配置网关、桥接、NAT 或宿主 vNIC），A/B 能双向收取指定广播，而 X/Y 间广播不交叉。单次零收包不证明隔离，必须确保所有接收端活跃且发送证据与负例观察窗口重叠。此轮不进入 Windows guest 或双 NIC controller，不改变产品代码。

实施拟分三步：
1. 基于既有签名源盘与角色 seed 新建 UDP 专用 profile；先检查实际 NIC、MAC、IP、carrier、wait-online、无默认路由、无 IP forwarding，再开启 UDP socket；使用 Linux 标准库 SO_BROADCAST、SO_BINDTODEVICE、固定合成 port 2425、子网广播 192.0.2.255，仅包含 run/attempt nonce、role 与序号的有界合成报文，不扫描、不发送任意地址。保留旧拓扑实验的只启动、不发报文语义。
2. 引入独立宿主同步控制通道（计划 COM2 对应 guest ttyS1；COM1 仍输出白名单 marker）；三个 guest 各绑定 socket 并报告 READY 后，宿主复查实际拓扑才统一发 GO，限制每角色十枚序号广播和有界发送间隔。各 guest 持续接收至宿主观察全部 SENT 后再观察固定静默窗口，统一 STOP。在无可靠同步或任何控制断连时显式失败，不用单纯延长等待替代证据。每角色报告实际发送数、每个来源 role 的独立序号集合数量、拒绝/错误计数，不输出报文或原始串口。要求 A 收到 B、B 收到 A 的完整指定序号集合（同 switch 正例），C 无 A/B 报文，A/B 无 C 报文（跨 switch 负例）；每角色本地接收自发广播作为接收 socket 活跃性辅助证据，C 没有同 switch 独立 peer，不能宣称 C 的真实链路接收已独立正向证明。源地址、角色、nonce、序号均校验；未知/错误/重复独立记录，正式判据在实际测试前冻结。宿主核查真实布局与源盘哈希不变，清理全部 owned resources。单独控制和收包预算，原启动读取预算 180s/4MiB 不调整。
3. 单元测试覆盖错误 nonce/源角色/序号、丢失与越界、负例交叉报文、缺失 readiness/SENT/STOP 失败；新独立 hosted workflow，原 topology/offline/private NIC 与 Toolchain gate 不绕过。至少两轮独立 prepare + 实际进程/guest 验证与最终 head 双端 CI 后合并，复查 main；若结果失败，优先定位阶段与证据，不放宽超时或减少判据。后续再验证双 NIC 与 Windows guest 产品真实 scoped UDP；本轮仅是 Ubuntu 私有广播资格，不更新 C00/C02/C04 为 verified，不声称真实 LAN 或 Win10 已验证。当前仅计划，尚未实现、未运行。

**实现判据冻结（待 CI）**：新增 `udp-guest-runtime.py`、`udp-guest-seed.py`、`probe-hyperv-ubuntu-udp.ps1` 与独立 workflow `.github/workflows/windows-ubuntu-private-udp-experiment.yml`；旧拓扑功能、代码和工作流未改。复用原签名 VHDX、单 NIC runtime 校验与 role-specific seed；另加 IPv4/IPv6 forwarding=0，精确五件 UDP 介质清单，COM2/ttyS1 raw 控制。报文固定 `LLUDP1 <nonce> <role> <seq>`，UDP 源端口 2425，十个序号 0–9，200ms 间隔，socket 限定 lanlink0，禁止未知目标。宿主 READY 后复查拓扑，每角色发送 GO，再等待全部 SENT（15s），静默观察 2s 后复查拓扑、发送 STOP，10s 内收齐结果；每次控制写入 5s 上限。guest READY 控制 180s，GO 后 30s，收包最多 128 件、单件最多读取 256 字节；宿主每角色启动读取 180s、累计 4MiB 上限不变。任何格式/来源/nonce/序号错误、重复、丢失或越界交叉来源均失败。

| 接收角色 | a 唯一序号数 | b 唯一序号数 | c 唯一序号数 |
| --- | ---: | ---: | ---: |
| a | 10（自发） | 10 | 0 |
| b | 10 | 10（自发） | 0 |
| c | 0 | 0 | 10（自发） |

每角色必须 tx=10、rejected=0、duplicates=0，guest 与宿主双重判据；日志仅限角色、计数、阶段、耗时，不打印原始报文或串口。C 的同链路独立正向接收仍无证据；自身广播接收只验证 socket 处于活动状态。单测覆盖正例/交叉报文、错误身份/源地址/端口/序号/非规范编码、重复与丢失、乱序或断开控制、宿主结果错误；真实同步与隔离必须经 hosted CI 运行证明。状态 implemented / 待验证，未变更生产模块或能力矩阵。

**首次真实 UDP 资格证据**：[PR #55](https://github.com/valuetodays/lanlink/pull/55) head `f950ab51ab30b1502ef94aa5d8171a4503fe3d7f`，[必需 CI #189](https://github.com/valuetodays/lanlink/actions/runs/51485448915) 双端 success；[独立 UDP #1](https://github.com/valuetodays/lanlink/actions/runs/51485448929) prepare/Hyper-V success（jobs 159108043396/159108984688）。官方签名、QCOW2/VHDX 逻辑扇区与存储门禁、原 single-NIC/role 自测、新 UDP 四项单测、三个 CIDATA 精确条目/内容及四件介质 SHA256 全通过；Windows topology/result guard 自测通过。可用内存 13885MiB，磁盘 223294MiB。精确两 Private switch/三 guest/无宿主 vNIC，三 READY 先于任何 GO；三个 SENT、静默观察、三个 STOP 和三个 RESULT 均通过。

| 实际接收角色 | tx | a | b | c | rejected | duplicates |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| a | 10 | 10 | 10 | 0 | 0 | 0 |
| b | 10 | 10 | 10 | 0 | 0 | 0 |
| c | 10 | 0 | 0 | 10 | 0 | 0 |

READY 宿主首次观察 a/b/c 65.730/33.377/64.722s；RESULT 71.662/71.297/70.972s，脚本总耗时 111.209s exit=0。三个 guest 同时 Running、精确拓扑不变、源盘哈希不变、owned VM/switch/副本清理成功，`private_topology_proven=true`、`udp_isolation_proven=true`、`windows_guest_os_booted=false`。固定十枚广播、200ms 间隔与 2s 观察不变；C 的独立同链路接收正例仍未验证，不能扩大为正式产品、任意报文隔离、Windows guest、双 NIC、真实 LAN 或 Win10 合格。此提交仅追加文档，实验实现不变，最终 head 双端 CI、第二轮独立实验和 main 仍待核验。

**PR #55 最终验收**：已 squash 到 main `833d45e76ddad5e44995cbaccdaf8f3c4a5b562b`。精确 PR head `df594d1bbee29bba8dad830852c9c0b2cb0379d3` [CI #190](https://github.com/valuetodays/lanlink/actions/runs/51486267998) 双端 success、[UDP #2](https://github.com/valuetodays/lanlink/actions/runs/51486268007) prepare/Hyper-V success（job 159111325990）；合并后 [main CI #191](https://github.com/valuetodays/lanlink/actions/runs/51487861217) Windows/Linux success、[UDP #3](https://github.com/valuetodays/lanlink/actions/runs/51487861169) prepare/Hyper-V success（job 159116656198）。#2/#3 均三 READY 先于 GO、全部 SENT 后静默观察与 STOP，A/B 各 tx10 a10 b10 c0，C tx10 a0 b0 c10；所有 rejected=0 duplicates=0。#2 READY a/b/c 83.520/83.297/82.301s，RESULT 90.642/90.024/89.665s，137.565s exit=0；#3 READY 73.384/72.171/71.202s，RESULT 79.405/79.074/78.736s，133.906s exit=0。两轮三 guest 并发 Running、精确拓扑与源盘不变、全部 owned resource 清理成功，`udp_isolation_proven=true`，Windows guest false；[最终记录](https://github.com/valuetodays/lanlink/pull/55#issuecomment-8017080056)。三轮独立实验通过，无改变阈值。证据仅限该 Ubuntu 单 NIC 拓扑广播矩阵，不证明任意网络隔离或真实 LAN，不改变 C00/C02/C04。

### 8.24 d2b2b 双 NIC Ubuntu controller 私有拓扑与作用域资格（计划，2026-12-24）

目的：为后续实际 Windows 双 NIC controller 产品 scoped UDP 验收先验证可复现的四连接拓扑，并补齐 §8.23 C 侧缺少同 switch 独立接收正例的局限。使用已有三 Ubuntu guest 与两独占 Private switch，不增加 VM 数；controller 同时连 X/Y，peer-x 仅 X、peer-y 仅 Y。禁止 host vNIC、External/Internal/NAT、桥接、默认路由、IP forwarding、额外 NIC；仅授权 disposable GitHub-hosted Windows 实验，不变更宿主路由、防火墙和正式产品配置。

| guest role | switch | guest interface | synthetic MAC | static IPv4 |
| --- | --- | --- | --- | --- |
| controller | X | lanlink0 | 02:00:00:00:04:01 | 192.0.2.1/24 |
| controller | Y | lanlink1 | 02:00:00:00:04:02 | 198.51.100.1/24 |
| peer-x | X | lanlink0 | 02:00:00:00:04:03 | 192.0.2.2/24 |
| peer-y | Y | lanlink0 | 02:00:00:00:04:04 | 198.51.100.2/24 |

分步实施：
1. 复用已验证官方签名源盘、逻辑扇区、存储门禁及独立 role seed/精确 SHA256。先实现实际双 NIC 启动资格：guest 按 MAC 匹配、两个静态子网/无额外地址、双 carrier、每接口直连路由、无默认路由与 IPv4/IPv6 forwarding、wait-online 真实成功。host 核查实际 4 attachment、精确 MAC/switch/VM 归属、无 management vNIC；同时 Running、源盘不变、清理成功。保持单 NIC 实验不变；独立 workflow、180s/4MiB 单 guest 启动读取预算不变。单测缺失、额外 NIC、错 MAC/子网/接口、默认路由、forwarding。该增量先不发送 UDP，实际两轮 + 双端 required CI 成功方可合并，再确认 main。
2. 资格通过后新增独立 scoped UDP 实验；显式绑定 controller 的 X/Y 两个 socket，分别对 192.0.2.255/198.51.100.255 固定端口 2425 广播。保留 COM1 marker、COM2 GO/SENT/STOP 同步机制、有限收包/唯一序号与源验证。两条链路均先做独立 peer 双向真实正例；再进行 X selected 正例及 Y excluded 负例（Y 对端仍与 Y socket 正向收发，证明监听窗口活跃）；方向交换另测。每个阶段以不同 nonce/phase 区分，预先冻结精确矩阵、失败条件与时间预算。只有实际数据、源地址/接口、拓扑、资源清理全部合格才记录 scope 资格；不能把控制端 socket 隔离视为产品实现验证。不能以 self receive 代替两端正例，不能仅以双子网不同证明隔离。
3. 后续才进入合法 Windows guest 启动资格及实际跨 OS scoped UDP 产品测试；不未经确认引入受限 OS 介质、不扩展 Win10/真实 LAN 验收或 GUI、不改变原 Toolchain 门禁及 C00/C02/C04 状态。若出现失败，依据阶段测量定位，不单纯扩大超时。当前仅计划，尚未实现、未运行。

**第一增量实现判据冻结（待 CI）**：独立 `dual-nic-guest-seed.py`、`probe-hyperv-ubuntu-dual-nic.ps1`、`.github/workflows/windows-ubuntu-dual-nic-topology-experiment.yml`。a=controller、b=peer-x、c=peer-y。复用原官方签名源盘与 role seed ISO 内容验证、介质精确五件清单（四件 SHA256）、原主机资源及清理门禁；主机检查 4 attachment、2 Private switch、每 VM 2/1/1 NIC、无 management vNIC，启动前与结果后再次校验。guest 检查实际接口集合、MAC/carrier、唯一 IPv4/prefix、精确直连 kernel route、无 IPv4/IPv6 默认路由、IPv4/IPv6 all 及每个实际 NIC forwarding=0、wait-online 实际成功；nonce 与 role 匹配且 a 为 two-static、b/c 为 one-static 的完整串口行。每 guest 180s/4MiB 不变。Python 自测覆盖每角色正例、接口缺失/额外、错 MAC/carrier/地址、额外 IPv6、错路由/缺路由、默认路由、forwarding、wait-online；PowerShell 自测覆盖缺连接、重复连接、错 switch、非 Private、宿主 vNIC。未修改旧拓扑/UDP 或产品代码。本增量不进行 UDP 或 Windows guest OS 实验，不宣称实际验证完成；两轮独立 runner 实验、最终 head 必需 CI 及合并后 main 验证待执行。

**首轮失败与定位（PR #56，2026-12-24）**：head `ebc3100c5f686d8f605b648773f3f5ea9f6e0cb7`，[CI #192](https://github.com/valuetodays/lanlink/actions/runs/51498621438) Windows/Linux success；[双 NIC #1](https://github.com/valuetodays/lanlink/actions/runs/51498621578) prepare success，Windows job 159152106165 failure。签名、逻辑扇区、存储检查、三 seed 内容、介质校验、host layout 自测与实际四 attachment/两 Private switch/无 host vNIC 均通过。下载 1947300748 bytes ZIP 耗时约 394.7s（03:16:10–03:22:44 UTC），脚本 109.746s exit=1，实际布局通过后约 72.5s 在 read_markers 阶段失败，未见成功 marker，全部 owned resources 清理通过。不是 180s guest deadline，也不是额度阻断；旧诊断未给出具体角色/原因，不能仅凭该日志确定 guest 最初失败项。代码审查发现原 connected_routes 谓词将所有 kernel scope link 路由纳入集合，包括 Linux local table 的 broadcast 路由；拟只比较 unicast kernel scope link 直连网络集合，同时继续检查所有表默认路由和归属接口。新增真实 hosted Linux 独立 netns 两 dummy NIC 回归，要求复现原谓词多出广播路由、新谓词正确并清理；单测保留额外 unicast/缺失/默认路由等拒绝条件。guest 仅输出固定 allowlist 原因、role/nonce；host 精确行匹配、输出计数/耗时，不打印原始串口或错误内容。180s/4MiB 与 workflow 超时均不变；修复待 CI，必须两轮成功再合并。介质下载耗时独立记录，暂不改传输方案。

**修复后的首次实际双 NIC 资格证据（2026-12-24）**：[PR #56](https://github.com/valuetodays/lanlink/pull/56) head `60f6ae194f4579fe698c94eeb634abb0fea4e4a2`，[必需 CI #193](https://github.com/valuetodays/lanlink/actions/runs/51500646131) Windows/Linux success；[双 NIC #2](https://github.com/valuetodays/lanlink/actions/runs/51500646078) prepare/Hyper-V success（jobs 159158146899/159158764615）。真实独立 Linux netns 两 dummy NIC 回归复现旧 kernel scope link 集合混入 broadcast 路由、新 unicast 判据通过、namespace 清理通过；官方签名、QCOW2/VHDX 扇区、存储前提、三 seed CIDATA 精确内容与四介质 SHA256、自测均通过。host 可用内存 13873MiB、磁盘 148686MiB；精确两 Private switch、4 attachment、无宿主 vNIC，三个真实 Ubuntu 24.04 guest 分别输出对应 role/nonce 的 仅串口静态网络资格 marker：

| role | 实际 NIC 数 | 首次成功 marker 宿主耗时 (ms) | 串口累计 bytes |
| --- | ---: | ---: | ---: |
| a/controller | 2 | 86867 | 65823 |
| b/peer-x | 1 | 85868 | 65440 |
| c/peer-y | 1 | 86540 | 65508 |

三 guest 校验实际接口、MAC、carrier、IPv4/prefix、unicast kernel connected routes、无默认路由、IPv4/IPv6 all 与每 NIC forwarding=0、wait-online 成功。全部同时 Running、拓扑不变、源盘 SHA256 不变并清理 owned VM/switch/临时副本，`dual_nic_topology_proven=true`、`udp_test_executed=false`、`windows_guest_os_booted=false`。脚本 124.401s exit=0，镜像下载约 89.755s（03:29:51–03:31:20 UTC），与先前 394.7s 相比为独立下载波动，未改传输或超时。真实路由缺陷已复现且修复后首次 guest 成功，但原首次失败日志无具体 guest 原因，仍不声称唯一根因。当前仅第一轮修复后资格成功；本提交只追加文档，最终 head 必需 CI、第二轮独立实际 guest 验证及 main CI 尚待确认，未进入 scoped UDP，不更新 C00/C02/C04。

**PR #56 最终验收**：已 squash 到 main `0641e9b6dc25c9126d46e27743def4e31deceaa3`。最终 PR head `e089e16f3cd4752b063bd1020d667cf99adbadc6` [CI #194](https://github.com/valuetodays/lanlink/actions/runs/51502863090) 双端 success、[双 NIC #3](https://github.com/valuetodays/lanlink/actions/runs/51502863067) prepare/boot success（job 159166180562）；合并后 [main CI #195](https://github.com/valuetodays/lanlink/actions/runs/51506094671) 双端 success、[双 NIC #4](https://github.com/valuetodays/lanlink/actions/runs/51506094681) prepare/boot success（job 159176907970）。#3 a/b/c marker 87644/86806/86373ms，126.924s exit=0；#4 86873/86457/86397ms，128.179s exit=0。两轮实际三 guest 同时 Running、4 attachment/2 Private switch/no host vNIC、源盘不变及资源清理通过；`dual_nic_topology_proven=true`、`udp_test_executed=false`、`windows_guest_os_booted=false`。修复后三轮真实实验成功，未放宽任何阈值；[最终记录](https://github.com/valuetodays/lanlink/pull/56#issuecomment-8020088814)。

### 8.25 d2b2b 双 NIC Ubuntu scoped UDP 资格（计划，2026-12-24）

独立 hosted workflow 与实验脚本，不改变 §8.24 已验收实现、正式 Rust 模块或原必需检查。复用三 VM/两 Private switch、签名介质/精确 role seed、guest 双 NIC 启动资格及宿主四 attachment/清理；COM1 证明 boot 与每阶段结果，COM2 raw 控制。controller 两个独立 UDP socket ax=lanlink0/X/192.0.2.1、ay=lanlink1/Y/198.51.100.1；peer b=lanlink0/X/192.0.2.2、c=lanlink0/Y/198.51.100.2。每 socket 绑定设备 SO_BINDTODEVICE，SO_BROADCAST，0.0.0.0:2425；只向该接口对应子网广播（192.0.2.255 或 198.51.100.255），不发送其他地址。接收使用 Linux IP_PKTINFO，检查实际入站 ifindex 与目的广播地址及 UDP 源 IP/port；每 socket 独立 inventory。禁止 forwarding、额外 NIC、默认路由；不修改宿主路由、防火墙、NAT。

三个阶段严格顺序：both（两链路独立双向正例）、x（X selected，Y witness）、y（Y selected，X witness）。每阶段每 endpoint 10 个唯一序号 0–9、200ms 间隔，固定 ASCII `LLSCOPE1 <run-attempt> <phase> <mode> <endpoint> <seq>`；both 模式为 baseline，x/y 的选定链路模式为 selected，另一链路为 witness；witness 的独立双向真实正例证明排除侧 socket 持续可用，绝不将 witness 混作 selected。每阶段所有实际四 socket 的精确接收矩阵如下（含自发广播，仅辅助，不代替独立 peer 正例）：

| 接收 socket | ax | ay | b | c |
| --- | ---: | ---: | ---: | ---: |
| ax | 10 | 0 | 10 | 0 |
| ay | 0 | 10 | 0 | 10 |
| b | 10 | 0 | 10 | 0 |
| c | 0 | 10 | 0 | 10 |

每阶段每 socket tx=10、rejected=0、duplicates=0；同时校验 mode/phase/nonce/源端及 ingress metadata，跨链路任何报文、丢失、错误、重复均失败。阶段交界关闭旧 socket、重新建立新 inventory，所有 READY 后 GO，全部 SENT 后静默观察 2s 后 STOP；收到全部严格 RESULT 才进入下一阶段；下一阶段 marker 即使在同批串口数据也必须保留。每角色初始 180s/4MiB 启动门限不变（累计串口 4MiB），后续 READY 15s、SENT 15s、RESULT 10s，控制写入 5s；guest GO 前初轮 180s/后续 30s，GO 后 30s，每 socket 每阶段最多 128 件、单件 256 bytes。每阶段 GO/STOP 前 host 复查拓扑，最终 guest 再校验自身网络状态、host 复查同时 Running、源盘 SHA256、清理。单测覆盖完整矩阵、交叉报文、错误 metadata/phase/mode、重复/丢失、控制顺序、结果 guard。至少两轮独立真实 guest + 最终 head 双端必需 CI 后才合并，再确认 main。此资格仅限 Ubuntu 私有拓扑与 socket 作用域，不证明正式 LanLink 产品、任意网络隔离、Windows guest OS、真实 LAN、Win10；不变更 C00/C02/C04。当前计划，未验证。

**首次实际 scoped UDP 资格证据（2026-12-24）**：[PR #57](https://github.com/valuetodays/lanlink/pull/57) head `f0a4d0cfb47be05ab3bd14b0c3d4505eb8df7b20`，[必需 CI #196](https://github.com/valuetodays/lanlink/actions/runs/51507280592) Windows/Linux success；[scoped UDP #1](https://github.com/valuetodays/lanlink/actions/runs/51507280873) prepare/boot success（jobs 159179942357/159180770237）。签名源盘及逻辑扇区、存储检查、原双 NIC 自测、新 4 项 runtime/seed 单测、三 role CIDATA 精确内容、介质 SHA256、host topology/diagnostic/inventory guard 均通过。Windows 可用内存 13687MiB、磁盘 223294MiB，实际四 attachment、两 Private switch、无宿主 vNIC。

三个阶段 both/x/y 的实际矩阵均与冻结的四行矩阵精确相同；12 条 endpoint RESULT 全部 tx=10、同链路每来源10、另一链路每来源0、rejected=0、duplicates=0。一次实验总计真实 sendto 成功120件、接收 inventory 240件（其中120件来自独立对端、120件自发辅助证据），跨链路0、重复0、丢失0、无效0；每条已接受报文通过实际 IP_PKTINFO ifindex/目的广播地址及源 IP/port、nonce/phase/mode/endpoint/seq 校验。X selected 时 Y witness 独立双向完整，Y selected 时 X witness 独立双向完整；未误将参照流量作为指定网卡流量。每阶段 3 READY→3 GO→3 SENT→2s 静默观察→3 STOP→4 endpoint RESULT，三次 scope matrix PASS。

| role | 初轮 READY 宿主累计 ms | both RESULT ms | x RESULT ms | y RESULT ms |
| --- | ---: | ---: | ---: | ---: |
| a | 66755 | 73411 | 79171 | 84927 |
| b | 66762 | 73114 | 78811 | 84551 |
| c | 66591 | 72818 | 78577 | 84256 |

三 guest 最终同时 Running，guest 最终网络态复核、宿主拓扑未变、源盘 SHA256 不变、清理 owned VM/switch/临时副本成功；`dual_nic_topology_proven=true`、`scoped_udp_proven=true`、`windows_guest_os_booted=false`，125.004s exit=0，下载约28.355s。未调整原阈值。证据只证明合成 Linux 私有拓扑中每设备绑定 socket 与固定广播矩阵，selected/witness 是明确实验流量角色，不等同产品选择策略；不证明真实 LAN、任意报文隔离、Windows guest 或 Win10。此提交仅更新文档，第二轮独立实际实验、最终双端 CI/main CI 待确认；C00/C02/C04 不变。

**PR #57 最终验收**：已 squash 到 main `f427e16b7906c658a8aa93cdf6ae9480224f3947`。最终 head `8cb520d490f6d0fd6ba34f4ab824aa322b9e897b` [CI #197](https://github.com/valuetodays/lanlink/actions/runs/51510194599) 双端 success，[scoped UDP #2](https://github.com/valuetodays/lanlink/actions/runs/51510194627) prepare/boot success（job 159190036317）；合并后 [main CI #198](https://github.com/valuetodays/lanlink/actions/runs/51511047978) 双端 success，[scoped UDP #3](https://github.com/valuetodays/lanlink/actions/runs/51511047988) prepare/boot success（job 159192938938）。#2 y RESULT a/b/c 89943/89649/89344ms，131.158s exit=0；#3 y RESULT 81063/80677/80402ms，120.346s exit=0。每轮三个 stage 精确矩阵、120 send、240 receive（独立对端120、自发120）、cross0/rejected0/duplicates0/丢失0，真实 IP_PKTINFO 和 source/phase/mode/nonce/seq 校验通过；三 guest 同时 Running、拓扑及源盘不变、清理全部通过。三轮独立真实成功，未放宽阈值；[最终记录](https://github.com/valuetodays/lanlink/pull/57#issuecomment-8020874536)。仅 Linux fixture，不证明正式产品、Windows guest 或真实 LAN，C00/C02/C04 不变。

### 8.26 d2b2b Windows Guest 前置硬件资格（2026-12-24）

官方资料（2026-12-24 核查）：[Windows 11 VM requirements](https://learn.microsoft.com/en-us/windows/whats-new/windows-11-requirements) 指出 Gen2、至少 4GB RAM/2 vCPU/64GB storage，Hyper-V Secure Boot/vTPM；[GitHub-hosted runner](https://docs.github.com/en/actions/concepts/runners/github-hosted-runners) 不保证嵌套 VM 稳定性；[Windows 11 Enterprise Evaluation](https://www.microsoft.com/en-us/evalcenter/download-windows-11-enterprise) 90 天，注册及激活要求；[Windows Server 2025 Evaluation](https://www.microsoft.com/en-us/evalcenter/evaluate-windows-server-2025) 官方 ISO/VHD，180 天及 10 日内互联网激活要求，Server 不等同 Windows 11 目标；[PowerShell Direct](https://learn.microsoft.com/virtualization/hyper-v-on-windows/user-guide/powershell-direct) 需要运行中的已配置 Windows guest 与有效凭证，可不依赖网络；[Set-VMKeyProtector](https://learn.microsoft.com/en-us/powershell/module/hyper-v/set-vmkeyprotector)、[Enable-VMTPM](https://learn.microsoft.com/en-us/powershell/module/hyper-v/enable-vmtpm) 为官方 API。前述免费评估下载不等同允许自动接受许可、公开重分发或长期复用，未核准实际 guest 授权及镜像来源之前不得下载、接受条款、上传、缓存或安装 Windows OS，不使用 Runner 自身系统盘复制或非官方镜像。

分步：
1. **无 OS 硬件 fixture**：独立 Windows hosted workflow，仅在临时目录从零创建 64GiB dynamic blank VHDX（实际 file size <1GiB），单 Gen2 VM、4GiB 静态 RAM、2 vCPU、Secure Boot=On/Windows template、local VM key protector + vTPM、零 NIC/零 DVD/无系统介质；预检可用 RAM≥6GiB、磁盘≥70GiB，虚拟机及路径唯一且 owned。真实查询配置前后相同，Start-VM 后 5s 检查 Running（不是 OS 启动）；只删除 owned VM/空盘目录，不改宿主网络、防火墙、全局安全配置，不输出 key protector 或主机身份；local protector 所依赖的 host 密钥基础设施不做全局清理声明。单测所有错误规格拒绝，脚本阶段和耗时可审计；独立 5min workflow 总预算，失败定位阶段而不是延长超时。两次独立实际 fixture 与最终 head Windows/Linux CI 通过才合并，再验 main。输出 `windows_guest_hardware_fixture_proven` 与 `windows_guest_os_booted=false`、`windows_media_downloaded=false`、`udp_test_executed=false`，不把空白固件 Running 当作 Windows OS 启动证明，也不证明 CPU 型号、TPM 版本/Guest 兼容性或实际产品。
2. 空白硬件通过后，维护者确认合法 Windows Guest 来源及许可、校验摘要/版本/最大资源预算、隔离且无自动激活规避，必要时自托管或维护者提供已合法配置 guest；不承诺 GitHub-hosted 可实际安装 Win11。Windows Server 如获批准仅作为服务端跨 OS fixture，不替代 Win11 实机。先无 NIC 启动和 PowerShell Direct 控制证据，再按四 attachment 两 Private switch 双 NIC 进行跨 OS scoped UDP 与正式产品验证；不用 host vNIC、External/Internal/NAT，不改变 C00/C02/C04、Win10 延期安排。不影响现有工具链或实验。此阶段仅实现步骤1，实际结果待 CI。

**首次真实 Windows 11-class 空白硬件 fixture 证据（2026-12-24）**：[PR #58](https://github.com/valuetodays/lanlink/pull/58) head `f22f2a6ae0f943157e430d82974413c9b8bf00b2`，[必需 CI #199](https://github.com/valuetodays/lanlink/actions/runs/51511852764) Windows/Linux success；[硬件实验 #1](https://github.com/valuetodays/lanlink/actions/runs/51511853026) success（job 159194895905）。硬件 guard 14 个负例全部拒绝，host 可用 RAM 13894MiB/磁盘225158MiB；实际 Gen2、4GiB 静态 RAM、2 vCPU、Windows Secure Boot、vTPM、64GiB dynamic blank VHDX、零 NIC/DVD 查询通过，Start-VM 后 Running 且配置再检相同；owned VM 和空盘目录清理通过。脚本 15.170s exit=0，`windows_guest_hardware_fixture_proven=true`、`windows_guest_os_booted=false`、`windows_media_downloaded=false`、`udp_test_executed=false`。仅证明本次 hosted runner 空白硬件条件，不证明 Win11 可安装、TPM 版本、Guest OS 启动或跨 OS UDP，不改变产品能力矩阵。此提交仅文档变化；第二轮独立 fixture、最终 head 双端 CI、main 待验证。

**PR #58 最终验收（2026-12-24）**：已 squash 到 main `8fe2d012ab533bbc6d59e335fc4667b8bf064ba0`；最终 head `3092f7c6579a739f56a061f366ccd76c2744795a` [CI #200](https://github.com/valuetodays/lanlink/actions/runs/51512290555) 双端 success、[硬件 #2](https://github.com/valuetodays/lanlink/actions/runs/51512290566/job/159196329534) success；合并后 [main CI #201](https://github.com/valuetodays/lanlink/actions/runs/51513758640) 双端 success、[硬件 #3](https://github.com/valuetodays/lanlink/actions/runs/51513758591/job/159201131304) success。#2 host free RAM 13943MiB/disk 225158MiB，14.003s exit=0；#3 RAM 13883MiB/disk 225158MiB，15.582s exit=0。三轮 14 个 guard 负例、精确空白 Gen2 硬件配置、Running 与 owned cleanup 均通过，未延长超时；`windows_guest_hardware_fixture_proven=true`、`windows_guest_os_booted=false`、`windows_media_downloaded=false`、`udp_test_executed=false`。[最终验收评论](https://github.com/valuetodays/lanlink/pull/58#issuecomment-8021331834)。基线 main HEAD 和两个 push run 于本增量再次核实。未证明真实 Win11、跨 OS UDP、真实 LAN 或产品能力。

### 8.27 d2b2b Windows Guest 实际启动准入与实施设计（2026-12-24；blocked，未执行）

维护者确认优先研究微软官方 Windows 11 Enterprise 90 天评估版，Win10 仍延期。此方向确认不等于替维护者接受评估条款、确认具备托管虚拟化/自动部署/复制权或授予对第三方存储的访问权。产品测试目标是 Win11 x64，而非 Windows Server；不把 hosted Windows Server 2022 CI 或空白固件运行视为 Win11 验收。

**官方资料复核**：
- [Microsoft Evaluation Center](https://www.microsoft.com/en-us/evalcenter/evaluate-windows-11-enterprise) 与 [官方 ISO 入口](https://www.microsoft.com/en-us/evalcenter/download-windows-11-enterprise)：评估面向 IT 专业人员组织评估，需注册、90 天评估、安装后激活且页面说明 Microsoft 账户登录。未查到公开页面明确授权 LanLink 的临时托管 Runner 自动安装或重复创建评估实例；以该版本实际适用软件条款及必要的微软授权确认而非一般商业许可指引为准。
- [Windows 11 OOBE](https://learn.microsoft.com/en-us/windows-hardware/customize/desktop/customize-oobe-in-windows-11) 说明许可协议、联网、账户配置等初次设置，具体流程因 SKU 等条件变化；不能假设无 NIC 初次安装能完成，也不以隐藏 OOBE、无人值守接受许可、激活绕过或重置评估周期解决这一问题。
- [Windows 11 VM requirements](https://learn.microsoft.com/en-us/windows/whats-new/windows-11-requirements)、[PowerShell Direct](https://learn.microsoft.com/en-us/virtualization/hyper-v-on-windows/user-guide/powershell-direct)：配置至少符合 §8.26，并需真实运行、已配置用户及合法凭证。后者可在无需 Guest 网络的条件下验证命令执行，但不替代初次安装与授权流程。
- [GitHub-hosted runner](https://docs.github.com/en/actions/concepts/runners/github-hosted-runners) 明确嵌套虚拟化不属官方支持范围。三轮硬件成功不是 OS 安装可用承诺。

**准入 G0（当前未满足）**：
1. 维护者实际核对并接受该评估发行版的条款，确认用途、云端/虚拟实例及复制限制、激活方式和期限；若不明确则先向微软核实。不通过则不部署。仅在相应权利明确后才考虑托管 CI 内临时实例。
2. 明确合法来源与镜像形态：优先官方 x64 Win11 Enterprise ISO（具体 edition/build/language、官方来源及预期 SHA256、字节数、获得日期、许可期限，核对可信摘要；不可只信同次下载计算的 hash）。若需已配置的 Guest，由维护者在授权环境完成安装、账户、必要激活，提供该实例的合规使用方案与镜像具体验证记录；不默认允许拷贝该实例。不得公开上传 ISO/VHDX、OS 盘、授权凭证或第三方下载令牌，不用 runner 系统盘复制。
3. 如初次配置必须联网，先在维护者自己的授权环境完成；当前 hosted 实验不增加 External/Internal/Default Switch、host vNIC、NAT 或互联网连接来完成安装；不跳过配置。已配置合法 Guest 的无 NIC 启动才进入本实验；若没有合规且可访问的介质和凭证，停止 G0，不为缺失材料消耗实际 OS CI。优先保留正常双平台工具链及已通过的 Ubuntu 隔离实验。

**G1：实际单 Guest 启动及控制（G0 通过后再实施，不是当前代码）**
- 独立手动触发实验，固定审核后的 commit，最小 contents:read 权限，不提供 fork/PR 自动取用介质或凭证。不得把媒体或凭证写入仓库、日志、artifact 或 cache。以本机已授权 Guest 为候选（托管临时实例仅在 G0 满足时可行）；拒绝未经授权的镜像、摘要/大小/版本不匹配、过期许可、不可用主机或未知资源。单 Guest Gen2、4GiB 静态 RAM、2 vCPU、64GiB 容量动态系统盘、Secure Boot Windows template、vTPM，无 NIC、无 DVD；不降低硬件要求。
- 资源预算（实施前复核）：宿主空闲 RAM≥6GiB、空闲磁盘≥70GiB 且另预留实际媒体/临时副本大小与至少 10GiB 宿主裕量，按实测文件体积计算，不预分配或下载不明大文件。仅一个实验实例，独立目录与唯一名称，以 VM Id/owned 路径做清理校验；不得删除原始授权介质、未知资源或全局配置。
- 采用已完成正常安装与用户配置的合法 Guest；对合法已配置且可复用的盘先校验来源和 SHA256，再按获准方式使用；可复制时先校验副本与源、使用后核对源摘要不变。封闭网络启动；host Running 只是前提，不是成功判据。通过 PowerShell Direct 用短期专用测试凭证发出 run/attempt 关联随机挑战，在 Guest 实际读取 OS caption/edition、版本/build、x64、系统启动状态及 NIC 数=0，并返回精确角色/nonce；凭证经受控环境提供、不得明文记录。不读取用户名、产品密钥、机器 ID、账号或令牌。返回内容采用 allowlist，不信任任意串口输出或仅宿主 Running 状态。
- 候选预算：G1 preflight ≤30s，合法本地媒体验证/准备 ≤300s（记录单独速率和字节数），已配置 OS 启动/Direct ready ≤300s、挑战 ≤30s，清理 ≤60s；独立 workflow 上限 15min，首次实测前仅设计阈值，不承诺完成时长。失败输出阶段/固定原因/耗时，区分 prerequisite、media、boot、Direct、identity、cleanup；不自动重试改变介质或扩大超时。不自动安装 OS，安装耗时不包含在此已配置 Guest 预算内。
- 正例为真实 Windows 11 x64 身份、实际命令挑战、零网络、配置复验及资源清理；负例至少覆盖许可/摘要/大小/版本缺失或不符、未知资源/额外 NIC/DVD、错误 nonce、Runner Running 但 Guest 无响应、错误 OS、Direct 失败/超时、清理失败。实施时用合成测试输入验证 fail-closed 及 bounded deadlines，真实验证至少两次独立且合规允许的实验，最终 head 双端必需 CI 后才合并，再验 main。若使用同一已授权实例重复重启，不冒充两个独立 hosted 实例；实际运行身份与媒介模式必须如实记录。
- 独立结果旗标：`windows_guest_os_booted`、`powershell_direct_proven`、`guest_zero_nic_proven`、`cleanup_proven`、`udp_test_executed=false`；硬件与系统实际验证分开，任何一项未执行保持未验证。此时不发送 UDP，不接入正式产品。

**G2 / G3（后续，不提前研发）**：G1 合格后按 §8.25 正例/排除侧 witness 三阶段拓扑，使用真实 Windows 与 Ubuntu guest；先验证网卡、路由、无默认路由/转发、真实 Windows IP_PKTINFO 及色散矩阵，再用当次正式 Rust 下载产物作受控测试。保持两 Private switch、四 attachment、无宿主 vNIC、不改变宿主防火墙和系统路由。待 P02.07 才由维护者完成真实 LAN/目标飞秋，不扩展 Win10 验收。

**当前结论与备选**：G0 尚未满足，未下载/安装任何 Windows 介质，未接受条款、未启动 Guest OS、未创建额外 workflow、未运行跨 OS UDP；本增量仅正式设计与已有验收证据。若评估版许可/配置不适合 hosted runner，维护者可选择已获授权的真实 Win11 测试机或专用自托管环境（隔离方案另行审核），也可明确将跨 OS Guest 资格延期至 P02.07、经维护者确认后推进 P02.05 默认关闭网络的 Daemon 集成；不悄悄改变 P02.04 的验收条件。C00/C02/C04 保持现状，不提前开发 GUI、文本/图片/文件或真实 LAN；已有双平台门禁不变。

## 9. P02.05 Daemon 发现集成

### 9.1 维护者决策与拆分（2026-12-24）

维护者确认产品交付优先，暂缓 §8.27 Windows Guest G0–G3 的 hosted 真实 OS/跨 OS 隔离实验；保留 PR #58 三轮空白硬件及 PR #57 Ubuntu scoped UDP 原证据。未验证项移入 P02.07 Win11/Ubuntu 实机验收清单，仍需明确授权的选中/排除接口、双向真实通信和隔离正/负例，不因延期而降低标准或将 P02.04/C00/C02/C04 标为完全 verified。Win10 延期不变。PR #59 已 squash main `76d5c8eb9765e941d6c1adf56c4607c67b6a2631`，[PR CI #202](https://github.com/valuetodays/lanlink/actions/runs/51515490865) 与 [main CI #203](https://github.com/valuetodays/lanlink/actions/runs/51515975074) 双平台 success。无需继续下载、安装 Windows 媒体或增加 Runner 实验。

| 增量 | 交付与验证 |
| --- | --- |
| P02.05A | 正式只读 `users` IPC/CLI，明确 disabled，无实际网络，严格 codec、错误、真实 Release 进程回归 |
| P02.05B | 单所有者设备表只读视图、明确有界分页/快照、保留原始名称字节并安全展示；拒绝不完整/不一致数据，不猜编码 |
| P02.05C | 真实产品 peer 事件 schema、有界 fan-out、新订阅无历史、快照/事件一致性与溢出及回归 |
| P02.05D | 显式授权的 Daemon discovery session 生命周期、定时调度及 transport；默认关闭；受控实际 socket/端口占用/取消/拓扑变化负例；具体启用配置与隐私边界再评审 |
| P02.06 / .07 | 当次产物综合验证与维护者真实 LAN/目标飞秋验收（含前述延期跨 OS 隔离） |

按小 PR 逐项完成；禁止提前开展后续消息/文件/GUI，不启用未知网络、不增加 CI 矩阵。

### 9.2 P02.05A 只读查询（实现待 CI）

复用本机同 UID/SID 鉴权、IPC v1 4-byte 长度头与 65536 payload 上限；标准 request `method:users`，`params:{}`，仍一连接一请求。新增独立严格 result，不混用 status 的 State 或 subscribe ACK。正常应答：

```json
{"v":1,"kind":"request","request_id":"r","method":"users","params":{}}
{"v":1,"kind":"response","request_id":"r","ok":true,"result":{"discovery":"disabled","total":0,"peers":[]}}
```

当前只允许 disabled/total=0/peers 空数组，任何非空、未知状态、缺字段、重复/额外字段、显式 null、错误关联 ID、错误版本或混合 result/error 均拒绝。保留既有 ErrorCode。尚不冻结 live peer 行 schema 或分页协议，B 先设计有界且不会静默丢数据的快照。当前 `total=0` 仅指没有观察数据，绝不等于局域网无设备。Daemon 共享 Session 路由直接返回明确 disabled，绝不启动网络线程/枚举网卡/打开 UDP；原生命周期及订阅不变，不使用合成事件作为设备。

Client 复用已认证 Linux/Windows native connection 和 bounded transfer（3s connect / 5s frame，绝对 deadline），单次请求、不隐式启停或重试；CLI `lanlink users [--json]` / `lanlink /users [--json]`，成功 exit 0，文本 `Discovery disabled; no devices observed.`，JSON stdout `{"ok":true,"discovery":"disabled","total":0,"peers":[]}`；无 Daemon exit 3、NOT_RUNNING stderr（JSON 模式固定同现有生命周期），不能返回假空列表或启动服务。日志仍仅固定命令结果/耗时，不输出网络数据。help 保留网络通信未实现说明。无需新增依赖或更改 IPC 端点。

验证：Core 成功/错误与严谨 schema 单测，Client 片段化 I/O 与关联负例、CLI 参数/文本 JSON 与错误测试；现有 hosted P01.05B 下载 Release 综合进程脚本新增独立禁用查询（两种语法、JSON/文本、原始 IPC、查询前后 daemon 缺失、查询后 status 仍 running 及已有 stop）。现有 fmt/Clippy/workspace tests、Release、真实进程权限/订阅/恢复门禁全跑，精确 PR head 双端通过才 squash；再 main CI。当前未验证，不宣称正式 LAN 或 Win11 Guest 实验。

**P02.05A 最终验收（2026-12-24）**：[PR #60](https://github.com/valuetodays/lanlink/pull/60) 精确 head `b9a169ade792b12e9361b0a753b1b924cac6c6e4`，[PR CI #204](https://github.com/valuetodays/lanlink/actions/runs/51518730904) Windows/Linux success（jobs 159217193226/159217192857）；已 squash main `d26d073c9d06d0427277e5971e6f07094b5b219e`，[main CI #205](https://github.com/valuetodays/lanlink/actions/runs/51519237531) Windows/Linux success（jobs 159218827161/159218827588），本增量实际核实 main HEAD 与双平台日志。PR/main 四项新增 users 单元测试全部通过，且当次下载 Release 真实进程均有 `[PASS] disabled users query, alias/text/JSON/native IPC and absent daemon`，原完整门禁通过。[PR 验收](https://github.com/valuetodays/lanlink/pull/60#issuecomment-8022214675)。仅 disabled 本机查询，未开启网络。

### 9.3 P02.05B1 不可变设备快照与分页纯核心（双平台 CI 通过）

B 拆为 B1 纯核心（本增量）及 B2 IPC/CLI 快照传输与所有者接入（后续）。B1 不更改 §9.2 disabled 响应、Session、native transport 或 CLI，不开启发现或使用 fixture 事件伪装为产品设备。

- 参考 P02.02 已验证的 `PeerTable`，不建立第二个可变设备表。`SnapshotSequence` 在未来单所有者执行点一次捕获当前表的整个稳定 BTreeMap 顺序（scope、IPv4 endpoint、原始 sender name、原始 host bytes）；`PeerSnapshot` 私有行 Vec 不可就地改变，持有对象值拷贝（包括 state、last_packet、last_observed 单调 Duration、options）。捕获不刷新时钟/状态，不执行发现、不持久化。真实调用方必须先按单所有者时钟处理到达数据与过期，再捕获；网卡授权仍在 transport/policy 层。观察是未认证身份/最近声明，不把 online 当可达。源校验/名称合法性复用原表和 envelope 的相同谓词，options 低 8 bit 必须零。
- 一实例所有者一个序列，从 1 单调分配 u64 snapshot ID，checked_add 溢出拒绝，不回绕；ID 不持久、不作为认证/设备标识，不允许跨 daemon 重启或跨所有者使用。在 B2 实现连接关联前，不对外发布 cursor。
- 表上限仍 4096，默认 1024；单次快照最多 4096 行、每名称/主机 255 原始 bytes，名称数据本体最多 2,088,960 bytes（不含 Rust 结构/分配器开销）；一次页面最多 32 条，最多 128 页。B1 仅单次 capture/collector，没有 daemon 多快照缓存或无限页队列；B2 必须单独冻结并发、存活时间及总内存预算，不能让每个 idle 订阅任意保存完整快照。
- `SnapshotPage` 含 id、total、offset、rows、计算的 next_offset。total=0 仍须提交一页 offset=0/rows=[] 方能完成；非空页 offset 必须是 32 的倍数且小于 total，行数严格等于 min(32,total-offset)，最后页 next_offset=None。拒绝 id=0、越界总量/offset/行数、无效来源/名称/options、页内非严格 key 顺序。页复制只来自同一个固定快照；`SnapshotCollector` 按连续 offset 接收，不接受触发缺失/重复/跨 ID/不同 total/跨页 key 重复或倒序；错误后永久拒绝，未完整结束不能返回完整结果。B2 解码错误或 IO 中断必须销毁整个 collector，禁止输出部分结果冒充全量。
- 行同时保留原始 byte key；为未来 IPC 候选编码提供 lowercase hex（无转义扩张，最多每字段 510 ASCII chars），CLI 候选展示 printable ASCII，反斜杠、双引号、非 ASCII 与控制字节统一可逆 `\\xNN` byte escape，不猜 GBK/UTF8、不执行终端控制；真实中文自然展示方案留后续编码评审。名称、地址及 peer 数据不进入默认日志。B2 必须以实际序列化的最坏帧校验 65536-byte bound，只传 raw hex 而非附带重复的 display 字符串，并严格拒绝未知/不可解析 schema；本轮没有定义 live wire 格式、没有测量 IPC 帧体积。
- 测试：空页/未接收页区别、1/31/32/33/64/65 行全量和稳定顺序、非法 offset、真实表中 EXIT/forget 后旧快照不变、ID 跨代/缺页/重叠/不同 total/重复/错误后不可恢复、ID wrap 拒绝、非法页和原始名称、最大名称/页/总量边界及非 UTF8/双向控制字节安全展示。现有原始表和 Release users 回归不变。无新增依赖，保持双端必需 fmt/Clippy/workspace/Release 及实际进程门禁；未完成 CI 前不标 verified。

**B1 最终验收**：PR #61 squash main `eafbc9591aa2861003a201e40863fcaf6aa794f0`；精确 PR head `ed2e984b09ca38765dcfeede4b41f29f0a017e6e`，[PR CI #207](https://github.com/valuetodays/lanlink/actions/runs/51521484773) 及 [main CI #208](https://github.com/valuetodays/lanlink/actions/runs/51521966339) 均 Windows/Linux success，查验两平台日志均七个 snapshot 测试通过、下载 Release 的 disabled users 真实进程回归通过。首次 #206 格式门禁失败，修正后重新执行，未跳过。详见[最终记录](https://github.com/valuetodays/lanlink/pull/61#issuecomment-8022701391)。仅证明 B1，不证明 live IPC 或真实 LAN。

### 9.4 P02.05B2a 分页 wire codec 与显式结束帧（双平台 CI 通过）

将 B2 划分为 B2a 纯 IPC codec/完整性校验、B2b 实际 session/client/CLI 接入；B2a 不改变 disabled 用户查询的实际行为，不启用发现、不开 socket，不增加依赖。

- 复用 v1 length-prefix IPC framing、64 字符 request_id、65536-byte JSON payload 上限以及严格对象解析。一个 users 请求使用相同 request_id 的一系列 response。成功 result 页对象严格为 discovery="enabled"、stage="page"、snapshot_id（非零 u64）、total（0..4096）、offset、peers；每页最多 32 行，最多 128 页，空快照须有一张空页。行字段为 interface_scope（u32）、ipv4（规范 IPv4 字符串）、port（u16）、name_hex/host_hex（小写 hex，原始字节每字段 1..255）、state（online/stale/offline）、last_packet（u64）、observed_secs（u64）、observed_nanos（0..999999999）、options（u32，低八位为零）。不重复发送显示名，不猜字符集。时钟数值仅为所有者单调时间，不能理解为 UTC 时间。
- 最后另发 success result 对象 discovery="enabled"、stage="complete"、snapshot_id、total。仅最后一页并不代表完成，结束帧必须与完整 collector 的 ID 和 total 一致；拒绝缺页、重复、混合代、逆序、畸形对象、未知字段、非规范 hex、错误来源和超界。旧 disabled 与结构化 error 完全沿用 §9.2；中途 error 丢弃已接收页面，不输出部分结果。解析错误为终止状态，不能继续拼接。
- B2b 同一经本机权限门禁的连接仅允许一个 users 请求，终止后关闭，不支持持久 cursor、跨连接恢复或重启后复用。拟全 daemon 仅一个 active snapshot stream（同一刻至多一份不可变快照、逐页生成，不预先排队所有 frame），并明确一次查询绝对时间预算、每帧剩余预算及取消/断连释放；预算待 B2b 依据实际 transport 调度与 worst-case CI 确定，不修改现有生命周期 IPC 超时。客户端仅保留一个 collector，发送端不可长期阻塞 Daemon owner；实际并发限制、Windows pipe 正常结束和资源回收是 B2b 门禁，不是 B2a 已验证能力。
- 本增量测试：最大名称/数字/页及 request_id 序列化确实满足 65536-byte 上限；空/多页必须显式结束；混合/缺失/重复/错误结束、严格行和 envelope、旧 disabled/error 与中途 failure。现有双平台 Release disabled users 实际进程回归继续执行；尚未接入 live users IPC、未验证真实跨机器设备列表。

**B2a 最终验收**：PR #62 squash main `2328c9812caf5a212103fa710942723314508e34`；精确 PR head `085be27cb64d7077f2cf9c7d132d40bbd3bf0e0e`，[PR CI #211](https://github.com/valuetodays/lanlink/actions/runs/51523289023) Windows/Linux success（jobs 159231943037/159231943524），两个日志五项 codec 测试及下载 Release disabled users 回归通过；[main CI #212](https://github.com/valuetodays/lanlink/actions/runs/51523809908) 双平台 success（jobs 159233598197/159233598585），main HEAD 与 run 已核验。#209 rustfmt、#210 strict Clippy 失败，修正后完整重跑，无豁免。[最终 PR 记录](https://github.com/valuetodays/lanlink/pull/62#issuecomment-8023005302)。无实际 live IPC。

### 9.5 P02.05B2b1 正式查询客户端与 CLI 完整快照输出（双平台 CI 通过）

B2b 分为 b1 接收/呈现、b2 daemon owner/session 逐页发送及原生 IPC 验证；本次只改变客户端与呈现层，Daemon 仍回 disabled，不能从非产品 fixture 假造实际发现状态。

- 使用原已认证本机 native connection，一次发送 users，逐帧解码到 UsersReader，只有匹配完整结束帧才返回 QueryResult::Snapshot；disabled 与 error 保持现有契约。IO 截断、超时、解析错误、中途结构化失败丢弃 collector，CLI 不写部分成功 stdout。完成/失败后 connection 随所有权释放，不追加请求、重连或自动启动。
- 原 Daemon poll loop Linux 50ms、Windows 10ms，最多 128 页仅每页一轮在 Linux 就需约 6.4s，现有 5s 一次交换不能直接套用。候选查询连接 3s、exchange 20s 绝对截止（总计最多 23s），请求写与首次响应共享原 5s，后续每帧 min(5s, 总剩余)，收到数据不延长总截止；解码后再次检查帧 deadline。止于完成 marker 不读 EOF（避免 Windows drain 与 client 等待互锁）。此值待 b2 实际 worst-case native IPC 验证，不是已测传输耗时；不修改 status/stop 或 subscription 时限，不延长 disabled 首帧期限。
- CLI enabled JSON 单对象：ok, discovery="enabled", snapshot_id, total, peers；行字段与 §9.4 wire row 相同，省略 stage/offset，原始 name/host 只输出规范 lowercase hex。文本使用固定状态、scope/endpoint 和安全可逆 byte escape，标明 observations 非认证身份。空 enabled 与 disabled 不混同。无原始名字、地址或正文写入默认日志；只有 stdout 可呈现结果。JSON 每行只使用规范 IPv4、数字、固定 enum 与 hex，不插入任意原始字符串；收集完成后逐行序列化，不额外复制整份快照。输出 IO 故障仍按原 CLI 规则失败。
- client 单测覆盖片段化、空/33/4096 行完整与缺失结束、原始顺序、中途 error 及已过期 deadline；CLI 测试 disabled/not-running、空 enabled、非 UTF8/引号/反斜杠/双向控制字节展示及精确 JSON。现有 Release 实际进程 disabled 回归仍全量执行。最大快照仅内存传输单测，不证明 native socket/pipe 时延或 active-stream 资源回收；b2 负责这两项，仍不启用网络。

**B2b1 最终验收**：PR #63 squash main `78dd079542fa419c8478ec218a44b3d4dc55c787`；精确 PR head `5b2cbd7ca1a6877b1c4ccef8cb03a5d066556117`，[PR CI #214](https://github.com/valuetodays/lanlink/actions/runs/51525581835) Windows/Linux success（jobs 159239419742/159239420060）；[main CI #215](https://github.com/valuetodays/lanlink/actions/runs/51526094449) Windows/Linux success（jobs 159241075788/159241076197），四份实际日志均六项 users client/CLI 测试成功和下载 Release disabled users 查询 PASS。本增量核实 main HEAD；#213 rustfmt 失败修正后全量重跑，无豁免。[PR 验收记录](https://github.com/valuetodays/lanlink/pull/63#issuecomment-8023384678)。未证明实际 enabled IPC 性能。

### 9.6 P02.05B2b2a 单所有者快照发送状态机（双平台 CI 通过）

为保持小增量，b2a 接入真实 Daemon Session 与平台共同 owner，以可控分片 transport 单测验证状态和资源边界；b2b 再通过独立测试 namespace 的真实 socket/pipe 进程验证 enabled 流、最大快照耗时与回收。产品仍默认 disabled；本步没有网络 enable 参数、环境变量、模拟产品设备或 socket 开启。

- 每个 native Instance 一个 UsersOwner，含 Option<PeerTable>、SnapshotSequence、Weak lease；disabled 时 table=None。未来 P02.05D 仅允许经授权的 discovery session 在同一 owner 执行点更新此表，不创建第二可变设备表，不从 IPC 启用；真实更新、过期及授权变更仍待 D 接入。本轮非空表仅单测构建，未实现真实发现。
- users 请求解析后，在 owner 同一线程捕获整个 immutable snapshot。一个 Session 独占一个 Rc lease；owner 只保留 Weak，第二个 enabled 查询在 capture 前拒绝 RESOURCE_LIMIT，不排队、不阻塞其他命令。解除订阅/移除 session、异常或实例停机时所有权释放；Windows 最终帧仍保留 lease 至原 drain 关闭，避免在结果未交付前再占用下一份。stream 无缓存、不跨连接续传。
- 每次 poll 至多生成/写完一个 pager response 或 completion，单次只保留一个 frame，片段 I/O 不阻塞。Windows native overlapped adapter 仍可有一个 owned write buffer 与一字节额外输入 probe。首帧共享原 request 5s deadline，后续 min(5s, 原 accept 时刻+QUERY_BUDGET=20s)，无进展延长；非末帧写完后下次 owner tick 再生成下一帧。Linux 完成后 close，Windows 原 drain 受最终 frame deadline 限制。EOF、额外输入、断连/写失败、超时只关闭该会话，未完整接收不会向客户端发布成功，stop/status 与原订阅流程保留。
- 合成 transport 测试：4096 行最大长度名称、多页有序与捕获后源表清空不影响结果、空快照；阻塞首帧期间第二查询 RESOURCE_LIMIT、status 正常、断连后新 ID；额外输入、当前帧/整个快照截止失效不睡眠；Windows-style drain 持有 lease、关闭释放、disabled 兼容。实际 native enabled IPC 时延、stop/订阅与慢 reader 并发以及真实 OS 断连清理在 b2b 验证；CI 保持已有 Release disabled 真实进程门禁，不扩大矩阵。

**B2b2a 最终验收**：[PR #64](https://github.com/valuetodays/lanlink/pull/64) squash main `d5965271dc43179e50f5e768528b7b711a75f971`；精确 head `31a59a1b2e00e84a33dd24c3f755b296e7b350cd`，[PR CI #217](https://github.com/valuetodays/lanlink/actions/runs/51531538663) 及 [main CI #219](https://github.com/valuetodays/lanlink/actions/runs/51535980804) Windows/Linux success。核查 main jobs 159273243667 / 159273244129 实际日志，四项 Session 新测试及下载 Release disabled users 回归均 PASS。未验证实际 enabled native IPC。

### 9.7 P02.05B2b2b 原生 IPC 快照进程验证（双平台 CI 通过）

- 不改变正式 Daemon disabled 或 CLI endpoint：仅 cfg(test) 的独立 Daemon test harness 子进程安装合成 PeerTable（0 或 4096 行，最大 255 字节名称及主机、确定稳定 key）；PID 派生独占 test-users namespace。IPC crate 新增 opt-in native-test-fixture feature（Daemon dev-dependency），只允许有界 ASCII test- namespace，复用真实 OS 权限、owner 验证及生产 users collector/时限；无环境变量或命令切换生产 namespace，不增加外部依赖，不打开网络。
- Release test harness 使用同一平台 Instance、Session、原生适配器及生产客户端 exchange；完整空及最大快照断言内容、顺序和 ID，记录单调耗时。客户端真实收首张 page 后暂停读取，验证第二请求 RESOURCE_LIMIT、status 与订阅 ack 正常，断连回收并重新完整查询；另一个非读客户端持续持有句柄，等待 server 自动释放并再次查询；最后活动传输期间 stop 完成并验证端点消失。状态同步由测试子进程仅打印 ACTIVE/IDLE/READY 事件，等待有界，不固定 sleep 猜测何时 capture。默认 workspace 仍运行普通单测；显式双平台 CI 运行 Release test harness。既有下载真实 Release binary disabled 回归不变。
- 不将 fixture 结果当作正式 enabled LAN、设备身份或 20 秒预算的最坏情况保证；仅在 native 双平台实际最大名称/数量及指定故障下记录耗时。候选预算不预先延长；如 CI 失败先分析 native poll/IO/资源释放。当前环境无 Rust 工具链，实际 PR 与独立 main CI 尚未通过前不标 verified，不进入 P02.05C。

**B2b2b 最终验收**：[PR #66](https://github.com/valuetodays/lanlink/pull/66) squash main `a0e35fbb2769add21f3aa01f8f5a2d0e4ce1e4a5`；精确 head `9002a6aaa3522c5e79c82a1a4954f6361dec584e`，[PR CI #220](https://github.com/valuetodays/lanlink/actions/runs/51540017260) 与 [main CI #221](https://github.com/valuetodays/lanlink/actions/runs/51540617761) 双平台 success。main jobs 159288394568/159288395011 实际日志均完成 0/4096 行、慢读 busy/status/subscription、断连、超时后回收再查询、活动 stop 与下载 Release disabled 回归。main Ubuntu 空 101.275ms、最大 6.470851/6.469753/6.470793s、停读回收 5.304658s；Windows 空 36.329ms、最大 2.686318/2.675359/2.678318s、停读回收 5.022783s。与 [PR 测量记录](https://github.com/valuetodays/lanlink/pull/66#issuecomment-8025750266) 一致；保留 20s 候选总交换期限，非高负载最坏性能保证。P02.05B 本地只读快照链路 CI 验收完成，不证明真实 LAN。

### 9.8 P02.05C1 设备语义事件 codec 与有界 fan-out（双平台 CI 通过）

C 拆为 C1 严格 wire schema 与 transport-neutral Hub、C2 正式 client/CLI typed event 展示、C3 同一 owner 表变化与 native IPC 订阅/快照/溢出集成验证。D 才接入真实受权网络、配置和调度。C1 不向正式 Session 注入合成 peer 事件、不改变现有 fixture.message、status、stop、users 或 CLI 输出。

- 与已有 v1 event envelope 一致：v=1、kind="event"、subscription_id、event_id（1..64 合法 ASCII identifier）、type 与 data；只允许六种事件 peer.discovered、peer.updated、peer.stale、peer.offline、peer.reappeared、peer.forgotten，精确对应 PeerTable ChangeKind。data 严格为 interface_scope、ipv4、port、name_hex、host_hex，与 B 快照 key 同字段/原始字节规则（共享校验和 lowercase hex）；拒绝未知类型、错误版本/关联、重复/额外字段、非法来源、非规范 hex/IPv4。事件不是认证身份；Forgotten 表示遗忘或授权失效，不等于对方明确离线。
- 事件是有序语义变化通知，而非完整 row patch 或精确复制日志：无状态、packet、observed 或 options payload；无语义变化的 refresh 不发事件，查询快照仍是完整当前状态来源。同一 observe 可产生 stale 后 reappeared，不读取最终行来伪造两个历史状态；严格按表返回顺序发布。新订阅无历史，无跨连接 replay、持久 cursor 或原子 snapshot+subscribe 保证。需要完整视图的消费者订阅后查询、变化时重新查询；溢出或断线视作失去连续性，重新订阅及查询。C3 验证通知和最终快照状态，不承诺每个历史通知内容等同之后捕获的当前行。
- 复用 Hub 单 owner 31 subscriber、每队列 64 frame/1MiB 含长度头、每 session 最多一个 in-flight frame 的原预算和同一单调 event_id（包括 fixture）。发布前验证 key，零 subscriber 亦拒绝非法输入；分发前有界预编码，失败不消耗 ID 或部分发布；单个慢订阅者终止 overflow 并清空，其他正常，不增加无界缓存。
- 新增 codec 正常/最大 key/原始字节/非法 envelope/字段/来源/关联与 fixture 相互拒绝；Hub 合成表真实 transition 顺序、早晚订阅、refresh 无事件、Forgotten、混合类型共享 ID/队列、慢订阅 overflow 与恢复测试。无新依赖；现有双平台 CI、原生快照及下载 Release 回归继续全跑。本地无 Rust 工具链，以精确 PR 和独立 main CI 为验收证据。


**C1 最终验收**：[PR #67](https://github.com/valuetodays/lanlink/pull/67) squash main `4d94b874aa7332671a2a276b9ced9fca9dca84db`；精确 head `cdc88a25636f69d03273eb82330d8f9be32e6643`，[PR CI #223](https://github.com/valuetodays/lanlink/actions/runs/51546627888) 与 [main CI #224](https://github.com/valuetodays/lanlink/actions/runs/51547272892) Windows/Linux success。main jobs 159310402358 / 159310402663 实际日志四项 C1 codec/Hub 测试通过、0/4096 行原生快照回归通过。#222 rustfmt 失败修正后全量重跑；[最终 PR 记录](https://github.com/valuetodays/lanlink/pull/67#issuecomment-8026823794)。未验证实际 peer 事件 native IPC。

### 9.9 P02.05C2 正式 IPC client 与 CLI 事件展示（双平台 CI 通过）

- `Subscription::receive_next` 返回 typed `SubscriptionEvent::{Fixture, Peer}`，仍使用原专用已认证连接、同一 v1 frame 上限和相同 subscription_id 校验。复用 C1 严格 decoder；有界尝试 fixture/peer 类型，未知 type、非法字段、错误关联仍返回 INVALID_FRAME；版本错误与关联 terminal response（含 SUBSCRIPTION_OVERFLOW）仍沿用原错误语义。不得接受第二次成功 ACK。一次只消费一个新事件，无重连、历史或新缓存。
- `listen` 与 `receive` 共用 typed event 展示；前者连续输出、后者仍只接收首条新事件。fixture 的 JSON/JSONL 与文本逐字保持不变。peer JSON/JSONL 为 C1 原 v1 envelope（type 与 key 五字段，name_hex/host_hex），一事件一行。peer 文本为 `peer.discovered scope=1 endpoint=192.0.2.1:2425 name="..." host="..."`（其他事件使用对应 type）；复用 B 快照 ASCII byte escape，双引号、反斜杠、非 ASCII 转义，wire 已拒绝非法控制字节；不猜编码、不将不可信名称当认证身份。
- 维持原建连、握手、等待、分帧、Ctrl+C、stderr 错误及退出码、日志隐私和 stdout 阻塞限制。事件仍不是完整行或消息正文，不声明原子快照/订阅一致性；完整视图仍需 users 查询。
- 增加客户端六类型/最大 key/错误版本与关联、非法 schema、未知类型、溢出 terminal 测试；CLI 混合 JSONL 精确 schema、安全文本六类型测试。普通 Release CLI 合成 fixture、快照和历史双平台回归全跑。无 Rust 本地工具链，待精确 PR 与独立 main CI；本轮不改 daemon owner 或 native 发送路径，不向生产注入 peer 事件。C3 负责实际 native peer event/snapshot 一致性、断连及溢出验证；D 才开启授权发现网络。


**C2 最终验收**：[PR #68](https://github.com/valuetodays/lanlink/pull/68) squash main `81c5c9bb1646d14f99e524c2f936cd6112528123`；精确 head `bed680ac4fa01c3c36540e55d65f9f810e39cc6d`，[PR CI #225](https://github.com/valuetodays/lanlink/actions/runs/51550556634) 与 [main CI #226](https://github.com/valuetodays/lanlink/actions/runs/51551158275) Windows/Linux success。main jobs 159323294602 / 159323295511 实际日志三项 typed client/CLI 测试及原生 4096 快照、普通 Release CLI 订阅与 disabled users 回归通过。[PR 验收记录](https://github.com/valuetodays/lanlink/pull/68#issuecomment-8027456956)。未验证 native peer event 传输。

### 9.10 P02.05C3a 同一 owner 与原生 peer event 通路（双平台 CI 通过）

- C3 分为 a（同表变化、native 事件与快照、确定性批量溢出及恢复）和 b（真实慢读/快读并发隔离与订阅容量回收压力）。本轮无真实网络权限、无生产启用事件。沿用 test harness 的独占 test-peers namespace；仅 cfg(test) 子进程通过私有 stdin 固定命令，在同一 owner poll 中修改快照所使用的 PeerTable 并按实际 changes 顺序发布到现有 Hub；不另建表、不伪造 PeerChange、不在产品 IPC 接受 fixture 命令。候选 hook 暂仅编译进测试，D 负责正式授权生命周期调用。
- native-test-fixture 新增 subscribe 使用 namespace gate，复用正式认证 native connector、握手、typed receive/error 方法。生产入口不变。真实子进程双平台 CI 用同步确认而非固定 sleep 猜测事件时机：首订阅、发现/更新/过期/重现/退出/遗忘，quiet refresh 无通知，晚订阅无历史，共享 event ID，逐步查询完整快照核对状态；固定 65 个实际 table transition 在一次 poll 之间触发 64-frame 预算终止，客户端收到 SUBSCRIPTION_OVERFLOW 后完整查询，重订阅并验证后续新 event ID、stop 和 EOF。原快照 4096 行与 Release CLI 回归仍执行。
- 此为有界批次确定性溢出，不是 OS buffer 压力或实际慢读隔离的证明；C3b 另验快连接继续接收、慢连接终止、回收容量与重订阅。CLI 真实 peer 事件展示仍由 C2 单测证明，C3a 直接使用正式 typed IPC client，非生产 CLI 注入。无新增依赖；本地无 Rust 工具链，精确 PR 与独立 main CI 通过前不标 verified。


**C3a 最终验收**：[PR #69](https://github.com/valuetodays/lanlink/pull/69) squash main `46d4b6b525601a1a1355526c9c502c56978e8f8c`；精确 head `cb3eedb8facc95b5a21e7b174583710d484f644b`，[PR CI #228](https://github.com/valuetodays/lanlink/actions/runs/51555195170) 与 [main CI #229](https://github.com/valuetodays/lanlink/actions/runs/51555795732) Windows/Linux success。main jobs 159338617324 / 159338617664 实际日志原生 peer 六变化、快照一致性、确定性 batch overflow、重新查询/订阅及 stop PASS（整场景 Ubuntu 2.319076053s / Windows 678.1937ms，非单事件延迟），4096 快照、原 CLI/disabled users 回归通过。#227 两处 rustfmt 换行修复后完整重跑；[PR 验收记录](https://github.com/valuetodays/lanlink/pull/69#issuecomment-8028189687)。

### 9.11 P02.05C3b 原生慢读隔离、容量回收与重订阅（双平台 CI 通过）

- 在 C3a 独立 cfg(test) test-peers namespace、同一 owner PeerTable、Hub 与实际 native Session 上增加独立 Release 压力测试，不修改任何生产队列、超时或网络开关。16 批各 32 个最大名称/主机 255 字节的实际 table discovered 变化（总 512，合成时间 0，避免时钟老化干扰）。每批快客户端经正式 typed client 完整校验连续 event_id、key 与原字节才发下一批；慢客户端握手后持有句柄不读取事件；每四批 status，中途及最终一致性快照。单批小于 64-frame 队列，区分 C3a 的确定性瞬时溢出与真实 OS 背压。
- 慢连接保持未读句柄时，必须能够补入 30 个新订阅与原快客户端合计 31，32nd 返回 RESOURCE_LIMIT；status 仍可用，证明服务端已自动回收慢订阅占用。随后读旧句柄，只接受连续严格前缀及明确 SUBSCRIPTION_OVERFLOW 或 DISCONNECTED 终止；不接受缺口、静默续传或 TIMEOUT。OS 可能保留未读缓冲或丢弃，明确记录实际终止、前缀数及耗时，不断言跨平台缓冲语义相同或把断连归因于单一内部错误。
- 释放新增订阅后新建 recovered，快订阅与 recovered 收同一新增 event_id，无历史，完整快照 513 行，stop 和 EOF 正常。保留原有 C3a、4096 快照及下载正式 Release CLI 回归。此为指定负载实际 CI 隔离及容量验证，非任意 OS 负载下性能 SLA、不证明真实 LAN。无新增依赖；本地无 Rust 工具链，精确 PR 和独立 main CI 前不标 verified。


**C3b 最终验收**：[PR #70](https://github.com/valuetodays/lanlink/pull/70) squash main `4564f09ec920a98f44d1ad03584a586a45c6cd38`；[PR CI #230](https://github.com/valuetodays/lanlink/actions/runs/51556823749) 与 [main CI #231](https://github.com/valuetodays/lanlink/actions/runs/51557421496) 双平台 success。main jobs 159343985003 / 159343985400 实际日志均完成快读 512 最大名称事件、status 与快照、慢读句柄保持期间回收至 31 个订阅容量、重订阅及 stop。Windows 旧连接 DISCONNECTED 前缀 0/512，整场景 7.2114327s；Ubuntu DISCONNECTED 前缀 93/512，整场景 30.8994261s；C3a、4096 快照及下载正式 Release CLI disabled 回归通过。[PR 验收记录](https://github.com/valuetodays/lanlink/pull/70#issuecomment-8028441701)。仅证明指定 CI 负载，不改变实际 LAN 验收边界。

### 9.12 P02.05D1 权威设备表只读借用与快照授权失效隔离（双平台 CI 通过）

- D 分阶段：D1 调整快照所有权边界；D2 接入单一授权 DiscoverySession 的 owner poll、按序发布、退出与失效生命周期（包括订阅连续性终止）；D3 具体 opt-in 启用配置和隐私边界评审后，才连接实际受控 UDP、端口占用/取消/拓扑变化负例。各增量独立 CI，不提前打开正式网络。
- P02.05B2b2a 的 UsersOwner 原预留 Option<PeerTable>；现有 network DiscoverySession 已持有 scheduler 唯一权威表，并提供 peers() -> Option<&PeerTable>。D1 移除 UsersOwner 的表所有权，仅保留实例级 SnapshotSequence 与 Weak lease；每次 Session::poll 按需借用调用方提供的 Option<&PeerTable>。None 仍为 disabled，Some(empty) 为真正空快照。只在 capture 时生成既有有界不可变快照；无重复可变设备表、无 clone table、无共享缓存。
- 两平台 Instance 的合成表迁到 cfg(test) PeerFixture；既有私有测试入口、同表 changes 顺序发布与 native IPC 验收路径不变。正式构建固定传 None，未加入任何配置、网络依赖、UDP 或身份数据。未来 D2 在同一 owner tick 先更新/发布真实 session changes，再将其 peers() 借给各 IPC session；不得将合成 fixture 当生产授权。
- 若既有未完成快照的 source 在后续 poll 消失，关闭该连接且不再发送完成帧；移除 session 立即回收 snapshot/lease。完成帧已全部交给 transport 时保留既有 bounded pipe drain。普通表变化（包括清空）仍保持冻结快照语义。D2 必须保证失效 tick 可观察、旧 peer 事件订阅终止且无无缝跨授权周期续传；本轮不实现授权会话生命周期。
- 新增确定性测试：已发送空快照 page、尚未 complete 时 source 消失，返回 Close，客户端只有 Pending，lease 释放；后续 disabled 及恢复后新 ID 验证。原有最大 4096、slow/busy、deadline、drain、native snapshot/peer event 及 Release 回归继续运行。无新依赖；本地无 Rust 工具链，精确 PR 与独立 main CI 通过前不标 verified。


**D1 最终验收**：[PR #71](https://github.com/valuetodays/lanlink/pull/71) squash main `e292460fc3314c9b047e464deba8d76a83fa2bed`；精确 head `cb83efe2fc53e89f026dd69c4cec425b2288d20b`，[PR CI #232](https://github.com/valuetodays/lanlink/actions/runs/51562606616) 与 [main CI #233](https://github.com/valuetodays/lanlink/actions/runs/51563267836) Windows/Linux success。main jobs 159363476310 / 159363476806 实际日志均确认 revoked_source_closes_partial_snapshot_and_releases_lease、maximum_snapshot_frozen_across_ticks_and_empty_is_distinct、4096 快照、512 最大 key 事件、31 个订阅容量回收、下载 Release disabled users 通过。[PR 验收记录](https://github.com/valuetodays/lanlink/pull/71#issuecomment-8029372838)。未开启网络。

### 9.13 P02.05D2 单一发现会话生命周期与失效隔离（双平台 CI 通过）

- Daemon 接入 workspace 已存在的 lanlink-network（只增加内部依赖边，不引入第三方 crate）。共享 DiscoveryOwner 持有至多一个已绑定、已授权 Source；生产 Source 实现直接委托 DiscoverySession 的 poll/peers/stop/abort。实际入口在本机 IPC ownership 获取后仍明确构造 None，不枚举或自动选择网卡、不绑定 UDP、不构造身份、不从 IPC 启用。D3 才评审配置及真实 socket 入口。
- 同一 owner 循环内先用单调 elapsed 调度源，按返回顺序将真实 PeerChange 发布至既有 Hub，再借唯一权威表处理两平台 IPC；不增加线程、队列或第二张表、不改变轮询间隔、分页和传输预算。已存在的网络 Source 限制每 tick 的 receive attempts，不声明 native 路由/地址查询的硬实时上限。
- Source poll 出错、peers() 不可用或任何发布失败：不可恢复地 abort/drop source，清除 Hub 所有旧订阅队列而保留单调 ID（订阅是混合类型且无跨失效周期连续性）；Session 在写出任何旧 in-flight 数据前检查订阅有效性并关闭。已进入 OS 缓冲的字节不可撤回，客户端可能收到连续前缀然后 DISCONNECTED；不生成伪造离线事件或新 wire 错误码。未完成快照沿用 D1 关闭及 lease 回收；status/stop、后续 disabled users、新订阅仍可用；失败只记录一次固定事件名 discovery_revoked，不记录原始错误、网卡、地址、身份或正文。不自动重试、重新授权或切换网卡。
- 正常 Daemon stop / Ctrl+C 经原有 owner loop 返回后，尝试一次 source.stop（原 native Session 尝试 EXIT 后必关闭，包括失败）；不发布 shutdown changes、不再轮询 IPC；失败记录固定 discovery_exit_failed。异常 IPC / 日志错误通过 Drop abort，无额外发送，释放本机 IPC 所有权。没有执行 real UDP 的 D2 测试。
- cfg(test) 原 C3 peer 子进程改用同一 DiscoveryOwner 的私有 stdin 合成 Source，仍由唯一 PeerTable 产生真实 changes，不改变正式客户端；保留 C3a、C3b、4096 snapshot 及 Release disabled 回归。新增普通 workspace native process revoke 测试（事件、快照、旧连接终止、status、disabled 查询、新订阅、stop、端点释放），以及 source stop 成功/失败仅一次、异常 drop abort、source 消失后保留 ID/新队列、丢弃 in-flight frame 单测。精确 PR + 独立 main CI 通过前不标 verified；D3 的实际授权、隐私边界、真实 socket/端口冲突、取消及拓扑变化仍未验证。


**D2 最终验收**：[PR #72](https://github.com/valuetodays/lanlink/pull/72) squash main `79ac4af3ec6a7ba72396e9ab08e1378ce7c60615`；精确 head `dc9fa7fb4f2d3de878395c256c89bd031d8394c6`，[PR CI #234](https://github.com/valuetodays/lanlink/actions/runs/51567407331) 与 [main CI #235](https://github.com/valuetodays/lanlink/actions/runs/51568014284) Windows/Linux success。main jobs 159379424915 / 159379425393 实际日志五项 graceful stop/abort、vanished source、revoked snapshot/queued frame、native source revoke 测试通过；4096 快照、六事件、512 最大 key 快读、31 个容量回收及下载 Release disabled users 均通过。[PR 验收记录](https://github.com/valuetodays/lanlink/pull/72#issuecomment-8030126657)。合成 source 验证，不代表实际 UDP。

### 9.14 P02.05D3a 前台显式授权配置与启动失败保护（双平台 CI 通过）

D3 分为 D3a 明确启动参数/隐私边界及原生 bind 接线、D3b 隔离 Linux Daemon + CLI 实际收发与端口占用/取消/拓扑失效负例。Windows Guest 资格仍暂缓，Windows 真实授权发现留 P02.07；不得因 CI 编译或负例通过宣称已验证。普通 CI 禁止选择任何 runner LAN 网卡或发 LAN 报文；正式默认启用、系统身份公开、多网卡、后台持久配置均不是本轮范围，若将来改变需维护者确认。

- D3a 候选语法（仅受控环境，实际正向 D3b 验收前不推荐运行）：

```text
lanlink-daemon --foreground --discover INDEX IPV4/PREFIX NAME HOST --ack-plaintext
```

  必须完整且精确顺序；INDEX 非零 u32、IP 为规范 IPv4 host，PREFIX 规范十进制 /16–/30；复用 Core Subnet 校验拒绝 loopback、网络/广播地址及不可用范围。NAME/HOST 两个用户明确给出的非秘密别名（1..64 ASCII 字母数字、点、下划线或连字符），不自动读取系统用户、机器名、IP/硬件标识生成身份。两个别名是明文线上声明并可能出现在进程命令行，不是认证身份，不应填真实个人信息或秘密。必须显式 --ack-plaintext，仅对已获授权的单一受控子网使用；不改变既有 scope、路由、端口或协议。无配置文件、环境变量启用、后台开关、IPC 热启用、自动迁移或自动重试；普通 --foreground、内部 --background 与 lanlink start 仍完全 disabled。用户可用已有 OS 网络管理工具查看 index/address/prefix，不自动选择。
- 在本机唯一 IPC owner 获取后才调用 DiscoverySession::bind，由既有 native authorization 完整 snapshot、网卡身份、地址状态、路由预检及 scoped UDP 约束；bind 失败无 READY、退出 1、RAII 回收 IPC，不静默降级；非法命令退出 2、不 echo 参数。区分实际 io::ErrorKind::AddrInUse 的 UDP 端口错误与 IPC ownership 错误，其他错误固定 discovery startup rejected（包括可能由 OS 返回 PermissionDenied 的占用情形，不伪造原因）。只记录固定事件名，不记录身份、参数、地址、原始 OS 错误或报文。READY 表示本机服务已成功构造（显式启用时 bind 已完成），不是发现对端的保证；首次 poll 负责 ENTRY，后续运行时失效沿用 D2 fail closed。取消早于首次成功 poll 时 abort 而不发 EXIT。正常退出仍尝试一次 EXIT；不声称送达。
- 报文 seed 暂用 UNIX epoch 秒数的十进制，不持久化、不是身份、不保证快速重启或回拨序列唯一；会话中原有 checked increment 与单调时钟调度不变，飞秋兼容性留后续实测。CLI users/listen/status/stop 协议不变，仅修正文案说明 default disabled。
- 新增配置解析正常/边界/隐私负例、取消先于首 poll 的 stop/abort 单测，真实 Daemon binary 非法参数 exit=2、不输出 READY/私密参数（使用零 index/loopback 双保险，不打开 UDP）。已有全量双平台和独立 main gate；本地无 Rust 工具链。实际正向启用、端口冲突、真正 network namespace 的 IPC/UDP 一致性及拓扑撤销仍待 D3b，不在本轮标 verified。


**D3a 最终验收**：[PR #73](https://github.com/valuetodays/lanlink/pull/73) squash main `dcf4223183db80fc4b57e398207ffdeee00bbb24`；精确 head `d69e184cc037fc7c95c404ce520d742cb4ce3f7a`，[PR CI #236](https://github.com/valuetodays/lanlink/actions/runs/51569863036) 与 [main CI #237](https://github.com/valuetodays/lanlink/actions/runs/51570488413) 双平台 success。main jobs 159387730819 / 159387731369 实际日志确认 explicit candidate/legacy disabled、privacy/scope、pre-poll cancellation、real malformed process、native source revoke、4096 snapshot、512 events、31 subscription reclaim、Release disabled 与 background start/stop 全部通过。[PR 记录](https://github.com/valuetodays/lanlink/pull/73#issuecomment-8030529210)。未验证正向 UDP。

### 9.15 P02.05D3b Linux 隔离网络真实 Daemon/CLI 进程验证（双平台 CI 通过）

- 扩展既有 `tools/p02-04/verify-linux-isolation.py` 的同一 Linux 必需 CI step，原 Debug example 全量 veth 断言保留，通过后再启动独立的 user/network/mount namespace，使用同次 CI 已构建的正式 Release lanlink-daemon/lanlink，不修改生产实现/超时/协议。测试前确认新空网络、mapped root、独立 mount namespace、无 shared propagation；挂载仅该 namespace 的 tmpfs /tmp（1777，核对 inode/owner 与空 IPC 目录），隔离固定本机 IPC 和日志。拒绝从 /tmp 运行 fixture；不改宿主网络、挂载、IPC 或防火墙、不 sudo、不选择宿主网卡；两条无默认路由的 veth 链路沿用 TEST-NET 合成地址，两个独立 peer namespace。子进程使用独占进程组和有界等待，清理仅本次 owned 资源；不存储原始抓包，只检查合成 marker。
- UDP/2425 先由隔离控制进程独占，真实显式 Daemon command 必须退出 1、固定端口错误、无 READY/ENTRY、无 IPC 残留；释放端口后启动。授权链 ENTRY 及 ANSENTRY 的实际源 IP/port、别名和模式由原 fixture 验证；未授权链发送合成报文且 AF_PACKET 验证刺激实际到达，未授权链无回包。真实 CLI users JSON 由 enabled 空变成唯一 authorized observation，核对 key 与实际已握手原生 IPC subscription event，不凭 sleep 猜测订阅建立，不宣称 CLI listen 的真实 LAN 展示已验证（已有合成 CLI 回归）。
- 选中 veth down 后 bounded 查询 disabled，旧订阅 EOF；恢复 veth 仍 disabled，status running，旧 daemon 活着即可独占 UDP/2425，发报文无响应，IPC stop 正常且无 EXIT（已 revoke）。重新显式启动两次分别验证 CLI stop 与 SIGINT 的 EXIT、端口/IPC 回收及 excluded quiet，固定诊断事件与合成地址/报文脱敏。正常运行时既有单调时钟和调度预算不变。
- 命令仍为 `python tools/p02-04/verify-linux-isolation.py target/debug/examples/isolated_discovery`，需要先构建 workspace Release 两个正式 binary 和 Debug example。旧 example 和新增 daemon 独立子进程分别有 40/60s outer timeout。当前仅本地 Python AST 检查，真实结果须由精确 PR 及独立 main CI 日志确认；Windows 只执行原回归，未验证 Windows 正向发现、实际办公 LAN 或飞秋互通，也不改变默认关闭与 P02.07 目标。


**D3b 最终验收**：[PR #74](https://github.com/valuetodays/lanlink/pull/74) squash main `c4d6888b97ff28ad019ea178dccbe456485010c4`，精确 head `d0d85771042e8ec3d1e93de31f4fa3ff65f7bc1c`；[PR CI #238](https://github.com/valuetodays/lanlink/actions/runs/51580187368) 与 [main CI #239](https://github.com/valuetodays/lanlink/actions/runs/51580804912) Windows/Linux success。main jobs 159422091482 / 159422091826 实际日志确认 D3b 四个 Linux 正/负例 PASS、两平台 4096 快照、512 events、31 subscription reclaim、归档下载校验及 Release IPC 综合回归通过。[PR 记录](https://github.com/valuetodays/lanlink/pull/74#issuecomment-8032232186)。P02.05 研发及 CI 验收完成，P02.07 实机验收要求仍保留。

## 10. P02.06 综合 CI 与下载产物验收

拆成小增量：A 当次下载产物的真实隔离 UDP 与混合 IPC 回归；B 核对受控多进程 loopback/不同端口、故障/资源清理及完整证据矩阵，补齐遗漏后关闭 P02.06。不改变默认关闭网络、Windows Guest 延期或 P02.07 实机门槛。

### 10.1 P02.06A 下载 Release 回归（双平台 CI 通过）

- D3b 之前使用 target/release，现将原 Linux 隔离 gate 移至当次 artifact ZIP/摘要/manifest/十文件 checksum、四 binary metadata 验证及 chmod 之后。仍保留原 Debug example 和 D3b 全部断言；显式传入 Release 目录，无 target/release 或 PATH 回退。CI 命令：`python tools/p02-04/verify-linux-isolation.py target/debug/examples/isolated_discovery --release-dir ci-download/release`。旧单参数命令为 D3b 历史记录，不再是当前命令。该 gate 不新增 runner/权限、外部流量或重复运行原测试。
- 扩展已有双平台下载 Release `python tools/p01-05/verify-integrated-ipc.py ci-download/release`：4 个 listener 保持，三轮 8 receive + 8 status + 4 users 同步开始（24/24/12）；users JSON 要求完整 disabled 空列表，不混入诊断，不与事件或控制连接串线；两次 31 订阅满载/额外订阅拒绝后验证 status 和 users 均可执行，保留原坏帧/超时/强退/重启/权限/日志负例。合成 fixture 不是实际 LAN 发现；Windows 实际 UDP 尚无正例。
- 不修改产品实现、协议、超时、依赖、归档结构或默认网络行为。精确 PR 及独立 main 两平台 CI 通过前不标 verified；不将 PR 合成 checkout 产物当主线候选。


**A 最终验收**：[PR #75](https://github.com/valuetodays/lanlink/pull/75) squash main `2c44c7fe3438ac5d35a5d2880eb7dcb40e7f4af2`，精确 head `d99908e1613abd0614a5696df8760b6ec81e7bac`，[PR CI #240](https://github.com/valuetodays/lanlink/actions/runs/51582350957) 与 [main CI #241](https://github.com/valuetodays/lanlink/actions/runs/51582967947) 双平台 success。main jobs 159429323133 / 159429323631 实际日志确认 4 listeners + 24 receive + 24 status + 12 users、两轮 31 连接及 users at capacity、4096 snapshot、512 ordered maximum-key events、strict ZIP/checksum/四 binary metadata PASS；Linux 真实 UDP D3b 四组断言明确使用 ci-download/release，无构建目录 fallback。[PR 记录](https://github.com/valuetodays/lanlink/pull/75#issuecomment-8032564954)。

### 10.2 P02.06B 多进程 loopback 回归及证据矩阵（双平台 CI 通过）

- P02.03 已有单进程多 socket 测试，新增独立三进程 fixture（`crates/lanlink-core/examples/loopback_process.rs`，仅测试，不发行）。真实 core UdpTransport + DiscoveryEnvelope，绑定 127.0.0.1:0 或本次已拥有的端口，不启用广播或连接非 loopback；Python harness 用 READY 回传系统分配端口、stdin 指令/有界队列等候单条响应，独占子进程并在 finally 回收。验证三端不同端口、同名不同源、ENTRY/ANSENTRY/EXIT 字节与源端口、未选目的端无报文；重复占用冲突、真实 8193 byte 有效前缀超长拒绝、坏报文及后续有效报文；强杀自有进程且退出非零、原端口再次绑定交换、正常退出再绑定。没有模拟网络，也不是实际生产 Daemon 发现、身份认证或可靠投递承诺。
- 双平台 CI 新增必需 step：`cargo build -p lanlink-core --example loopback_process --release --locked` 后 `python tools/p02-06/verify-loopback-processes.py target/release/examples/loopback_process`（Windows .exe）。测试例不属于下载归档，正式下载 binary 验证沿用 A；不修改产品、超时参数、第三方依赖、归档 schema 或 CI runner。精确 PR 与独立 main CI 通过前不关闭 P02.06。

| 验收维度 | 已有证据 / B 目标 | 实机待验收 |
| --- | --- | --- |
| 协议与有界状态 | P02.01/.02 双平台 codec/表及超时单测；P02.03 同进程真实 UDP；B 三进程真实 loopback 双平台 CI PASS | 目标飞秋扩展、编码与报文编号 |
| 网卡、scope、授权 | P02.04 原生枚举、route、metadata、scope；Linux 双 veth 隔离实测；Windows 私有实验能力探测及负例 | Windows 正向真实 UDP、Win11↔Ubuntu 选中/排除接口隔离 |
| Daemon/CLI | P02.05 原生 IPC 分页、4096 快照、512 事件、31 连接、revoke；A 下载 Release Linux 真实发现/退出/回收，双平台混合 IPC | 真实 LAN 双向发现、在线/失联及 CLI 展示 |
| 构建与资源 | A 双平台当次 ZIP/十 SHA256/四 binary identity、权限、并发、退出及隐私；B 不同端口故障恢复双平台 CI PASS | 固定成功 main 候选产物与目标机记录 |
| 性能与兼容 | 未标 verified | P02.07 ≥30 次发现样本、p50/p95/失败率；Win11、Ubuntu、目标飞秋，Win10 已延期 |

P02.07 必须维护者在明确授权环境执行并回传脱敏证据；P02 总体、C00/C02/C04/C10 不因 CI 完成而标 verified。不开始 P03 或改变默认关闭网络。


**B 最终验收**：[PR #76](https://github.com/valuetodays/lanlink/pull/76)，精确 head `24f118daa11cacbc149c75df6a53f197d2608bb9`；squash main `674c036f1f56c2e3dbd55e64c41ff1321588d099`，[PR CI #242](https://github.com/valuetodays/lanlink/actions/runs/51584897887) 与 [main CI #243](https://github.com/valuetodays/lanlink/actions/runs/51585547074) 双平台 success；main jobs Ubuntu 159437903978 / Windows 159437904366 实际日志 B 三组 PASS，elapsed=1.014s / 1.063s（含 idle timeout，不是性能基线）；4096/512/31、混合 4/24/24/12、归档与 Linux D3b 全通过。[PR 记录](https://github.com/valuetodays/lanlink/pull/76#issuecomment-8032977911)。P02.06 自动化验收完成，进入 P02.07。

## 11. P02.07 实机集中验收（进行中）

- A 固定 main 候选、目标机预检及双端发现采样工具；B 维护者实际 Win11↔Ubuntu 授权网络、接口排除及失联/恢复证据；C 目标飞秋版本及双向兼容验收与最终归档。A 仅工具及文档，独立 CI 只做本机默认关闭预检，不发送 LAN 报文。详见 [P02.07 目标机验收](24-phase-02-target-acceptance.md)。不提前做 P03。


P02.07A 最终验收：PR #77/main CI #245 双平台通过；维护者提供 Win11 1.766s、Ubuntu 0.466s、exit=0 的固定候选本机预检报告。完整脱敏证据见 [P02.07 §3.1](24-phase-02-target-acceptance.md#31-p0207a-最终验收2026-12-24)。P02.07A 已完成；P02.07B 真实双端验证等待确认授权拓扑，不宣称 LAN/飞秋通过。
