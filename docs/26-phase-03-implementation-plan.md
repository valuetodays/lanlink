# 26 · P03 文本消息实施计划

状态：2026-12-25 · P03.01A/B 双平台 CI 已通过；P03.02A/B/C 纯 Core 收发状态双平台 CI 已通过，尚未接入真实文本收发，尚未实机验收。依据 [产品路线](01-product-roadmap.md)、[通信协议设计](06-protocol-design.md) 和 [并行研发计划](25-parallel-development-and-desktop-plan.md) §0，GUI 为主要产品入口，CLI 为调试、自动化、无桌面环境的正式核心辅助入口。

## 1. 研发基线与边界

- Desktop 02C Toast 已通过 [PR #102](https://github.com/valuetodays/lanlink/pull/102) 并 squash 到 main `7b25b877cc9d9adb1eeb13ce757affd62cd7dd30`；[Main 产品 CI #304](https://github.com/valuetodays/lanlink/actions/runs/51751951201) 和 [Main Desktop CI #31](https://github.com/valuetodays/lanlink/actions/runs/51751951205) 四个 Windows/Ubuntu 作业实际 success。Desktop 日志各 46 passed、0 failed、0 ignored；实机窗口、剪贴板和 Toast 体验未验证。
- P02.07B3 失联恢复、普通账户、真实断链、目标飞秋等仍依 [P02 实机验收](24-phase-02-target-acceptance.md) 保留。固定产品候选 CI #249 不变；不将 P02 标为完成。维护者已允许独立功能研发与家庭实机验收并行。P03 后续另选独立固定 main 产物。
- 本阶段针对一对一纯文本通信，不做群聊、图片、文件、历史持久化、已读回执、自动回复或加密降级。P04/P05 不提前实施。核心逻辑必须可独立测试，GUI 与 CLI 均走同一个真实 Daemon、typed IPC 契约，不独占 UDP socket。不得把模拟事件呈现为实际收发。

## 2. P03.01A 协议资料核对

沿用 P02.01 已固定的 IP Messenger 作者仓库 commit `733f2515b34f7a5f84342448540b1a61d9f1dd0b`。核对 [英文协议 §3](https://github.com/shirouzu/ipmsg/blob/733f2515b34f7a5f84342448540b1a61d9f1dd0b/prot-eng.txt#L184-L214)、[命令常量](https://github.com/shirouzu/ipmsg/blob/733f2515b34f7a5f84342448540b1a61d9f1dd0b/src/ipmsg.h#L39-L115)、[编码与重试](https://github.com/shirouzu/ipmsg/blob/733f2515b34f7a5f84342448540b1a61d9f1dd0b/prot-eng.txt#L335-L384)。以下是该版本公开资料的事实，不是飞秋目标版本抓包观察。

| 项目 | 基础语义 |
| --- | --- |
| UDP（默认 2425） | 设备发现与文本消息，数据报可能丢失、重复、乱序；不是 TCP EXP-04 自有实验分帧 |
| SENDMSG 0x20 | 文本在扩展区 |
| RECVMSG 0x21 | 接收确认；扩展区携带原 SENDMSG 报文号 |
| SENDCHECKOPT 0x00000100 | SENDMSG 请求接收确认；广播及自动回复等场景规则另行处理，本子集不支持 |
| UTF8OPT 0x00800000 / CAPUTF8OPT 0x01000000 | 当前报文 UTF-8 标志与能力声明并非同一语义 |
| READMSG | 已读/打开通知，与接收 ACK 不同，不纳入本轮 |
| 重试与编码 | 未收到确认可重试，间隔/次数由实现决定；文本换行 LF；未带 UTF8OPT 的上游文档提及 CP932，不推断飞秋的编码 |

首个实现仅支持明确编码的、受控单播纯文本子集。P03.01B 冻结具体 SENDMSG/RECVMSG 的 flags、正文长度、NUL 终止处理、报文号、UTF-8/ASCII 适用规则与合成字节夹具。未知标志、密封、加密、附件、广播、自动回复、无法确定编码的报文不得静默解释成普通文本。目标飞秋版本的实际扩展字段、编码、响应及能力差异留到明确授权的实机验证，不声称已兼容。P03.01A 不修改协议实现或网络行为。

## 3. 分阶段实施

| 子任务 | 研发范围 | 自动化验收重点 |
| --- | --- | --- |
| P03.01A | 本文：资料、范围与验收设计 | 文档审查；既有双平台 CI 门禁 |
| P03.01B | Core 有界文本/ACK 字节 codec；谨慎复用 discovery envelope 结构，保持发现四种命令原有边界 | 合成 fixtures、冒号/LF/中文、非法编码/flags/NUL、长度、数字、截断及 P02 回归 |
| P03.02 | 消息 ID、收发状态与有界去重/ACK/重试；单调时钟纯逻辑 | 正确/错误来源、重复/冲突、乱序、超时、资源上限、scope/会话失效 |
| P03.03 | Daemon 复用单一接口授权 socket，受控收发派发及节流；明确文本使能和授权策略 | 实际 loopback、合成接口及授权负例；未知源、错误 scope、无效报文不触发回复 |
| P03.04 | typed IPC 真实文本事件及发送状态；GUI 选设备、会话输入/发送/接收/反馈；CLI sendtext 与接收辅助 | 实际进程、GUI headless 状态、CLI JSON/退出码、断开和有界队列 |
| P03.05 | 双平台综合自动化、验收脚本及 main 产品候选追溯 | 实际 binary、本机 loopback 正常/错误路径，形成独立实机操作方案 |

每行可进一步拆分成小 PR，每次只冻结本子任务需要的契约，不预先实现后续功能。P03.04 应按纵向可用切片接 GUI 和 CLI；不能仅完成 CLI 就宣告产品完成。

## 4. 实现不变量与失败模型

1. 复用 P02 的 8192-byte 完整数据报上限、头字段和来源校验；这是项目约束而不是协议最大值。检查后才分配，正文可包含冒号、合规换行，拒绝非法控制字符、非法编码和未知扩展；不改变发现 codec 的接受语义。报文号生成、碰撞、回绕与重启边界需要在状态机阶段明确；应用消息 ID 不直接等同线协议报文号。
2. 以实际入口接口 scope、实际来源 endpoint、原始发送者名/主机字段与报文号限定去重身份。相同键但不同正文为冲突，不静默覆盖。只有经授权、有效且被有界接收状态接纳的消息才可按请求回应 ACK；重复有效消息只允许有界重新 ACK，不重复投递；不回应 ACK 或形成回应循环。已遗忘的记录无法承诺跨会话永久去重。
3. 发送状态至少区分待发、等待确认、匹配 ACK、明确本地失败、超时结果未知。ACK 只表示对端声称接收处理，不证明身份、已读、持久化或 UI 展示；本地 socket 成功不表示远端收到，超时不表示一定未收到。自动重试复用不可变报文号及字节，次数、间隔、总时限、在途数量必须有上限；ACK 的内容及来源须对应当前待确认项，旧 scope/会话失效，不凭显示名称匹配。
4. 禁止通过发现报文自动授权文本。默认不改变 P02 网络关闭策略，真实通信须经显式授权接口和明文兼容策略；在 P03.03 明确策略与入口前，不开放真实文本网络。仅向明确选择、当前 scope 下在线且重新校验允许的目标单播。不向未知源自动发送内容，不静默降级到旧协议；兼容适配器和安全协议职责隔离。
5. 只扩展现有严格 IPC schema，客户端不直接管理 UDP；发送请求、接收事件、ACK 状态有明确类型，GUI 不阻塞窗口，不以 Toast 代替持续状态，不伪造发送成功。CLI JSON/JSONL 与诊断日志分离。待确认、去重和接收队列均有明确容量及过期策略，溢出需可观察；无跨重启聊天历史承诺。
6. 默认日志、GitHub 和公开证据禁止正文、真实名字/地址映射、原始 pcap、秘密。自动化仅用合成数据。保留现有 P01 IPC 权限/生命周期及 P02 接口隔离/发现回归；不为文本增加不必要依赖。

## 5. 目标验收（计划，尚未执行）

- V0/V1：格式、严格 Clippy、locked build、单元及实际进程测试；对每个正常、边界、失败及回归用例提供实际结果。现有 Desktop native window smoke 保留，无显示环境的 CLI 单独验证。
- V2：loopback 实际 UDP 收发，注入丢失 DATA、丢失 ACK、重复数据、错误源 ACK、超时、容量耗尽及会话恢复；验证不重复投递，不假装成功。不在共享办公网络注入故障。
- V3/V4：家庭授权拓扑实际 Windows 11 ↔ Ubuntu 双方向，分别验证 GUI ↔ GUI、GUI ↔ CLI、CLI ↔ GUI 及无桌面环境，记录候选版本、接口、网络授权、可重复步骤、测试内容（仅合成）、实际状态与脱敏证据。Windows 10 可用时单独验证，不把 Runner 或 Win11 结果当作 Win10 实机通过。
- 目标飞秋：确认实际版本和显式明文策略，双方向收发 ASCII、中文、换行、冒号、边界长度、ACK 和无 ACK 的实际行为；不支持组合记录差异及待修项，不将 IP Messenger 上游规范等同飞秋实机。
- 用户回家后再执行这些实机项；先确认实际网络、网卡和地址，不能沿用历史地址。脚本给出 Git Bash 单行命令、开始/结束时间与预计耗时，使用新 P03 固定产物。P02 固定 #249 及原验收记录保持独立。

每个子任务按 [工程验证](04-development-and-verification.md) 与 [CI 门禁](13-ci-quality-gate.md) 审查精确 PR head 双平台产品/桌面 CI，squash 后独立确认 main CI；能力矩阵仅依据实际证据更新。本阶段总体目标仍待验证。


## 6. P03.01B 文本/ACK codec 实现契约（2026-12-25，待 CI）

P03.01A 已通过 [PR #103](https://github.com/valuetodays/lanlink/pull/103)、[PR CI #305](https://github.com/valuetodays/lanlink/actions/runs/51754040414)、[Main CI #306](https://github.com/valuetodays/lanlink/actions/runs/51754583329) 双平台产品检查，main `9c0a759c0bd29f855cb0c28592ced1f596f4d624`；文档-only 改动不触发 Desktop 路径过滤，上一 Desktop main #31 已通过。

在固定上游版本 [MsgMng::MakeMsg](https://github.com/shirouzu/ipmsg/blob/733f2515b34f7a5f84342448540b1a61d9f1dd0b/src/msgmng.cpp#L566-L616) 中，头部为十进制版本/报文号/身份/命令的冒号分隔形式，正文区跟随，长度包含末尾 NUL；可选扩展另有处理。LanLink 本次只接受无附加扩展的严格子集，目标飞秋可能存在不同做法，待实机核对。

- 新建 `crates/lanlink-core/src/ipmsg_text.rs`（`TextEnvelope`、`TextPayload`、`TextEncoding`、`TextError`），仅纯 Rust 字节处理。共享既有 discovery 的 crate-private 头字段解析/有界写入，公开发现 parse/encode 仍校验原有四种模式、保留原身份和扩展 bytes；发现与文本命令白名单分离。
- SENDMSG 仅允许低位 0x20 + 可选 SENDCHECKOPT、UTF8OPT（四种组合）；RECVMSG 仅允许低位 0x21 + 可选 UTF8OPT。拒绝 CAPUTF8OPT、加密、密封、广播、自动回复、附件及所有未实现 flags，不依赖未知编码的猜测。
- 有 UTF8OPT 时对身份及文本做严格 UTF-8 校验；无该标志时只能是 ASCII；名字非空、最长各 255 bytes，不含冒号或控制字符。正文非空，可包含冒号、LF、TAB；拒绝 CR、其他控制字符及 NUL，未来 UI/CLI 如需 CRLF 归一化应在编码前显式处理。
- 正文或 ACK 原报文号末尾要求恰好一个 NUL，不允许附加字段或尾部垃圾。报文号为 u32（包括 0 和最大值），继承头字段十进制最多 20 字符的读取规则，值须落入 u32；ACK 引用为至多 10 位 ASCII 十进制、u32 范围。编码时使用规范十进制、不保留前导零，ACK 自身报文号与被确认报文号明确区分。该规则仅用于文本，不修改发现的 u64 报文号。
- 完整 datagram（头、正文或 ACK、NUL）最多 8192 bytes；最大正文随头部长度计算，不截断。接收 codec 不分配正文，编码在完整长度检查后分配；调用方必须提供未截断数据报，codec 本身不管理 socket、身份授权、ACK 发送或重试。禁止将 envelope/payload 的 Debug 输出写入默认日志。
- 新增 13 项单测：ASCII/UTF8 字节夹具、四种 SENDMSG flags、两种 ACK、数字边界、命令/flags 拒绝、编码负例、名字校验、正文控制字符、NUL 终止、完整 8192-byte 边界、发现相互隔离、确定性短随机样本。保留原发现 8 项测试及产品/Desktop 回归。执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked` 与仓库既有双平台 CI；当前执行环境未安装 Rust，实际结果待 PR CI，不提前标 verified。

本次不改变网络默认关闭、UDP 调度、Daemon、IPC、GUI 或 CLI，不新增依赖；下一步仅在 PR 和 main 门禁成功后进入 P03.02 状态机。飞秋实际线协议和 Windows/Linux LAN 收发仍未验证。

## 7. P03.01B 实际验收及 P03.02 分批计划（2026-12-25）

[PR #104](https://github.com/valuetodays/lanlink/pull/104) 精确 head `d99bb2dcd834e62ed05fd5d64e8203bb8666c9aa`，[PR 产品 #307](https://github.com/valuetodays/lanlink/actions/runs/51756685226)、[PR Desktop #32](https://github.com/valuetodays/lanlink/actions/runs/51756685286) success；squash main `cd7a78dcdfd7622649d221ff4d3357ecc338327d`，[Main 产品 #308](https://github.com/valuetodays/lanlink/actions/runs/51757231429)、[Main Desktop #33](https://github.com/valuetodays/lanlink/actions/runs/51757231447) Windows/Ubuntu 均 success。实际 main 作业日志各 Core 72/72（其中 ipmsg_text 13/13）、Desktop 46/46，均零失败、零忽略。

| 子任务 | 范围 | 验收 |
| --- | --- | --- |
| P03.02A | 接收去重、有界缓存、重复/冲突、ACK 回复决策 | 完整 PeerKey + 报文号、授权负例、重复 ACK 上限、固定过期和容量、会话清除 |
| P03.02B | 消息 ID、发送状态与 ACK 匹配 | 独立应用 ID、原报文号/来源/scope/会话匹配、乱序及异常状态 |
| P03.02C | 超时、有限重试、资源限制及异常恢复 | 单调时钟、不可变重试 bytes、次数/间隔/总时限、在途容量、重启及失效 |

### P03.02A 纯 Core 接收状态契约（实际证据见 §8）

- 新增 `crates/lanlink-core/src/text_receive.rs`，复用 `TextEnvelope::parse`、`PeerKey`、`valid_source`。调用者必须独立提供经过当前文本单播授权的精确 PeerKey 以及实际入口 scope/endpoint；发现本身不构成授权。拒绝缺失授权、scope 0、非法来源、scope/endpoint 及原始身份 bytes 不匹配。不触发网络、日志或持久化。
- 以完整 PeerKey + u32 报文号为键，保存准确正文、encoding 和 ACK 请求标志，避免哈希碰撞误判；等价的数字前导零仍为同一消息。新键 Accepted（仅 Core 接纳，不是 UI 投递），相同内容与标志 Duplicate（不重复投递），不同内容或标志 Conflict（不覆盖、不 ACK）。不同 peer/scope/报文号独立，乱序、回绕本身不作丢弃理由；接收 ACK 仅分类 IncomingAck，不进入去重或产生回复，匹配留 B。
- 全局记录容量默认 1024，最大 4096；保留期限默认 120 秒，最大 300 秒，单调时间从首次接纳开始计算，达到边界即清除，重复不续期。满时不驱逐未到期记录，拒绝新项且不回复；已有项仍能判重。缓存正文及身份由原 codec 8192-byte 完整数据报和 255-byte 各身份上限约束，实际 RSS 尚未测量。明确 advance 清理、拒绝时钟回退；授权或会话失效由 owner 调用 forget_all，同时丢弃旧回复决定。过期/重启后不保证永久去重。
- 请求 ACK 的新消息产生一次即时回复决定（scope、原来源 endpoint、原 SENDMSG 报文号）；相同有效重复最多追加两次，任意两次至少间隔 1 秒，每键总计最多 3 次决定，不排队，不代表实际发包。无 ACK 请求、冲突、容量满、非法或未授权数据均不回复。P03.03 接入时须先确保接收队列可接纳、将首次接纳与投递协调，重新验证授权及当前会话、实际入口单播/完整报文、全局及每来源节流；此处不实现真实网络或声称防重放、可靠投递。以上容量、期限、ACK 次数/间隔为初始工程参数，后续按实际测试调整。
- 新增 13 项单测：首次接纳及 ACK 路由、无 ACK、重复节流与次数、内容/标志冲突、数字规范化、完整身份隔离、乱序/回绕、容量满、首次接纳到期、授权负例、坏报文及 ACK 不循环、时钟与会话清除、非法策略。预计 Core 85 项、Desktop 46 项（未执行）。本地无 Rust/cargo/rustfmt，待实际精确 head 双平台产品及 Desktop CI；不跳过 fmt、Clippy、locked test/build、产物及原有真实进程回归。
- P03.02B/C、P03.03、Daemon/IPC/GUI/CLI 暂不开发；P02 固定 #249 与实机遗留不变。本阶段不改变网络默认关闭或产品行为。

## 8. P03.02A 实际 CI 验收（2026-12-25）

[PR #105](https://github.com/valuetodays/lanlink/pull/105) 首次 head `0c070edb74536219cd9e742207573ccdc7bacfd6`，[产品 CI #309](https://github.com/valuetodays/lanlink/actions/runs/51760193239) Windows/Ubuntu 在 cargo fmt 检查因三个排版差异失败；依据实际诊断修复，不改变业务逻辑、不降低门禁。精确修正 head `8891f8ad290c09c9248fe4448001db92e7a571fe`，[产品 #310](https://github.com/valuetodays/lanlink/actions/runs/51760356425)、[Desktop #35](https://github.com/valuetodays/lanlink/actions/runs/51760356438) 四个 Windows/Ubuntu jobs success，实际 Core 各85/85（text_receive 13/13），Desktop 各46/46，均0 failed、0 ignored。实际 main squash `47cf0dd788a8c26df34ebade04c9da4ed7f3987e`，[Main 产品 #311](https://github.com/valuetodays/lanlink/actions/runs/51760905869)、[Main Desktop #36](https://github.com/valuetodays/lanlink/actions/runs/51760905813) 四个 jobs success，独立 main 日志确认 Windows/Ubuntu Core 各85/85（text_receive 13/13）、Desktop 各46/46，均0 failed、0 ignored。

| 平台 | Main Core | 新增接收状态 | Main Desktop |
| --- | --- | --- | --- |
| Windows Server 2022 | 85/85 | 13/13 | 46/46 |
| Ubuntu 22.04 | 85/85 | 13/13 | 46/46 |

本地执行环境没有 Rust/cargo/rustfmt，未声称本地执行。上述为实际 GitHub CI，含既有 fmt、严格 Clippy、locked 构建/测试、产物及进程回归；仅 P03.02A Core V0/V1 自动化范围通过，不表示真实网络、持久化、GUI 文本功能、飞秋互通、吞吐/RSS 或整个 P03 verified。下一步 P03.02B（应用消息 ID、发送状态、ACK 匹配），未开始。P03.02C、后续网络/Daemon/IPC/GUI/CLI 留独立增量。P02 固定产品候选 #249（run 51605936870，commit e1ccdec2707f083abcad0da9c7c93197f1a58e8f）及实机遗留不变。

## 9. P03.02B 纯 Core 发送状态及 ACK 匹配契约（2026-12-25，实证见 §10）

P03.02A 正式证据归档 [PR #106](https://github.com/valuetodays/lanlink/pull/106)，[PR 产品 #312](https://github.com/valuetodays/lanlink/actions/runs/51761549288) 双平台 success；最新 main `798ea074e9c8b3437adde4bc7b0c2de7271879e8`，[Main 产品 #313](https://github.com/valuetodays/lanlink/actions/runs/51762038649) Windows/Ubuntu success，实际日志 Core 各85/85（text_receive 13/13），零失败、零忽略。文档-only PR 未触发 Desktop，上一 main Desktop #36 已通过。维护者确认继续 B，不提前实施 C。

### 9.1 范围及不变量

- 新增 `crates/lanlink-core/src/text_send.rs`。纯 Core、无新依赖；复用 `TextEnvelope::encode/parse`、完整 `PeerKey`、`valid_source/valid_name`。由 owner 独立确认当前单播授权与目标，不将发现当授权；非法 scope/endpoint、空/超长/非法编码身份及无效正文拒绝。仅保存准确、不可变的有界 datagram、目标、线报文号、请求 ACK 标志及状态，不记录正文、身份/地址映射，不实际发包。
- 应用 `MessageId {session:u64, sequence:u64}` 独立于 u32 线报文号，从本会话 sequence 1 开始分配，耗尽拒绝、不回绕。非零 epoch 由 single owner 分配，不得重复，不承诺跨进程永久 ID。owner 为 SENDMSG 提供已预留的线报文号；同一发送状态全局严格递增（允许 0、间隙、u32::MAX），不因删除终态记录复用或静默回绕；编码/容量失败不消耗本模块序号或水位。P03.03 接入时须统一协调实际 discovery/SENDMSG/RECVMSG 报文号空间，不能独立重置。跨会话、重启及线上旧 ACK 的报文号隔离策略待 C/03；旧 epoch 的内部事件不匹配，但旧 UDP 字节没有 epoch，若复用同一号码、peer，无法绝对辨别迟到 ACK，不能声称认证、防重放或可靠投递。
- 状态：Queued（Core 已接纳）、WaitingForAck（确认本地提交且请求 ACK）、AckMatched（匹配对端声明）、SentWithoutAck（本地提交但未请求 ACK）、LocalFailure（明确未提交）。只有 Queued 可接受一次本地结果；不把本地提交、无 ACK 或 ACK 匹配表述为已读/持久化/已展示。owner 必须先记录本地提交结果再派发入站 ACK；提前 ACK 不提升状态，重复本地结果拒绝。真实网络异常结果、超时未知、重试及恢复在 C 实现。
- ACK 关联检查：当前有效 epoch、实际入口 scope/endpoint、独立授权精确 PeerKey、原始 sender_name/host bytes、codec RECVMSG 扩展区原 SENDMSG 报文号；不使用 ACK 自身 header 号。不匹配、非法、非 ACK、尚未提交、未请求 ACK、明确本地失败均无状态改变。仅 WaitingForAck → AckMatched，重复正确 ACK 分类 AlreadyMatched，不重复确认。不同待发消息可乱序确认。
- 此阶段基本防失控硬上限 1024 条（包括等待与终态），无自动驱逐；只有 owner 显式移除已消费的终态；移除不释放报文号水位，排队/在途状态不可移除。关闭实例清除记录且不允许重新排队，owner 丢弃旧发送决策；超时、总 deadline、重试次数/间隔、按 peer 限制及失效结果通知和恢复留 C，不作已实现声明。实际 RSS、吞吐待测。

### 9.2 验收计划

新增 14 项单测：独立 ID 及不可变 bytes、ACK 正文引用与重复、未提交 ACK、无 ACK/本地失败、乱序确认、不同 peer/scope/endpoint/身份隔离、真实入口与缺失授权、坏包/非 ACK、报文号耗尽及删除不复用、无效 draft 不消费编号、基础容量及终态回收、关闭及旧 epoch、与 P03.02A 接收决定及原 codec 的合成回环、应用序号耗尽。预计 Core 99 项、Desktop 46 项；实际结果待精确 head 产品/Desktop 双平台 CI。当前本地无 Rust 工具链，不声称已执行。P03.02C、真实网络、Daemon、IPC、GUI、CLI、实机验收不在本次；仍保持默认网络关闭及 P02 固定 CI #249。

## 10. P03.02B 实际 CI 验收（2026-12-25）

[PR #107](https://github.com/valuetodays/lanlink/pull/107) 精确 head `7719c24ffbe6091a6eb7358fed980de227e5df7b`，[PR 产品 #314](https://github.com/valuetodays/lanlink/actions/runs/51764340614)、[PR Desktop #37](https://github.com/valuetodays/lanlink/actions/runs/51764340579) 四个 Windows/Ubuntu jobs success，实际日志 Core 各99/99（新增 text_send 各14/14）、Desktop 各46/46，0 failed、0 ignored。squash main `e63561b8da18d50818e74a6f14ed7213064896a8`，[Main 产品 #315](https://github.com/valuetodays/lanlink/actions/runs/51764881244)、[Main Desktop #38](https://github.com/valuetodays/lanlink/actions/runs/51764881248) 四个 jobs success，独立复核实际日志：

| 平台 | Core | P03.02B 新增 | Desktop |
| --- | --- | --- | --- |
| Windows Server 2022 | 99/99 | 14/14 | 46/46 |
| Ubuntu 22.04 | 99/99 | 14/14 | 46/46 |

无失败、无忽略；既有 fmt、严格 Clippy、locked 构建与测试、产物/原生进程回归及 Desktop smoke 未绕过。本地无 Rust 工具链，未执行本地 cargo。仅 P03.02B Core V0/V1 自动化范围通过，不表示实际网络收发、远端身份认证、已读/持久化、跨重启防重放、自动超时重试、吞吐/RSS 或飞秋互通。P03.02C 待实施（超时结果未知、有限重试、完整资源限制及异常恢复），不得提前执行 P03.03。P02 固定 #249（run 51605936870、commit e1ccdec2707f083abcad0da9c7c93197f1a58e8f）和 P02.07B3 等遗留保持独立。


## 11. P03.02C 纯 Core 超时、有限重试及异常恢复（2026-12-25，实证见 §12）

P03.02B 证据归档 PR #108 已合并，main `54092a44ea1e251c15723c705e0574e257396df6`；[Main 产品 #317](https://github.com/valuetodays/lanlink/actions/runs/51765944358) Windows/Ubuntu 实际日志各 Core 99/99（text_send 14/14），零失败、零忽略。文档-only 未触发 Desktop，前一 Desktop #38 已通过。

在现有 `text_send.rs` 增量实施，不新增依赖。以下契约替代 §9.1 中关于一次性本地结果及关闭的阶段性限制。

- Owner 持有单调 Duration 时钟，从 0 开始，必须在排队、派发、结果、ACK 与失效等每次事件前调用 advance；回退拒绝、无状态改变。固定总截止时间为入队后 10 秒（含排队及本地提交），达到边界立即终止；等待 ACK 最后一次提交预留后满 2 秒亦可终止。时钟跳跃不补发历史尝试；不启动线程或真实定时器。
- 同一消息最多 3 次提交预留（初始 + 2 次重试），任意两次预留至少相隔 2 秒。只有 Queued 或 WaitingForAck 可预留；每次独立重新校验精确授权 PeerKey，复用原报文号、目标及完整不可变 bytes。唯一 AttemptToken (MessageId + attempt number) 关联本地结果；Submitting 防止同时预留，owner 必须每 token 最多发一次，并在初始提交后先登记本地结果再派发 ACK。不接受过期/重复 token 覆盖状态。曾确认提交的重试期间，合法 ACK 仍可匹配。
- 无 ACK 请求的成功本地提交直接 SentWithoutAck；明确未提交且从未确认提交才 LocalFailure；已有成功提交的重试明确未提交则仍等待确认。提交结果不可确定时直接 OutcomeUnknown（不自动重发）。到期时未预留为 ExpiredUnsent，其余未终止为 OutcomeUnknown；超时不表示一定未收到。终态不被迟到 ACK 或本地结果覆盖。
- 全局 1024 条、每完整 PeerKey 64 条（含终态），有界扫描，不自动驱逐；仅消费终态后显式回收。advance 返回新增终态 ID/status，不返回正文。资源限制为防失控开发默认值，RSS/吞吐尚未测量。
- 精确 peer 失效将未预留标 CancelledUnsent、提交中/等待确认标 OutcomeUnknown，不影响其他 peer；owner 必须丢弃相应未执行的派发决定且不自动排队。close 返回所有结果并清空记录，保留原终态及线报文号水位；仅关闭后可显式 restart 且 epoch 严格增加，序号重置而时钟和水位不重置。跨进程重启需由未来 owner 安全协调持久水位/唯一 epoch，不能证明不复用时应停止发送，不宣称跨重启防重放。ACK 不是身份认证、已读或持久化证明。
- 新增 9 项合成单测，涵盖间隔/次数/不可变 bytes、截止边界、过期 token/重试中 ACK、重试失败、提交不确定、时钟回退/跳跃、每 peer 容量、授权失效、恢复水位及旧事件；保留 B 的 14 项及 A/codec 回归。预计 Core 108 项（text_send 23 项）、Desktop 46 项；实际待精确 PR head 双平台产品/Desktop CI 及独立 main CI。当前无本地 Rust 工具链，不声称已运行本地 cargo。

不接网络、Daemon、IPC、GUI 或 CLI；P03.03 未开始。P02 固定 #249 与家庭验收遗留不变。

首次 [PR 产品 CI #318](https://github.com/valuetodays/lanlink/actions/runs/51768506761) 两平台在 cargo fmt 检查失败（新增测试排版）；按实际诊断修正，不改变业务逻辑或门禁，重新执行精确 head CI。


## 12. P03.02C 实际 CI 验收（2026-12-25）

[PR #109](https://github.com/valuetodays/lanlink/pull/109) 首次 head `f987b15a16245afd2cd83a9fe8e3fcbf318f13e5` 产品 #318 因 rustfmt 失败；按实际诊断修复测试排版。精确修正 head `0b291e1edb182cdf5b5236874b9eb6da299dd706`，[PR 产品 #319](https://github.com/valuetodays/lanlink/actions/runs/51768693186)、[PR Desktop #40](https://github.com/valuetodays/lanlink/actions/runs/51768693188) 四个 jobs success，实际日志 Core 各108/108（text_send 23/23）、Desktop 各46/46，零失败、零忽略。squash main `b0e5cb06b833d26eb5a3c82aaf19a970356ef72d`，[Main 产品 #320](https://github.com/valuetodays/lanlink/actions/runs/51769239678)、[Main Desktop #41](https://github.com/valuetodays/lanlink/actions/runs/51769239675) 四个独立 jobs success，实际 main 日志：

| 平台 | Core | text_send（B/C 合计） | Desktop |
| --- | --- | --- | --- |
| Windows Server 2022 | 108/108 | 23/23 | 46/46 |
| Ubuntu 22.04 | 108/108 | 23/23 | 46/46 |

全部0 failed、0 ignored；既有 fmt、严格 Clippy、locked 构建与测试、产物、真实进程回归及 Desktop smoke 门禁保持。本地无 Rust 工具链，未运行本地 cargo。P03.02A/B/C 仅 Core V0/V1 自动化范围已验证；不代表实际网络发送、ACK 丢失/超时、飞秋互通、防重放、吞吐/RSS 或整个 P03 完成。下一阶段 P03.03 须先规划显式授权、同一 owner 及共享线报文号分配/跨进程恢复边界，受控接入实际 UDP，尚未开始。P02.07B3 等家庭实机遗留、固定候选 #249 不变。
