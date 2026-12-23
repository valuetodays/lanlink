# 23 · P02 局域网设备发现及在线状态实施计划

状态：in-progress（2026-12-23，计划与 P02.01 基础协议研究/实现）；基线 main `d85f4c7b7ef50d76c08ecfca7429fc445d4e2b2b` [CI #107](https://github.com/valuetodays/lanlink/actions/runs/51257478389)，Windows Server 2022 / Ubuntu 22.04 均 success。[P01.06](22-phase-01-target-acceptance.md) Win11 / Ubuntu 实机已通过；P01.06-WIN10 延期，不扩展 CI 矩阵。P02 不提前开发文字/图片/文件或 GUI。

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
