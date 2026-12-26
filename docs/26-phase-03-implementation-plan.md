# 26 · P03 文本消息实施计划

状态：2026-12-26 · P03.01A/B、P03.02A/B/C 已通过自动化研发门禁；P03.03A–E3 的已实施自动化范围完成（Linux 原生隔离正例、Windows 自动化及 D2c 拒绝门禁通过，Windows 私有网络正例 BLOCKED）。普通产品文本入口尚关闭，P03.04 正式文本 IPC/GUI/CLI 未实施，P03 全阶段及实机尚未验收。见 §42。依据 [产品路线](01-product-roadmap.md)、[通信协议设计](06-protocol-design.md) 和 [并行研发计划](25-parallel-development-and-desktop-plan.md) §0，GUI 为主要产品入口，CLI 为调试、自动化、无桌面环境的正式核心辅助入口。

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


## 13. P03.03A 真实文本接入分批实施计划（2026-12-25，设计待 CI）

P03.02C 证据归档 [PR #110](https://github.com/valuetodays/lanlink/pull/110)、[PR 产品 CI #321](https://github.com/valuetodays/lanlink/actions/runs/51770024793) 两平台实际 Core 各108/108，0 failed/ignored，squash main `a3e465a78f50f10bd1b156c973bc008457f4a519`；[Main 产品 CI #322](https://github.com/valuetodays/lanlink/actions/runs/51773658104) 已触发，本文提交时待独立核验，上一 Main Desktop #41 已通过。P03.03A 仅设计，不修改代码/CI/网络行为，不启动真实 LAN。

### 13.1 实际代码边界与接入目标

- `apps/daemon/src/discovery_config.rs` 目前仅完整 foreground discovery 命令加 `--ack-plaintext` 启用发现，背景及普通启动禁用；报文号 seed 来自 UNIX 秒，不是跨进程唯一保证。`apps/daemon/src/discovery.rs` 的 DiscoveryOwner 只代理一个 Source/DiscoverySession；`session.rs` 只读借用权威 peer table，不复制出独立网络 owner。
- `crates/lanlink-network/src/discovery_session.rs` 的 Session 持有唯一 NativeUdp、DiscoveryScheduler 和 Identity.next_packet (u64)，每 poll 最多 32 次原生接收尝试；发送目前只接受 DiscoveryAction，失败撤销 socket/peer table。文本 SENDMSG/RECVMSG 使用 u32 packet number，不能独立开第二个 socket 或重置另一个计数器。
- `authorization.rs`、`linux_udp.rs`、`windows_udp.rs` 当前仅发现动作预检/发包，原生 receive 提供完整 ingress interface/source/destination 元数据。Linux device binding + MSG_DONTROUTE，Windows scoped socket + packet info，均须保留；不能以 DiscoveryMode::AnswerEntry 冒充文本或使用普通 send_to 兜底。
- 既有 P03.01B 的严格 TextEnvelope codec、P03.02A ReceiveState、P03.02B/C SendState 保持各自职责；接入时由同一 owner 单调推进时钟、管理队列/授权/生命周期，在原生 socket 上区分发现和文本命令。此阶段以合成数据及授权隔离 fixture 为验证入口，P03.04 才新增正式 typed IPC、GUI/CLI 文本接口。

### 13.2 分批顺序及每批门禁

| 子任务 | 实施范围（候选文件） | 自动化验收与停止条件 |
| --- | --- | --- |
| P03.03A | 正式设计（本文） | 仅文档，两平台产品 CI；明确边界，不启用文本 |
| P03.03B1 | 共享线报文号与非零 epoch 分配纯逻辑；Core/Network 中的 allocator，保留 discovery-only 既有 u64 契约 | 混合分配不碰撞、预留消耗、重试不新分配、u32 上界/耗尽、epoch 回退与错误恢复；不触实际 UDP |
| P03.03B2 | owner 绑定持久高水位预留和故障封闭；仅最小元数据，复用单实例所有权；文本接入之前先验证 | 两平台临时目录的真实写入、重开、进程异常退出/并发、损坏、丢失、回滚限制、写故障、不会复用已预留区间；尚未上线文本 |
| P03.03C1 | Core/Network 纯文本 scope 与精确 PeerKey 授权/节流策略；既有 discovery policy 独立 | 本地目的单播、当前 scope/peer 在线、显式 allowlist、错误接口/源/端口/身份/广播、过期/撤销及限额边界；未授权零 ACK/零出站 |
| P03.03C2a/b | Linux / Windows 原生 scoped UDP 增加专用 SENDMSG/RECVMSG 单播动作（分别小 PR），复用已有 metadata/route preflight、源地址和 OS egress 约束 | 真实 loopback 或独立授权虚拟双链路 fixture；不截断、不回退、无多余 socket，错误类型/接口/路由/广播拒绝，P02 全量回归；未同时完成两平台前不接正式文本 |
| P03.03D1 | 同一 DiscoverySession 内部受控收发派发、队列准入/去重、ACK 决策及发送/重试调度；先 fake Transport 确定性测试 | 满队列不提交新接收、不 ACK；重复不再投递；重试复用 bytes，错源/迟到 ACK、过期、节流、混合 discovery 与 text、公平性及撤销 |
| P03.03D2 | 同一 session 的真实 socket 集成；在隔离 fixture 中注入 DATA/ACK 丢失、重复、乱序、资源耗尽、异常 | 两平台实际 UDP 证据，明确本地提交与 ACK 状态，非合成事件；隔离验证不等同真实家庭 LAN |
| P03.03E | Daemon 同一 owner 调用受控 session；显式 foreground opt-in、状态消费、失效关闭及实际进程验证（无正式文本 IPC） | 默认/旧 discovery-only 启动不处理文本；普通启动、撤销、stop、异常、再次启动；实际 binary 及 P02 回归，形成 P03.04 接口交接 |

各批精确 PR head 必须通过 Windows/Ubuntu 产品及路径适用的 Desktop CI 后 squash，独立核验 main，再开始下一批。B/C 仍不开放实际产品文本网络；D2 原生测试仅授权隔离 fixture，E 的正式入口才可能启用。平台能力不足时记 blocked，保留负例，不降低门禁。E 不代表 GUI/CLI 消息功能完成。

### 13.3 明文授权与接入不变量（计划）

- 默认及既有发现启动方式保持不变；明文文本必须另行显式启用，与发现授权、明文风险说明以及精确 peer allowlist 三者同时生效。仅前台、用户明确指定的单一接口，不新增 OS 管理员权限要求；不得从广播发现、用户名匹配、环境变量、历史地址或入站报文推断授权。不自动信任同网段所有主机。配置候选为有限运行期 allowlist（完整 interface scope、IPv4 endpoint、sender_name/host bytes），初始上限 64；具体 CLI 参数/配置语法在 E 冻结，不提前开放 IPC。选中 peer 必须存在于当前权威在线表并匹配完整键，失联/网卡变更/授权撤销立即使相关派发失效；重新发现不自动恢复已撤销授权，需明确重新授权。该 allowlist 是风险约束，不是加密身份认证。
- Text ingress 必须来自授权接口，实际目的为该接口配置的本地单播地址与 UDP/2425，实际来源为同网段可用单播、非本机地址、非零端口；不根据 envelope 自报地址选路。严格 parse 且匹配原始 peer 身份及当前会话。出站只向精确授权 endpoint 单播，逐次重查 native 预检与 socket scope，不复用过期派发，不回复广播/组播/未知源、不自动转发，不做普通 UDP fallback。收发 ACK 与 SENDMSG 同等校验；ACK 只取原 SENDMSG 报文号作关联。
- 单一 owner 以 elapsed monotonic Duration 从 0 开始推进状态；每个新 discovery/SENDMSG/RECVMSG 共用一个分配器，只有重试使用原 bytes/原号。先保留原 discovery-only u64 兼容；文本显式启用模式下三类新出站报文一律限定 u32，耗尽拒绝且停止文本，不回绕。发送预留号后即永久消耗（编码/本地错误亦不回收）；应用 MessageId epoch 与线号独立。所有未来跨进程文本启用必须先证明可安全预留新 epoch/区间，不把 UNIX 秒、随机号或进程 ID 当作防重放保证。
- B2 设计候选为 owner 持有现有单实例锁时提交应用私有的版本化高水位/epoch 元数据，先持久化预留区间上界再发包，崩溃后跳过全部已预留号。仅存版本/数值，不存地址/名字/正文；区间提交需按平台验证持久写/替换及失败恢复语义，无法证明时拒绝文本。首次初始化必须明确区分安装首次启用与已启用状态丢失；不静默重建缺失/损坏/不可确认的历史。回滚磁盘镜像、跨设备复制、恶意篡改及底层存储不兑现持久化无法由文件本身可靠判断，不能宣称防重放；对发现到的异常 fail closed，不能证明恢复时保持文本关闭，不自动重置。B2 验证具体文件布局、锁、错误与人工恢复策略，再由 E 启用。
- 接收队列无 IPC 消费者的本阶段仅在测试/受控 owner 内消费真实接纳结果，不把接纳当作 UI 已展示。候选接收队列 64 条（每条仍受 8192-byte codec 约束）；队满时保守拒绝新文本处理，暂不产生 ACK，包括可延后处理的重复包。队列有位才允许首次 ReceiveState 接纳，并在同一 owner 原子顺序完成内存入队，然后才考虑 ACK；无位/冲突/非法时不提交接收记录或 ACK。重复只消耗有限 ACK 决策，不重复入队。后续如优化队满重复 ACK，须证明不会导致新消息被误确认。
- 保留最多 32 次原生接收尝试/poll，不因文本无限 drain；发送/重试/ACK 各阶段使用有界预算、公平轮转并与发现 tick/IPC/stop 交替。C1 候选初始统一文本出站限额：全局 16 次/秒（burst 16），每精确 peer 4 次/秒（burst 4），SENDMSG、重试、ACK 均计入。无权或节流不分配出站号/不预留发送尝试；ACK 无可用额度立即放弃此次决定而非无界排队，重试待后续 poll 且遵循 Core 总 deadline。只在实际准入前扣减额度，不因此放宽现有 3 次、2 秒、10 秒及每接收键 ACK 上限。节流记录只跟随有界 allowlist，不按任意来源创建状态；参数为开发默认值，待 D2 实测和 P03.05 性能验证。
- 本地 send 成功只记 Submitted；确认从未提交才记 NotSubmitted；系统调用边界不明确记 Indeterminate。撤销/IO 终止时先封闭派发，清空接收/ACK 决策，关闭 SendState 并可观察消费结果；保留不确定语义，不把未确认写成失败或成功、不自动重发、不恢复历史内容。原生授权/路由终止继续沿用 P02 fail-closed；仅已授权会话内的正常待确认超时不应关闭发现。
- 日志仅使用已有结构化脱敏统计/错误码（例如接纳/拒绝/节流/提交/超时/撤销计数），不写正文、原始报文、真实身份地址映射；fixture 与证据仅用合成数据。保留 P02.07B3、普通账户、真实断链、目标飞秋及固定 #249；P03 实机独立选 main 候选，家庭网络重新确认实际网卡/IP 后执行，不提前在公司网络发送测试文本。

B1 是下一项独立代码任务；本文仅设计，所有新能力、参数及验收矩阵为待实施/待验证，未改变能力矩阵的现状。


## 14. P03.03A 实证及 P03.03B1 纯报文号分配器（2026-12-25，实证见 §15）

P03.02C 归档后的 [Main 产品 #322](https://github.com/valuetodays/lanlink/actions/runs/51773658104) 双平台实际 Core 108/108，0 failed/ignored。P03.03A [PR #111](https://github.com/valuetodays/lanlink/pull/111) 精确 head `d6145d3b0e3d51f34d79dcce343882c19aa43844`，[PR 产品 #324](https://github.com/valuetodays/lanlink/actions/runs/51773955251) 双平台成功，squash main `63c0f8995729f4e9096b061bb36828f4c7c0cf5a`；[Main 产品 #325](https://github.com/valuetodays/lanlink/actions/runs/51774386298) Windows/Ubuntu 实际日志各 Core 108/108，0 failed/ignored。文档-only 未触发 Desktop，上一 Main Desktop #41 已通过。

新增 `crates/lanlink-core/src/packet_numbers.rs`，无新依赖、无文件 I/O、无时钟、无 socket。仅将既有 discovery Session 的 Identity 私有 u64 计数器委托给 DiscoveryNumbers（保留 seed、递增、拒绝 u64::MAX、编码失败消耗及终止行为；不改变 UDP 路径、入口参数、授权或 P02 wire）。未来文本模式使用独立的 SharedPacketNumbers，绝不与 legacy 计数器并行分配。

- SharedPacketNumbers 是不可 Clone 的单 owner 状态，接收外部已预留的 u32 inclusive range 及非零 u64 epoch，分配新发现、SENDMSG、RECVMSG 头部编号均调用同一 allocate；ACK 原 SENDMSG 引用独立，旧重试直接使用 SendState 保存的原字节，不再调用 allocate。已分配号不可释放，编码失败亦消耗。允许 0 和 u32::MAX，最后一个号只发放一次，耗尽拒绝且不回绕，不自动跨区间。
- extend 仅当前区间消费完毕后接收严格高于旧预留上界的已预留区间，允许间隙，拒绝逆序/相交/提前延展且不改变状态。close 丢弃所有未使用号；restart 必须关闭且 epoch 严格增加（不回绕），新范围严格高于整个旧预留上界，包括未使用号；非法恢复不修改状态且保持关闭。epoch 另供 SendState 使用、不编码上网。构造器不检测跨实例复制，不证明区间持久或全局唯一；B2 负责证明预留提交/锁/恢复，D1/E 才接入 shared owner。耗尽/持久无有效新区间时未来 owner 必须封闭文本，而非回退到 legacy。
- 新增 8 个 Core 测试：legacy u64 极限；混合三个实际 codec 头与 ACK 引用；编码失败消耗及实际 SendState 重试不新分配；零 epoch/反向区间/0；u32 极限回绕拒绝；延展前置条件/间隙；关闭/重启、旧 epoch、旧区间及无状态突变；u64 epoch 极限。既有 DiscoverySession 终止测试仅调整私有 fixture，不改变断言。预计 Core 116 项、Desktop 46 项，待精确 head 双平台产品和 Desktop CI；未声称本地 cargo 已执行。保持 P02 固定 #249，B2 及后续功能未实施，未启用文本网络。


## 15. P03.03B1 实际 CI 验收（2026-12-25）

[PR #112](https://github.com/valuetodays/lanlink/pull/112) 初次 head `f1ecc7de75c6d7e2157bbd59bb13e3a0c7153`，[PR 产品 #326](https://github.com/valuetodays/lanlink/actions/runs/51778028140) 双平台因一处新增测试断言 rustfmt 排版检查失败；按实际诊断修正，不更改业务逻辑/门禁。精确修正 head `2f52b78e8667b193b5ec69e9970a8f1c8cb2ab6b`，[PR 产品 #327](https://github.com/valuetodays/lanlink/actions/runs/51778154340)、[PR Desktop #43](https://github.com/valuetodays/lanlink/actions/runs/51778154417) 四个独立 jobs success，Core 各116/116（packet_numbers 8/8）、Desktop 各46/46，零失败、零忽略。实际 main squash `d135a7f49c7342c552d2224386d70c8ba4b3071c`，[Main 产品 #328](https://github.com/valuetodays/lanlink/actions/runs/51778668606)、[Main Desktop #44](https://github.com/valuetodays/lanlink/actions/runs/51778668613) 四个 jobs success，独立 main 实际日志：

| 平台 | Core | packet_numbers | Desktop |
| --- | --- | --- | --- |
| Windows Server 2022 | 116/116 | 8/8 | 46/46 |
| Ubuntu 22.04 | 116/116 | 8/8 | 46/46 |

均 0 failed、0 ignored；既有 fmt、严格 Clippy、locked build/test、产物与真实进程回归门禁保持。P03.03B1 纯分配规则及既有发现计数器委托通过，不代表共享 owner 已运行真实文本、跨进程唯一性、持久水位、抗回滚或可靠投递。下一步 B2 持久高水位/epoch 预留及故障封闭，不提前实施 C1。无本地 cargo 执行声明。能力矩阵中真实文本仍未验证；P02 固定 #249/家庭实机遗留不变。

## 16. P03.03B2 分段实施及 B2a 持久预留日志（2026-12-25）

§15 证据归档 [PR #113](https://github.com/valuetodays/lanlink/pull/113)，[PR 产品 #329](https://github.com/valuetodays/lanlink/actions/runs/51779177835) Windows/Ubuntu Core 各 116/116，0 failed/ignored；归档 main `9811614df0537a1c18fc21b717715cd9b810a880`，[Main 产品 #330](https://github.com/valuetodays/lanlink/actions/runs/51779661662) 提交本文时待核验。文档-only 无 Desktop 变更。

为隔离持久化及平台所有权风险，将 B2 分为两个增量：

- B2a：Core 独立追加日志、文件锁、显式初始化、预留提交后发号、严格恢复、故障关闭，使用临时文件与真实子进程 kill 验证。本次不修改实际 Daemon/网络/IPC/GUI/CLI。
- B2b：绑定已有 Daemon 单实例所有权和正式应用私有持久目录，核查 Windows/Ubuntu 权限与首次初始化授权、路径与缺失/损坏处理、平台持久化边界；不自动在恢复失败后再初始化。不启用文本网络，不提前实施 C1/D1。

B2a 新增 `crates/lanlink-core/src/packet_journal.rs`，复用 SharedPacketNumbers，无新增依赖：

- 固定 24 字节小端记录（magic 版本、u64 epoch、u32 inclusive watermark、FNV-1a 误损校验），初始 (0,0)，首个会话从 1 开始。每次预留最多 4096 个号，末区间允许不足 4096，永不回绕；最大日志 1,048,577 条记录（约 24 MiB），逐条流式校验、无无限读入、无自动压缩/截断；新会话 epoch 严格递增，当前会话耗尽后才扩展同 epoch 区间。
- 显式 provision 使用 create_new，拒绝覆盖；调用者必须独立确认允许首次初始化，缺文件绝不能被视为尚未初始化。open 不创建文件，整段历史严格校验，成功锁定且追加新记录并 sync_all 之后才返回可用 owner；不会重用旧会话任何已预留号，包括未使用的尾部。
- OS 文件锁保持到 owner drop；Unix 0600、禁止多硬链接/符号链接，校验 inode/device，Windows 拒绝文件 reparse point；每次发号检查可观察文件长度和类型，失败永久关闭这个 owner，不回退到 legacy 分配器。追加失败可能留下部分记录，恢复拒绝残缺历史；若完整有效记录可读则后续新会话跳过该区间，不自动修复。日志不是聊天记录。
- 信任前提：目录必须由 B2b 保证应用私有；误损校验不抵御恶意修改、整个文件回滚、合法旧前缀替换、跨机器复制或同长原地改写。Unix 显式同步父目录；Windows 文件 sync 不构成首次创建目录元数据断电持久的证明。进程 kill 不是断电实验；未证明磁盘/文件系统兑现写入承诺。此阶段不宣称完整产品重启安全能力已完成。

预计新增 11 项 Core 测试（其中 1 项为子进程 fixture）：缺失/重复初始化、重开跳过尾部、预留扩展、损坏/截断、合法校验和但非法历史、锁竞争、真实写入失败后封闭、运行期长度改变、编号/epoch 极限、真实子进程被 kill 后锁释放及预留不复用。预期 Core 127、Desktop 46，实际以精确 head 双平台 CI 日志为准。未运行本地 cargo，不提前标记 B2 verified。P02 #249 和家庭实机验收遗留不变。

## 17. P03.03B2a 实证与 B2b1 原生私有状态目录（2026-12-25）

[Main 产品 #330](https://github.com/valuetodays/lanlink/actions/runs/51779661662) 实际 Windows/Ubuntu Core 各116/116，零失败、零忽略。B2a [PR #114](https://github.com/valuetodays/lanlink/pull/114) 首次 [PR 产品 #331](https://github.com/valuetodays/lanlink/actions/runs/51780174575) 因新增常量 rustfmt 排版失败；按诊断修正，精确 head `39d0d2375143ab019d3670f5402442826f4e98fa` 的 [PR 产品 #332](https://github.com/valuetodays/lanlink/actions/runs/51780292690)、[PR Desktop #46](https://github.com/valuetodays/lanlink/actions/runs/51780292703) 四个 jobs 均成功。实际 main `f1aa769699ca7ae52aebca51a20c3c9bfb6edeec`，[Main 产品 #333](https://github.com/valuetodays/lanlink/actions/runs/51780781291)、[Main Desktop #47](https://github.com/valuetodays/lanlink/actions/runs/51780781345) 四个 jobs 均成功，独立日志：

| 平台 | Core | packet_journal | Desktop |
| --- | --- | --- | --- |
| Windows Server 2022 | 127/127 | 11/11 | 46/46 |
| Ubuntu 22.04 | 127/127 | 11/11 | 46/46 |

0 failed、0 ignored；真实 child kill 不等于断电。B2a 通过，B2 整体尚未完成。

B2b 进一步拆分，避免同一 PR 同时修改安全边界和生命周期：

- B2b1（本次）：复用 lanlink-ipc 既有原生账户/安全 API，在 linux/windows 原生模块下新增 packet_state；与 Core 的纯日志机制分离。Linux 由 getpwuid_r 查询有效 UID 账号 home，固定 `~/.lanlink-packet-state-v1`（不使用 HOME、XDG 或 /tmp IPC 目录），检查 home 及祖先非符号链接、安全所有者与不允许 group/other 写，目录 create 新建 0700、检查所有权/权限、同步父目录。Windows 由 SHGetKnownFolderPath(LocalAppData) 获取当前账户实际系统路径，固定 `LanLinkPacketState-v1` 子目录（不读取 LOCALAPPDATA 环境变量且与日志目录分离），拒绝非本地盘及可观察 reparse point，以 CreateDirectoryW 显式写入仅当前 SID full control 的保护 DACL（文件/子目录继承），使用 READ_CONTROL 打开目录本身核验所有者、protected DACL 和单个精确 ACE。信任 OS 账户映射及系统/账户管理辖域，不防同账号恶意修改、管理员、恶意 ACL 变更竞态、磁盘回滚或未知文件系统行为；Windows 目录创建未证明断电持久性。
- 只提供固定路径查询、显式首次创建、已有目录验证三个原生方法，无自动创建/修复、无生产路径写入测试、无实际 Daemon 启动接入；即使缺目录也不推断首次使用。拒绝已存在目录的显式创建，不 chmod/改 ACL。每平台新增两项原生测试（固定路径查询；真实 temp 目录创建、权限/ACL 校验、重复创建及不安全路径拒绝）。现有 Core 127、Desktop 46 不变；以精确 head CI 为准，未运行本地 cargo。
- B2b2：在现有 canonical Instance 生命周期内才能执行明示首次创建/日志初始化、只读预检及恢复预留，验证实际日志文件所有权/ACL/链接边界并保证 journal owner 先于 Instance 释放；缺失、坏历史、无权限、路径异常及竞争均拒绝。首次初始化与历史丢失必须通过独立授权区分，不能自动重新建立命名空间。不启用真实文本或更改默认发现模式。不提前 C1/D1。P02 实机固定 #249 及所有遗留不变。

## 18. P03.03B2b1 实证及 B2b2 Daemon 所有权绑定（2026-12-25）

[PR #115](https://github.com/valuetodays/lanlink/pull/115) 精确 head `d6740e4b0f129c40f536ae82e508be3130baeafd` 的 [PR 产品 #334](https://github.com/valuetodays/lanlink/actions/runs/51789196222)、[PR Desktop #48](https://github.com/valuetodays/lanlink/actions/runs/51789196289) 四 jobs success。main `ad284ac263aaab2725e3d51aba0a95fe35a95340` 的 [Main 产品 #335](https://github.com/valuetodays/lanlink/actions/runs/51789730833)、[Main Desktop #49](https://github.com/valuetodays/lanlink/actions/runs/51789730921) 四 jobs success，实际 Main 日志 Windows/Ubuntu 各 Core 127/127、私有目录专项 2/2、Desktop 46/46，以上均零失败/忽略。既有特殊进程 fixture 仍按原门禁运行。

B2b2 本次实现：
- Core journal 新增 verified provision/inspect/open，平台回调检查实际已锁住的文件句柄，检查失败不写 genesis/不追加、不分配；inspect 读历史但不追加（要求可读写句柄及独占锁）。每次已有 check_path 再验证文件；Windows 禁止持有时普通删除/改名并拒绝 reparse point，Linux open 增加 O_NOFOLLOW/O_NONBLOCK。
- Linux 文件必须为本有效 UID 所有、0600、单硬链接；Windows 文件要求 owner 为当前 SID、单链接、非 reparse point、仅继承当前 SID 的 full-control ACE，使用原生 handle ACL/文件信息查询。继承异常/owner 不匹配拒绝，不自动调整已存在文件。目录仍需 §17 核验，信任本地账户及系统权限，不承诺防恶意同账号篡改、未知 ACL 修改竞态、磁盘回滚或跨机器克隆。
- 新 `apps/daemon/src/packet_state.rs` 提供显式离线维护，先取得正式 per-user Instance ("v1") 后才由固定目录方法访问日志 `numbers.v1`。借用 Instance 的不可克隆 PacketOwner 仅在其存活期持有持久分配器，不能释放 daemon guard 后继续分配。既有启动、发现、IPC wire、GUI/CLI 不变；不启用文本网络。为未来 E 留下 owner 绑定路径，不实施 C1/D1。
- 仅开发维护入口，必须停止 Daemon；`--initialize-packet-state --confirm-new-namespace` 仅限操作者已独立确认全新命名空间的首次配置，目录必须不存在并独占新建，失败残留原样保留；禁止因目录/日志丢失、恢复失败、耗尽而执行初始化。没有自动识别整个状态被删除的能力，不能以该旗标作为历史丢失的恢复手段。当前无实际初始化要求。`--check-packet-state` 只核验已有历史（不追加）；`--reserve-packet-state` 是开发诊断，确实永久消耗预留区间（不发送、不输出编号/路径/地址），不要循环执行。三种维护模式互斥、不得组合发现参数；异常固定脱敏错误退出，正常启动不读取/创建日志。未来 E 的正式文本授权和首次使用 UI/CLI 决策独立。
- 自动化 Core 新增 1 项回调拒绝/检查不追加；平台既有目录专项增加文件权限负例；Daemon 新增 5 项（含子进程 fixture）：参数排斥、首次创建/检查/退出后重开、竞争拒绝、损坏/缺失/硬链接拒绝，以及真实子进程 kill 后同时释放两种锁且不复用预留号。真实测试使用临时私有目录和隔离命名空间，不写生产目录，不启动 UDP；预期 Core 128、Desktop 46，实际以 CI 为准。未在本地运行 cargo。
- Windows 文件/目录同步不证明断电级持久，普通账户真实机、路径/权限特殊配置仍待目标验收。P02 固定 #249/遗留不变；不宣布真实文本能力或 P02 完成。

## 19. P03.03B2b2 实证及 P03.03C1 文本 scope/精确 peer 授权与节流（2026-12-25）

[PR #116](https://github.com/valuetodays/lanlink/pull/116) 初次 [PR 产品 #336](https://github.com/valuetodays/lanlink/actions/runs/51791511427) 因三处 rustfmt 排版失败，按诊断修正；精确 head `6f48ccb1007f514612932d7e6a2d1ef812c9d459` 的 [PR 产品 #337](https://github.com/valuetodays/lanlink/actions/runs/51791628781)、[PR Desktop #51](https://github.com/valuetodays/lanlink/actions/runs/51791628698) 四 jobs success。实际 main `fa459df7aef1bc98d403f5b42be170eeaf2b235f` 的 [Main 产品 #338](https://github.com/valuetodays/lanlink/actions/runs/51792110485)、[Main Desktop #52](https://github.com/valuetodays/lanlink/actions/runs/51792110448) 四 jobs success。独立 Main 实际日志 Windows/Ubuntu 各 Core 128/128、Daemon packet_state 5/5、原生目录 2/2、Desktop 46/46，上述测试零失败/忽略。B2 通过双平台 CI，实际断电/目标机权限及真实文本仍待验证。

C1 增量：
- 新 Core `text_policy.rs`，复用 AuthorizedInterfaces/Ingress 与 PeerKey、TextEnvelope；PeerTable 增加只读 is_online_at，精确 stale 边界拒绝，即使发现 tick 未更新状态。无变更既有 discovery policy、状态转换或 Socket。一个显式新文本会话仅指定一块网卡；allowlist 1..64 个精确、当前在线、同 scope/可用单播、非本机、非零端口的有效 UTF-8 身份键，重复/非法整体拒绝。不自动信任已发现者。
- ingress 必须实际目的为所选地址 UDP/2425 而非广播/组播，实际源端点、接口与严格解析身份完全吻合，SENDMSG/RECVMSG 均由同一入口检查。拒绝无授权的报文，返回空决策而非 ACK；本模块无发送/接收队列或报文生成。outbound 仅接受当前 allowlist 的完整 PeerKey（调用者必须使用其精确 endpoint）；原生 route/scope 核验是 C2/D1 责任。
- 单 owner 单调 Duration，整数 token bucket：初始全局 16 令牌、每 peer 4，分别以每秒 16/4 速率连续补充、上限同 burst；纳秒记账保留分数，长间隔不无限累积；只在两个桶均有额度时同时扣 1，任一不足/未授权不扣任何额度。不因未知源分配桶，不因本地 dispatch 失败返还。所有新 SENDMSG、retry、ACK 必须走同一个准入口；实际调用者先验证发送就绪和 native preflight，Allowed 后才分配报文号/保留 attempt，限流的 ACK 立即放弃，retry 继续受原 SendState deadline/attempt 约束。C1 无发包及队列，不提前 D1 的公平轮转与 per-poll 预算接入。
- 显式 revoke、观测到 stale/offline/forgotten/reappeared 或失去在线 freshness 均永久移除该会话 grant；当前网卡授权/本机地址集合变化关闭整个文本策略，恢复 snapshot 不能自动重新开放。调用者必须应用每次发现变化（即使同 poll 失联又恢复）及原生 snapshot refresh，并及时 drain 有界 revoke 列表以关闭对应发送/接收决策；未接入 D1 时本模块不能自行感知 OS/网络事件。重新授权只允许显式创建新会话，不在旧会话中反复删除添加令牌桶。
- 新增 9 项 Core 确定性测试：allowlist 上限与重复、scope/源/目的/端口/身份/ACK、网络地址/广播/本机/外网、单 peer 精确分数 refill、全局共享预算、未知源不消耗、过期及重新出现不恢复、同 poll 离线及重现、显式撤销/网卡变化/时钟逆行。预期 Core 137、Desktop 46，以实际 CI 为准；未运行本地 cargo。仍保持 P02 #249 及家庭实机遗留，未启用实际文本。


## 20. P03.03C1 Main 实证及 P03.03C2a Linux 原生文本单播（2026-12-25）

C1 [PR #117](https://github.com/valuetodays/lanlink/pull/117) 已合并，精确修复后 head `f8b6475cc51f1bae25791442a6dc92f922136243`；最初 #339 fmt 失败，修复后 [PR 产品 CI #340](https://github.com/valuetodays/lanlink/actions/runs/51793839733) / [Desktop #54](https://github.com/valuetodays/lanlink/actions/runs/51793839708) 双平台 success。实际 main `98c78acf41519d1c35777f8a550473665df508e3`，[产品 #341](https://github.com/valuetodays/lanlink/actions/runs/51794373624) / [Desktop #55](https://github.com/valuetodays/lanlink/actions/runs/51794373599) 双平台 success；实际日志 Windows/Ubuntu 分别 Core 137/137（text_policy 9/9）、Desktop 46/46，以上套件零失败、零忽略。既有隔离 fixture 由对应门禁独立执行，不将测试总数解释为实机验收。

C2a 实施边界（待当前 PR/Main CI 实证）：

- LinuxScopedUdp 复用同一个 device-bound UDP/2425 socket、IP_PKTINFO、MSG_DONTROUTE、完整数据/控制缓冲与 sticky revoke；不新增 socket、不调用普通 send_to、不把文本伪造为 ANSENTRY。专用 preflight_text/send_text 只接受选定接口和严格 SENDMSG/RECVMSG envelope；目的为直连远端单播、非任意本地地址且端口非零。共享 Linux 路由/地址观察谓词明确要求 unicast、无 gateway、无复杂 nexthop，保留 discovery broadcast/answer 原语义。准备阶段 preflight 不发包，真正 send 再次预检。原有单 datagram receive 接口保留，识别到合法文本/ACK 但目的不是选中本地单播地址时丢弃；完整 envelope 解析及精确 PeerKey 授权仍是后续 owner 责任，不能把接收原始字节视为文本交付。授权/设备/路由观察失败封闭，错误调用拒绝不发包。
- 扩展原有 Linux 必需 CI 隔离 user/netns 双 veth fixture（原 discovery/Release daemon 回归保留）：同一 socket 正常 SENDMSG 与 RECVMSG 双向，实际 source/destination/interface metadata、广播/错误网卡/非本地链路/自身/零端口/非法类型拒绝，超限报文无截断交付，实际 gateway 路由拒绝/永久撤销、端口重新绑定，未选链路无出站。只用合成 TEST-NET 地址和内容，不用宿主实体网络。增加纯 native scope 单测；保持原 CI job 与 Runner，不降低 fmt/Clippy/build/test 门禁。
- C1 peer allowlist/节流尚未接入该 native API；Windows C2b、D1 owner/队列/ACK 状态、D2 全链路隔离、E Daemon opt-in、P03.04 IPC/GUI/CLI 均不提前。C2a 不代表文本产品可用或真实 LAN/飞秋兼容。P02 固定候选 #249 及家庭实机遗留不变。

**PR #118 首轮诊断**：产品 #342 两端 fmt 失败；按实际差异修正后 #343 Ubuntu 编译、单测及前置回归通过，但隔离 fixture 在 blackhole 负例失败（job 160130907077），未达到预期撤销。native 查询显式指定源与出站接口，blackhole 刺激未产生预期拒绝，不能将该负例当作实证；改为同一隔离链路上 gateway /32 路由，并用相同 source/oif 的实际只读 route get 确认 stimulus，既有 native 无 gateway 判据不变。修改后重新执行全量 CI，不提高超时、不跳过测试。


## 21. P03.03C2a 实证与 P03.03C2b Windows 原生文本单播（2026-12-25）

[PR #118](https://github.com/valuetodays/lanlink/pull/118) 最终 head `2d580eda16dffe80abf1da51c13262c46af33d48`，[PR 产品 #344](https://github.com/valuetodays/lanlink/actions/runs/51797159377) / [Desktop #58](https://github.com/valuetodays/lanlink/actions/runs/51797159366) 四 jobs success。main `fa6afa1d11f84372117c21d04c7e7ca606580b94` 的独立 [Main 产品 #345](https://github.com/valuetodays/lanlink/actions/runs/51797711676) / [Desktop #59](https://github.com/valuetodays/lanlink/actions/runs/51797711724) 四 jobs success；实际 Main 日志 Windows/Ubuntu 各 Core 137/137、Desktop 46/46，以上零失败/忽略。Ubuntu Main job 160133476768 的 native scope 单测及真实 scoped SENDMSG/RECVMSG、negative ingress/egress、route revocation 均通过，隔离 fixture 9.500s exit=0（PR 9.352s exit=0）。保留 §20 首轮失败与修复记录；C2a 通过独立双平台门禁，不代表 Windows 真实 LAN。

C2b 实施（待本 PR/Main 精确证据）：

- WindowsScopedUdp 与 LinuxScopedUdp 同名专用 preflight_text/send_text，复用既有 exclusive、IP_IFLIST、IP_UNICAST_IF、IP_PKTINFO、TTL 及 WSASendMsg/WSARecvMsg；不新增 socket、普通 UDP fallback、自动重试或 DiscoveryAction 伪装。先严格解析 SENDMSG/RECVMSG，错误接口、非选定直连远端、本地地址及零端口拒绝；NativeAuthorization 共享原 scope/完整 snapshot refresh 与 sticky revoke。预检可由 owner 在分配编号及发送 attempt 前调用，实际 send 再次预检。
- Windows 共享原 GetBestRoute2 及地址状态两次观察：指定源及接口/对应 LUID、匹配路由前缀、无 next hop、有效 lifetime；专用文本路径明确不允许原发现定向广播的特例 loopback route，既有 discovery 门禁不改。观察失败撤销并关闭 socket，非法调用不发包。
- 原始接收接口保留；已解析为有效文本/ACK 时仅接受所选本地单播 UDP/2425，其他目的丢弃。缺失/截断/超限 metadata/data 保持原拒绝，malformed 字节不作为文本交付，未来 D1 仍必须执行 C1 精确 peer 授权、限流及 Core 状态机。单播原生路径不等于认证或可靠投递。
- Windows 新增四项测试及共享 scope 测试启用：真实 Winsock loopback 双向文本/ACK（两个私有 ephemeral 测试 socket，复用正式 send_packet/receive_packet，真实 source/destination/interface metadata）和超限拒绝；专用入口错误模式、接口、未授权与撤销零发送；纯 ingress 目的过滤；纯路由谓词拒绝 loopback/gateway/错误 LUID/源/前缀/寿命。loopback 不用生产授权替身，不证明 WindowsScopedUdp 的正向真实 LAN preflight/发送，也不运行宿主实际网卡通信。原 Linux 双 veth 与 P02 产品/desktop 门禁保留。Windows 私有多网卡网络正向/隔离、普通账户、真实断链仍待后续授权目标环境，禁止以 CI loopback 替代。未在本地执行 cargo，实际以 GitHub CI 为准。
- 不提前 D1/D2/Daemon/IPC/GUI/CLI。P02 固定 #249 与全部家庭实机遗留保持不变。


## 22. P03.03C2b 实证与 P03.03D1 分批：D1a 接收队列原子准入（2026-12-25）

[PR #119](https://github.com/valuetodays/lanlink/pull/119) 初次产品 #346 因 11 处 rustfmt 排版失败，按实际差异修正；最终 head `87b209aa7ff5540239e5024b4ac3c82c420a3887`，[PR 产品 #347](https://github.com/valuetodays/lanlink/actions/runs/51798626149) / [Desktop #61](https://github.com/valuetodays/lanlink/actions/runs/51798626089) 四 jobs success。独立 main `e9f718b26b5c640305e909f426e2e6390d1a2345` 的 [Main 产品 #348](https://github.com/valuetodays/lanlink/actions/runs/51799136342) / [Desktop #62](https://github.com/valuetodays/lanlink/actions/runs/51799136353) 四 jobs success；实际 Main 日志 Windows/Ubuntu 各 Core 137/137、Desktop 46/46，Windows Network 29/29（新增/启用文本专项 5/5），以上零失败/忽略。Ubuntu 实际双 veth 回归 9.506s exit=0。Windows 正向实际 LAN route/多 NIC 不由本机 loopback 证明。

为避免将接收缓存、ACK 与发送状态机一次性大改，D1 细化为三次独立可回归 PR：

| 子任务 | 实施范围 | 验收 |
| --- | --- | --- |
| D1a | Core 有界 FIFO、接收去重和 ACK 决策原子准入 | 满队列新包及重复包均不 ACK、不提交；具备容量后新重试可接纳；已消费去重等边界、撤销/关闭 |
| D1b | 同一 DiscoverySession、共享报文号/epoch、C1 policy 与 D1a inbox 绑定；fake Transport 发现/文本分流、ACK 决策原生预检/节流、撤销 | 保持默认纯发现和 32 次收包预算；精准 allowlist、无额外 socket、ACK 只在准入后发出，混合编号、错源及失效封闭 |
| D1c | 同一 owner 接入 SendState、发送准入、错/迟到 ACK、超时重试及公平调度 | 初次发送与重试共享限流，无权/限流不分配号/attempt，重试原字节，有限每 poll 预算及无赶工重试，完整 fake Transport 状态断言 |

D1a 本次边界：
- 在 `text_receive.rs` 新增 `TextInbox`，候选固定 64 条 FIFO，继续受严格 codec 单包 8192-byte 限制；原 ReceiveState 纯分类 API 仍保持，TextInbox 通过相同私有接收过程在一次同步 owner 借用中先校验身份、完整 envelope、时钟/缓存及队列容量，提交 dedup 和入队后才返回 ACK 决策。满队列按 §13.3 保守拒绝所有文本（包括重复，不消耗 ACK 次数），独立 ACK 入站分类不中断；满去重缓存不挤掉未过期记录。FIFO 消费不删除仍有效的去重记录。
- 过期按原 first_seen TTL 清理；若尚未消费的 FIFO 项已超过 TTL，同键重传不能再次入队或获得新的 ACK 决策，内容/标志冲突拒绝。FIFO 不因 TTL 静默丢弃已接纳消息，消费且过期后仍仅是有界去重，不承诺永久抗重放。精确 peer revoke 丢弃该 peer 的未消费项与 dedup，close 永久封闭并清空；取得的 ACK 决策须由未来 owner 在撤销/关闭时丢弃。授权由 C1 为实际 ingress/bytes 独立给出，本模块不自证授权且不发送任何包。无 IPC、GUI、持久文本或外部依赖。
- 新增 6 项确定性测试：64 满队列/重试/ACK 分类/FIFO、消费后重复及 ACK 上限、缓存容量、未消费跨 TTL、精确撤销/永久关闭、错误身份/接口/畸形/时钟回退。保留 P03.02A 原 13 项测试及全部 P02 和适用 Desktop 门禁；预计 Core 143、Desktop 46，以 CI 实际为准，未运行本地 cargo。
- D1a 不改 DiscoverySession，不启用真实/模拟网络路径；完成精确 PR/Main CI 后才进入 D1b，D1c 后才 D2；不将已接纳或 ACK 决策称为实际可靠投递。P02 固定 #249、家庭实机及全部遗留不变。


## 23. P03.03D1a 实证与 D1b 同 owner 收包/ACK（2026-12-25）

[PR #120](https://github.com/valuetodays/lanlink/pull/120) 首次产品 #349 因 11 处 rustfmt 排版失败，按实际差异修正；最终 head `77cb903ff8fcc6101c088c8d9cb74c8c98aba920`，[PR 产品 #350](https://github.com/valuetodays/lanlink/actions/runs/51800880335) / [Desktop #64](https://github.com/valuetodays/lanlink/actions/runs/51800880225) 四 jobs success。独立 main `0ddd49d37665e9f63627f2e8377df2611622e59e` 的 [Main 产品 #351](https://github.com/valuetodays/lanlink/actions/runs/51801402199) / [Desktop #65](https://github.com/valuetodays/lanlink/actions/runs/51801402315) 四 jobs success。实际 Windows/Ubuntu Core 各 143/143（新增 inbox 6/6），Desktop 各 46/46，零失败/忽略；Ubuntu 既有 scoped 隔离 9.551s exit=0。D1a 通过，不代表真实文本投递。

D1b 本次范围：

- 同一同步 Session、同一个 Transport，默认 DiscoverySession::bind 仍仅纯发现；不开放真实文本 constructor。fake fixture 在首次发现前选择同一 SharedPacketNumbers epoch/range，观察后显式授予精确在线 PeerKey；ACK 使用同源新号、extension 携带原号。不可从已用 legacy 发现分配器切换为共享源。当前仅 fixture 的内存共享源，不宣称持久 PacketOwner 已接入。
- 每 poll tick、每次发现变化和文本决策前应用 C1 snapshot/peer refresh，将撤销同步至 D1a FIFO/dedup；授权不因再次发现恢复。文本 codec 严格分流；只对当前授权的精确单播来源、已入队或允许重复 ACK 决策执行出站预检；C1 两级 token bucket Allowed 后才发号，ACK 立即执行不排队。每 poll 最多 32 次 receive（包含文本、发现及错误），最多 8 次 ACK 提交；限流/满载/无权限不分配 ACK 号。ACK 编码使用本地 ASCII 身份或明确 UTF8，无静默降级。预检、实际提交或共享号耗尽返回错误时关闭整个会话，不发送补偿 EXIT，不保留 inbox/授权。收到 ACK 暂不匹配发送记录（D1c）。
- Native Transport 只委托既有 C2a/C2b preflight/send APIs 与 snapshot；不打开新 socket，不提供产品文本入口。D1b 新增 7 个 fake Transport 测试：默认发现、混合共享号/重复、错误来源和目的/身份/畸形/入站 ACK、per-peer/per-poll 限流、满队列/32 次收包、失联及 snapshot 撤销、预检/送包/耗尽封闭。Core 143、Desktop 46 不变；实际结果以 CI 日志为准，未执行本地 cargo。
- 后续 D1c 才接入 SendState、ACK 匹配、有限重试及公平调度；D2 才做隔离 UDP fixture，E 才绑定持久 owner 及实际前台明确 opt-in。禁止提前修改 IPC/GUI/CLI 或启用任何办公网络。P02 固定 #249、家庭实机遗留不变。


## 24. P03.03D1b 实证与 D1c 发送状态及调度（2026-12-25）

[PR #121](https://github.com/valuetodays/lanlink/pull/121) 首次产品 #352 漏掉既有测试声明导致语法失败，#353 发现 26 处 rustfmt 差异，修正后最终 head `e2ace2c559c7a1b1d8293c173d1a27d6151ac292` 的 [PR 产品 #354](https://github.com/valuetodays/lanlink/actions/runs/51804803977) / [Desktop #68](https://github.com/valuetodays/lanlink/actions/runs/51804803979) 四 jobs success。独立 main `ede1cdc04e2dcc8ae84152bf6b7699f03d4e144d` 的 [Main 产品 #355](https://github.com/valuetodays/lanlink/actions/runs/51805335929) / [Desktop #69](https://github.com/valuetodays/lanlink/actions/runs/51805335905) 四 jobs success：实际日志 Windows/Ubuntu Core 各143/143、Network 分别36/36及30/30、新增 D1b 各7/7、Desktop 各46/46，上述套件均 0 failed/ignored；既有特殊 fixture 独立执行。D1b 已通过模拟门禁，未开放真实文本。

D1c 本批：
- 同 owner 持有 SendState，fixture epoch 取共享号源 epoch。Core 提供容量预检、稳定 ready ID 快照；不改原状态、deadline、重试、ACK 语义。新消息由 fixture 调用方同步提出，不新增等待草稿队列；精确授权、容量预检、原生 preflight、统一两级 token bucket 通过后才分配新号、建立记录并保留 attempt。未授权、容量满或限流不发号；编码失败已预留号不回收。Fixture 返回 None 表示未建立消息，不是正式用户 API；后续 E/P03.04 冻结 typed result及用户队列。初次发送和重试共用同一 dispatch helper。
- 先 advance，再按实际 ingress 和完整 PeerKey 匹配 ACK extension 原号；到期优先，错源、错号与迟到 ACK 不改变终态，不将 AckMatched 称为认证或可靠投递。重试复用原字节/号：最多3次、2秒间隔、10秒总 deadline，不赶工补发；限流不消耗 attempt。每 poll 最多扫描8个 ready 候选（包含被限流者），以稳定 ID cursor 跨轮旋转，不因前部限流永久阻断后部。偶/奇轮交替 ACK/重试优先，保留发现 tick、32 次接收及最多8次 ACK 提交；重试优先轮可能在处理已经到达的 ACK 前重发一次，仍受去重、限流和总 deadline 约束，实测性能待 D2/P03.05。无后台线程或第二 socket，初次发送不在 poll 重试预算中，仍受 C1 token bucket 限制。
- 每次派发刷新 snapshot/peer，失效立即同步至 inbox/SendState。提交成功只记 Submitted；Transport 未分类的 IO 错误保守记 Indeterminate 并终止，不猜测未提交；关闭清除正文/报文与授权，保留有界终态结果（重复关闭不重复追加），正常超时不关闭发现。
- 7 个新增 fake Transport 测试：错源/错号/重复 ACK，原 bytes/无赶工/重试耗尽，首次/ACK共享 token，8 候选轮转，限流不保留 attempt及迟到 ACK，ACK/重试交替，scope失效与不确定 IO终态。预计 Core 143、Network Windows 43/Ubuntu37、Desktop46，以实际 CI 为准。未在本地运行 cargo。
- 仅模拟 Transport；不接实际持久 PacketOwner、Daemon、IPC、GUI、CLI，不开办公网络。D2 隔离 fixture 及 E 显式 opt-in 仍待实施。P02 固定 #249、家庭实机遗留及飞秋兼容均保持不变。


## 25. P03.03D1c 实证与 D2a Linux 隔离原生会话（2026-12-25）

[PR #122](https://github.com/valuetodays/lanlink/pull/122) 首次产品 #356 因 15 处 rustfmt 差异失败，修正后最终 head `cda09a21ac0f7d4d57b08e9b4ff47615b04d2c3e` 的 [PR 产品 #357](https://github.com/valuetodays/lanlink/actions/runs/51807848702) / [Desktop #71](https://github.com/valuetodays/lanlink/actions/runs/51807848685) 四 jobs success。独立 main `238d60b1fdd55d6cd376cef177bb5088fb07ac04` 的 [Main 产品 #358](https://github.com/valuetodays/lanlink/actions/runs/51808345787) / [Desktop #72](https://github.com/valuetodays/lanlink/actions/runs/51808345826) 四 jobs success：实际日志 Windows/Ubuntu Core 各143/143、Network 43/43及37/37、新增 D1c 各7/7、Desktop 各46/46，以上套件均零失败/忽略；既有特殊 fixture 独立执行。D1 已通过 fake Transport 门禁，不等同真实 UDP。

D2 拆分为独立可核验增量，先 Linux 再扩大故障及平台覆盖：
- D2a（本次）：复用现有 Linux user/netns、选中/排除双 veth，新增一个仅编入 unit-test binary 的命名空间专用测试；真实 NativeUdp 和原 Session/共享内存号源/精确授权/SendState/TextInbox，全链路 discovery→首次发送→错号 ACK 且暂不返回有效 ACK→原 bytes 重试→正确 ACK→真实入站重复 SENDMSG→一份入队与一次 ACK→关闭与端口释放。Python 独立对端验证实际源/端口、原字节与共享序列、排除链路安静。实际等待使用单调时钟且有界，不伪造 NativeAuthorization/ingress；无新增产品入口、不使用实际办公/家庭网卡。
- D2b：Linux 扩充乱序、入队满载、迟到/丢失 ACK 到期、撤销与重连拒绝，按测试证据明确状态与收发限制。
- D2c：Windows 隔离完整 Session 验证，复用既有 Winsock/私有环境能力；若 hosted runner 无法提供真实受控多网卡拓扑，明确 blocked 并保留可运行的 fixture/loopback 证据，不能将 Linux、模拟测试或仅 native loopback 当作 Windows 真实会话通过。未经维护者授权不对物理网卡发报文。D2 整体在满足目标证据或明确记录阻塞前不宣称完成。

D2a 验证方式：普通 Windows/Ubuntu workspace 执行原套件；Linux 新专用测试标记 ignore（仅常规 cargo test 不执行），在产品 CI 增加独立必需步骤，准确从 cargo JSON 获取本次 lib test 可执行文件后由现有 Python harness 在新 namespace 中执行 exact test，要求 1 passed / 0 failed / 0 ignored 和专用 PASS marker 及独立 peer assertions；测试二进制不进入产品产物。脚本要求独立 namespace、只有预期 TEST-NET 地址、无 default route，固定选中接口；保留原 P02 隔离/下载 Release 门禁和 Desktop 范围。未本地执行 cargo，实际结果以精确 PR/Main CI 日志为准。D2a 仅 Linux 真实受控 UDP，Windows 此批只做原有回归，不替代 D2c 及家庭实机。持久 PacketOwner、Daemon opt-in、IPC、GUI、CLI 都不提前。P02 固定 #249 和全部实机遗留不变。


## 26. P03.03D2a 实证与 D2b Linux 隔离故障会话（2026-12-26）

[PR #123](https://github.com/valuetodays/lanlink/pull/123) 首次产品 #359 因 6 处 rustfmt 差异失败，按实际差异修正。最终 head `8f6a50c9d8cb99263ec56635c004dc1a2d87fe5d` 的 [PR 产品 #360](https://github.com/valuetodays/lanlink/actions/runs/51809649967) / [Desktop #74](https://github.com/valuetodays/lanlink/actions/runs/51809649937) 四 jobs success。独立 main `c47a1af2bf362c5eba3328c6a120ee61e0ef2826` 的 [Main 产品 #361](https://github.com/valuetodays/lanlink/actions/runs/51810197378) / [Desktop #75](https://github.com/valuetodays/lanlink/actions/runs/51810197391) 四 jobs success。实际 Windows/Ubuntu Core 各143/143、Desktop 各46/46；Windows Network 43/43，Ubuntu Network 常规37 passed / 0 failed / 1 ignored（专用 test 在独立门禁执行）。PR Ubuntu job 160171425893、Main Ubuntu 160173181039 的专用 D2a exact test 均 1 passed / 0 failed / 0 ignored（2.62s / 2.64s），均有 [PASS] D2a NativeUdp session ACK retry duplicate and port release 及 [PASS] D2a isolated peer wire assertions and excluded link quiet。不是物理 LAN 性能数据或 Windows 全会话证据。

D2b 本批范围（待实际 PR/Main CI）：

- 复用 D2a 真实 NativeUdp/Session、双独立 veth、共享内存编号及实际发现后显式精确 PeerKey 授权；抽取测试专用公共初始化，不改产品入口、授权逻辑、Codec 或状态机参数。每个专项独立全新 namespace；新增一个 Linux-only exact ignored test，常规套件预计 37 passed / 2 ignored，D2a/D2b 各独立强制执行。
- 独立 UDP 对端发送先 301 后 300 的乱序号码及其余62条合成无 ACK 文本；总计64条，满载时额外 SENDMSG（请求 ACK）和独立 barrier ACK。验证满队列未 ACK、ACK 入站仍匹配发送记录、消费一条后重传被接纳并真实 ACK、全部 FIFO 顺序/编号/内容与容量。真实对端严格检查完整字节、源、共享号及无多余 ACK。
- 独立发送记录不返回 ACK，真实单调时钟下只提交3次相同 wire bytes，最终 OutcomeUnknown而非断言未送达。终态后通过实际无 ACK 标记触发迟到 ACK 和入站 witness，验证旧状态不改变。随后有一条等待 ACK 的新消息过程中对端发送 EXIT/重新 ENTRY，确认已撤销授权不自动恢复，丢弃未消费 witness，待 ACK 记录变 OutcomeUnknown，拒绝重新出现后的文本及 ACK/新发送；等待超过重试间隔，检查无旧重试及无未授权 ACK，关闭、终态及原端口重新 bind。
- 保留 D2a、P02、Desktop 所有门禁。新增 D2b exact test 使用同次 cargo JSON 获取的 lib test binary，执行要求 1 passed / 0 failed / 0 ignored 和两个专项 PASS marker。Linux 数据使用 TEST-NET、无默认路由、无宿主网卡，子进程组限时清理。不在本地运行 cargo/网络；以 GitHub 实际证据为准。此批验证 peer 逻辑撤销和重新发现，不证明物理断链、持久 epoch 或 Windows 多网卡；D2c、E 以及 P03.04 不提前，P02 固定 #249 与家庭实机遗留不变。


## 27. P03.03D2b 实证与 D2c Windows 私有会话 fixture（2026-12-26）

[PR #124](https://github.com/valuetodays/lanlink/pull/124) 首次产品 #362 因3处 rustfmt 差异失败，按日志修正；精确 head `ac7bccb36a3e915c5514a55f95d4e3f61f6a1768` 的 [PR 产品 #363](https://github.com/valuetodays/lanlink/actions/runs/51813477069) / [Desktop #77](https://github.com/valuetodays/lanlink/actions/runs/51813477055) 四 jobs success。独立 main `96c6d8795cb9e94a72f4a362cd83c514b304a543` 的 [Main 产品 #364](https://github.com/valuetodays/lanlink/actions/runs/51814015904) / [Desktop #78](https://github.com/valuetodays/lanlink/actions/runs/51814015901) 四 jobs success。实际 Core 143/143、Desktop 46/46 各平台，Windows Network 43/43；Ubuntu 常规37 passed / 0 failed / 2 ignored（专项后续强制执行），PR Ubuntu job 160183644699 / Main Ubuntu job 160185353561 的 D2a exact 各1/1（2.64s / 2.64s）、D2b exact 各1/1（8.35s / 8.33s），均 0 failed/ignored、对应 NativeUdp marker 及 peer wire assertions / excluded link quiet marker。D2b 仅验证实际受控 Linux UDP 与逻辑 peer 撤销，不代表物理断链或其他平台。

### D2c 环境结论及实施范围

Main #364 Windows job 160185353202 的只读 inventory 实际输出 Hyper-V feature True、private switch/VM cmdlet True、vmms Running、Docker CLI True、`private_lab_proven=false`。P02 §8.27–8.28 已由维护者暂缓 Windows Guest G0–G3 hosted 资格，没有获准 Windows guest 镜像/系统启动证据。本次不再次下载、安装、启用 Hyper-V、配置宿主网卡/防火墙或增付费 runner；不使用普通 Windows runner 实际 NIC。Windows 完整隔离会话正例状态明确 **blocked（授权三 guest 拓扑未提供）**，不是测试成功。

- 复用同一 test-only Session/NativeUdp、D2a 正常/D2b 故障断言，将实际 native 测试主体及 fixture 初始化共用，保留 Linux exact 测试名及强制门禁。Windows 各新增一个独立 exact ignored wrapper；实际运行必须显式 opt-in，先进行有界 PowerShell 无 IPv4/IPv6 default route、无 forwarding 查询及严格本机合成 IPv4 snapshot、不同接口及前缀检查，才绑定正式 WindowsScopedUdp。实际发现后再授权，断言仅允许一个已发现对端、共享号、原包、重复/队列/迟到 ACK、终态、撤销、重新发现未授权、exclusive port release。没有测试授权绕过、无新产品接口。
- 复用 P02 三 guest Python controller/peer（独立的两个 Linux 对端）；新增两个 text mode 及固定控制命令。先以真实 exclusive wildcard baseline 观察排除链路的 ENTRY、SENDMSG、ACK，关闭后再启动 exact test。允许端观察实际首次 SENDMSG 后通知 ACTIVE，controller 在真正 scoped 会话运行时要求排除端再次发送这三包，并确认 SENT，再允许正例继续。独立对端验证完整 wire bytes、源端口、共享序列、必要重试、ACK 及 quiet。结果必须含 exact 1 passed / 0 failed / 0 ignored、对应 Rust marker、独立 peer 验证及排除链路 quiet；失败不输出原始诊断或 native inventory，不自动重试、不假设可靠投递。controller 关闭 owned subprocess 和控制连接；只运行在独占、完全离线、由维护者确认实际 hypervisor Private switch 的 guest。
- 普通 CI Windows 常规 Network 预计43 passed / 2 ignored（两个正例确实未执行）；新增独立必需 opt-in refusal step，显式 unset 环境标志后逐个执行 exact ignored wrapper，要求 cargo exit 101、特定拒绝 marker 及 0 passed / 1 failed / 0 ignored（故意拒绝，不能算正例通过），在任何 native 查询/bind 前拒绝；输出 BLOCKED。双平台 Python fixture 单测增加3项纯 mock（完整字节与选择、正常/故障独立对端脚本），既有 Winsock loopback、两平台产品/Desktop、Linux D2a/D2b 保留。未在本地运行 cargo；以实际 PR/Main 日志为准。正常 runner 的编译、mock、拒绝、loopback、Linux 结果均不能代替 Windows 正例。

### 后续 Windows 正例复现（暂不要求维护者现在执行）

按 P02 §8.17 topology：Windows x64 controller 两张 NIC 分别位于仅 guest 间通信的两个 Private switch；选中/排除 Ubuntu guest 各一 NIC。无宿主 vNIC、NAT、桥接、路由转发、默认网关和外联 NIC；先独立验证实际 hypervisor 附着关系，不把地址清单当作隔离证明。实验地址为 192.0.2.1/24 ↔ 192.0.2.2/24、198.51.100.1/24 ↔ 198.51.100.2/24，均为 TEST-NET 合成地址，与 P02 家庭实机实际 IP/网卡编号无关。仅在隔离、防火墙只开放本实验 UDP/2425、TCP/2426 且控制端独占的授权 guest 使用。工具不更改任何网卡、路由、防火墙或虚拟化配置。先在获准环境准备相同 commit 及锁定依赖、工具链和 test binary，断开外联后才测试；不复制 hosted OS，不使用未获准镜像。

每次模式启动两个 Linux peer（两 guest 各运行一条）：

```bash
python3 tools/p02-04/verify-windows-isolation.py --private-lab --peer allowed
python3 tools/p02-04/verify-windows-isolation.py --private-lab --peer excluded
````

Windows Git Bash（已准备好离线 Rust 依赖；在仓库根目录，预计首次构建数分钟、每 mode 测试约10–45秒，仅估计）：

```bash
cargo test -p lanlink-network --lib --no-run --locked --offline --message-format=json > d2c-cargo.json && test_binary=$(python -c 'import json; rows=[json.loads(line) for line in open("d2c-cargo.json",encoding="utf-8")]; paths=[r["executable"] for r in rows if r.get("reason")=="compiler-artifact" and r.get("target",{}).get("name")=="lanlink_network" and r.get("profile",{}).get("test") and r.get("executable")]; assert len(paths)==1; print(paths[0])') && python tools/p02-04/verify-windows-isolation.py --private-lab --controller "$test_binary" --text-session roundtrip
```

两个 peer 每次退出后重新启动，再执行第二模式（同一 Git Bash 会话）：

```bash
python tools/p02-04/verify-windows-isolation.py --private-lab --controller "$test_binary" --text-session faults
```

两次 mode 必须均 exit=0、D2c excluded-link baseline、exact 1/1、专用 Rust marker、selected peer wire assertions / excluded link quiet；只回传脱敏 marker/START/END 耗时。运行版本、hypervisor/guest OS、授权与拓扑由操作者另行归档。不用普通办公网络替代，不标记 D2 或 Windows LAN 完全 verified。D2c fixture 自动化门禁通过后仍保留正例 blocked；可按 §25 明确记录阻塞进入 E 的独立受控开发，实机及 Windows 完整正例不取消。P02 固定 #249 与全部实机遗留不变。


## 28. P03.03D2c 实证与 E1 持久编号会话适配（2026-12-26）

[PR #125](https://github.com/valuetodays/lanlink/pull/125) 精确 head `d6091dc34f6978cee2e8de1a960f0ae7c8cae9ed` 的 [PR 产品 #365](https://github.com/valuetodays/lanlink/actions/runs/51815458679) / [Desktop #79](https://github.com/valuetodays/lanlink/actions/runs/51815458694) 四 jobs success。独立 main `96d962144a81445826e3a530c0a04e56eef2950b` 的 [Main 产品 #366](https://github.com/valuetodays/lanlink/actions/runs/51815951817) / [Desktop #80](https://github.com/valuetodays/lanlink/actions/runs/51815951840) 四 jobs success。实际双平台 Core 各143/143、Desktop 各46/46、Python fixture 各6/6；Windows Network 43 passed / 0 failed / 2 ignored，两个独立 opt-in refusal 门禁均 PASS、正例 BLOCKED；Ubuntu Network 37 passed / 0 failed / 2 ignored，D2a/D2b exact 均各1/1、0 failed/ignored（PR 2.64s/8.34s，Main 2.63s/8.34s）。Windows private guest 正例仍未执行，D2 不标记完全 verified。允许 E 独立推进，不降低最终验收要求。

### E 分批边界

- E1：将已锁定并完成范围预留的 PersistentPacketNumbers 作为 DiscoverySession 可选的独占编号来源，复用原生 bind 边界及现有发现/文本/ACK/重试路径。正常停止或错误永久关闭编号而不提前释放日志锁；失败绝不回退 legacy 或重新 provision。原有 bind/默认启动不变；持久 bind 仍仅发现，不创建文本授权；文本测试仅合成 Transport。当前批次不变更生产 Daemon、CLI、IPC 或 GUI 入口。
- E2：显式 foreground opt-in 配置与同一 Instance owner 生命周期；先验证文本身份、隔离拓扑及精确授权约束，再绑定网络，默认无文本。已使用 legacy 时间种子的身份不能直接切换到从1开始的持久号段；必须使用明确的新未使用身份命名空间或另行论证迁移，不声称不同身份或历史之间全局不重复。不得仅以文件缺失推定新命名空间。文本接入前核查 epoch/授权与身份一致性。
- E3：有限状态消费、撤销和终止清理、实际 binary 正负例与 P02 回归；使用授权隔离环境，Windows 私有正例仍按 D2c 阻塞条件，不以拒绝测试替代。形成 P03.04 IPC/GUI/CLI 的接口交接，不在 E 扩张正式文本 IPC 或启用默认文本。

E1 验证计划（待实际 PR/Main CI）：Core 新增 close 幂等、锁持有及恢复跳号；Network 复用 fake 会话验证真实临时 journal 的 ENTRY/ANSENTRY/SENDMSG/ACK/EXIT 序列连续、重试 wire bytes 不变、epoch 关联、stop 后拒绝分配、owner 存续时拒绝 reopen，drop 后跳过保留范围；关闭来源后初始 poll 失败并 revoke、无报文；持久 bind 无选择或身份不合法时在 native bind 前拒绝并烧号段。Daemon 使用真实独占 Instance/本机验证日志检查无效 bind 的失败不释放 Instance，再恢复不复用号段。无实际产品网络或物理 LAN 变更。所有既有 Windows/Ubuntu 产品、Desktop、Linux D2a/D2b、Windows D2c refusal 保持；未执行本地 cargo，以实际 CI 为准。P02 固定 #249 与实机遗留不变。


## 29. P03.03E1 实证与 E2a 显式候选授权（2026-12-26）

[PR #126](https://github.com/valuetodays/lanlink/pull/126) 精确 head `f03c6fc4d17a5475c7031d0bf8a17f118975ef59` 的 [PR 产品 #367](https://github.com/valuetodays/lanlink/actions/runs/51821257029) / [Desktop #81](https://github.com/valuetodays/lanlink/actions/runs/51821256991) 四 jobs success。独立 main `cef2d16f261f3f3b23627ed56089e233cc7732fa` 的 [Main 产品 #368](https://github.com/valuetodays/lanlink/actions/runs/51821828517) / [Desktop #82](https://github.com/valuetodays/lanlink/actions/runs/51821828535) 四 jobs success。实际双平台 Core 144/144、Desktop 46/46，本批新增5项各平台5/5（Core 1、Daemon 1、Network 3）；Windows Network 46 passed/0 failed/2 ignored，D2c 两 refusal PASS、正例 BLOCKED；Ubuntu Network 40 passed/0 failed/2 ignored，D2a/D2b 独立 exact 各1/1（PR 2.63s/8.34s，Main 2.64s/8.34s），两类 marker 均 PASS。E1 独立门禁完成。

### E2 分批与边界

- E2a 本批：Core 抽取纯候选 allowlist 检查（scope、上限、重复、精确 PeerKey，不生成 grant）；Network 以持久 owner 的实际 epoch、本地完整文本身份、显式 selection 及候选列表创建 pending text，在正式 native bind 前完成结构检查和只读 snapshot 检查，实际 bind 的 scope 必须一致；无候选的原 bind 路径不变。候选不等于授权，首次 poll 之前/期间均不处理文本。caller 必须在同一会话成功 poll 观察到所有确切在线 peer 后主动且仅一次 activate；重新核对 snapshot、scope、epoch、所有在线 peer，任一不符或重复调用即终止会话，不回退 legacy、不重新绑定或重新授权。由 caller 独立确认授权隔离网络、新身份命名空间及 owner，不把 native snapshot 当作拓扑证明。无生产 Daemon 调用，未开放对外发送或消费接口。
- E2b 后续：显式前台配置、精确 PeerKey/隔离限制、未使用命名空间约束与既有 Instance/PacketOwner 持有关系；设置有界的候选等待，只有已观察且允许的精确 peer 才能显式 activate。默认及旧 discovery-only 行为不变。正式进程启用前确保状态消费明确，不将 ACK 当作用户已读或无损存储证明；如需将消费与进程接入合并，则同一安全门禁完成后才公开 opt-in。
- E3：已有状态消费、撤销、终止清理与实际 binary 隔离正负例验证、P02 回归，不实施 P03.04 正式文本 IPC/CLI/GUI。Windows private 正例仍 blocked。保留 P02 实机候选 #249。

E2a 计划新增5项（Core 1、Network 4）：纯候选结构校验无 grant；待授权时忽略 SENDMSG/无 ACK，实际精确 discovery 后显式 activate、正确 epoch 和号序，未知 peer 不被接纳，重复 activate 关闭；未发现精确 peer/新快照变化拒绝；首 poll 前拒绝、legacy 号源拒绝；非法文本身份及 epoch 不一致拒绝。真实临时 journal 与 fake transport，无本机 native bind 或物理网卡访问。保留双平台产品及 Desktop、Linux D2a/D2b 原生专项、Windows D2c refusal；未本地执行 cargo，实际结果待 CI。


## 30. P03.03E2a 实证及 E2b1 有界候选等待（2026-12-26）

[PR #127](https://github.com/valuetodays/lanlink/pull/127) 精确 head `0cb8f1692bd12d5196fbe47379c6afc8cc9a1382`，[PR 产品 #370](https://github.com/valuetodays/lanlink/actions/runs/51836313439) / [Desktop #84](https://github.com/valuetodays/lanlink/actions/runs/51836313454) success，已合并。实际 main `6dbfde7249cdfde69fdfe9f9390462b0d67207cc` 的独立 [Main 产品 #371](https://github.com/valuetodays/lanlink/actions/runs/51836813326) / [Desktop #85](https://github.com/valuetodays/lanlink/actions/runs/51836813318) 四 jobs success。实际 Main 日志：

| 平台 | Core | Network 常规 | E2a 新增（含 Core 1、Network 4） | Desktop |
| --- | --- | --- | --- | --- |
| Windows Server 2022 | 145/145 | 50 passed / 0 failed / 2 ignored | 5/5 | 46/46 |
| Ubuntu 22.04 | 145/145 | 44 passed / 0 failed / 2 ignored | 5/5 | 46/46 |

Core/Desktop 零失败、零忽略。Ubuntu 独立 D2a/D2b exact 各1/1、零失败/忽略（2.64s/8.35s），实际 marker PASS；Windows 两 refusal marker PASS，正例 BLOCKED，不将预期拒绝的专项失败退出当作正例。E2a 独立门禁完成。

### E2b 分批

- E2b1（本批）：先建立供 Daemon owner 使用的非授权 readiness 查询及有界候选等待。仅修改 Network 既有 session，首次 poll 起单调 10 秒（排除精确截止点），不因新观察或轮询重置；到期/时钟倒退在下一 poll 的任何 transport 操作前永久 abort，不自动 activate 或退回 legacy。选择 10 秒作为开发候选等待上限，不是产品发现性能 SLA，也不保证 native 查询本身的墙钟时间。readiness 应紧随成功 poll 调用；无首次 poll 则 false，只查询精确在线 PeerKey；重新检查 snapshot、epoch，失配终止；成功 ready 不表示 grant，仍须调用一次 E2a activate（再次验证）。原 discovery-only 路径无等待期限变更。
- E2b2：Daemon 前台配置、精确 allowlist 解析、明确隔离与未用身份命名空间确认；同一 canonical Instance 下恢复 PacketOwner，再向 session 移交锁，保证 session 先于 Instance 销毁，不自动 provision。将 readiness/截止门禁接入前台 owner 循环，准备显式 activate；如状态消费尚未完成，保持真实文本入口不公开。
- E3：有限状态消费、撤销、异常终止、实际 binary 正负例与 P02 回归；公开开发 opt-in 必须等该安全门禁完整通过。P03.04 正式 IPC/GUI/CLI 不提前。

E2b1 新增 Network 3 项确定性测试：错误 peer 不满足 readiness、精确观察仅 ready 无 grant；重复 poll 不延长 deadline，截止前后及无进一步接收；snapshot 变化撤销。预计 Network Windows 53、Ubuntu 47 passed（各2专项 ignored），Core 145、Desktop 46 不变，以精确 PR/Main CI 实际日志为准。未本地运行 cargo，不宣称 E2b 整体已完成。本批不修改生产 Daemon 参数或打开文本通信，不启动真实 UDP。P02 固定 #249 及家庭实机所有遗留不变。

### E2b1 首轮 CI 诊断（未通过）

[PR #128](https://github.com/valuetodays/lanlink/pull/128) [产品 #372](https://github.com/valuetodays/lanlink/actions/runs/51887409237) Ubuntu 在既有 Daemon 单测中出现两项失败：`packet_state::tests::explicit_initialization_and_read_only_inspection`（179 行 inspect）、`rejected_persistent_bind_burns_range_but_keeps_instance_owned`（211 行 recover），均为释放旧 journal 后重新取得锁返回 WouldBlock。Core 145/145 通过，但该 job 未运行到 Network 套件，不能宣称新增测试通过。

检查 Journal 原来仅依赖 File drop 关闭 descriptor，而 Unix 共享 open file description（例如并行测试 fork/exec 的短暂继承）可能仍持有 flock；这是与观察一致的待验证解释，未直接观察到该轮 fork 继承。针对所有成功取得 journal 锁的路径引入内部 RAII LockedFile，正常释放/失败 unwind 时显式 unlock，再由 File drop 关闭，未成功取得锁绝不 unlock。现有 close() 仍仅停止发号、不提前释放锁；不改变持久号段、同步、授权或单 owner 判据；未引入 retry、sleep、串行化或跳过失败。本次加 Unix duplicate descriptor 回归：带重复 descriptor 的 close 仍拒绝竞争，在 owner drop 后可恢复、epoch 递增并跳过尾部。预期 Ubuntu Core 146、Windows Core 145；实际以新精确 PR head 及独立 Main CI 为准。未在本地执行 cargo。


## 31. P03.03E2b1 实证及 E2b2a 候选配置与 owner 移交（2026-12-26）

[PR #128](https://github.com/valuetodays/lanlink/pull/128) 最终 head `3ad93d8f5c5b8c461f4bc399b36b07615f8c12a8` 的 [PR 产品 #374](https://github.com/valuetodays/lanlink/actions/runs/51887634865) / [Desktop #88](https://github.com/valuetodays/lanlink/actions/runs/51887634898) 四 jobs success。实际 main `1db3730a6b873dbadde06fa144d29387089c6b08` 的独立 [Main 产品 #375](https://github.com/valuetodays/lanlink/actions/runs/51888113460) / [Desktop #89](https://github.com/valuetodays/lanlink/actions/runs/51888113528) 四 jobs success。实际 PR 与 Main 测试一致：

| 平台 | Core | Daemon 常规 | Network 常规 | E2b1 Network 新增 | Desktop |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 145/145 | 25 passed / 0 failed / 3 ignored | 53 passed / 0 failed / 2 ignored | 3/3 | 46/46 |
| Ubuntu 22.04 | 146/146 | 34 passed / 0 failed / 3 ignored | 47 passed / 0 failed / 2 ignored | 3/3 | 46/46 |

Core/Desktop 零失败、零忽略；Ubuntu 新增重复 descriptor 回归通过、#372 两项 Daemon journal 测试恢复通过。不能据此断言直接观测到此前 fork 竞态；现有修复及独立门禁通过。Ubuntu D2a/D2b exact 各1/1、零忽略（PR/Main 均2.64s/8.35s），实际 markers PASS；Windows 两 refusal PASS、私有拓扑正例 BLOCKED。E2b1 完成，P02 固定 #249 与现有实机遗留不变。

### E2b2a（本批）及后续边界

- 将前台参数结构与 owner 移交先做可测试的内部 seam；仅 test build 编译候选模块与移交 helper，非公开 binary 参数，普通前后台/discovery-only/离线维护行为不变。拟议内部语法 `--foreground --text-candidate INDEX IPV4/PREFIX LOCAL_NAME LOCAL_HOST --ack-plaintext --confirm-isolated-network --confirm-no-legacy-identity --peer IPV4:PORT PEER_NAME PEER_HOST [--peer ...]`；仅限后续开发 harness 使用，当前正式 Startup::parse 必须拒绝。
- 复用已有选择和 ASCII alias（1..64字节）约束；规范 IPv4:port（非零端口），peer 地址在唯一所选子网内且非网络/广播/本机地址；1..64 个明确完整 PeerKey，不接受空表、重复、通配、隐式候选、环境变量或后台模式。两个确认只是操作者承诺授权隔离网络、使用与旧时间种子身份不相交且同一持久历史的专用身份命名空间，不证明物理拓扑/历史真实性，也不意味着每次重启初始化新命名空间。后续真正 native bind 仍必须核验 snapshot 和全局本地地址、epoch/完整身份，不以纯解析替代该检查。
- real isolated Instance + verified journal 的移交 seam：同一 Instance 持有期间恢复 PacketOwner，移交独占 numbers 给 binder，成功时 CandidateOwner 按字段声明顺序先析构 source 再析构 Instance；不打开真实 socket，本批 binder 使用合成 source。恢复失败不调用 binder 或 provision；bind 失败烧掉已预留区间、释放 owner，不回退其他号源。三项测试实际竞争、source drop 时 Instance 仍独占、journal lock、重开跳号；bind 失败及缺失历史不回建。候选解析四项测试覆盖精确映射、现有公开 parser 拒绝、各缺失/错误确认、边界及上限。预计每平台新增 Daemon 7（Windows 32、Ubuntu 41 passed，原3项 ignored），Core/Network/Desktop 数量不变，未本地执行 cargo，以 CI 为准。
- E2b2b：将上述 seam 晋升至内部前台 owner 循环，与真实 DiscoverySession::bind_persistent_text 及 E2b1 readiness/截止接合；用有限、可测试 source 状态机准备显式 activate，生产 binary 在 E3 前仍不接受新参数。E3 再处理状态消费、撤销、退出及实际进程门禁，然后才公开开发 opt-in；不提前实现 P03.04 IPC/GUI/CLI。禁止使用实际家庭/公司网络自动执行实验。


## 32. P03.03E2b2a 实证及 E2b2b 前台候选 owner 循环（2026-12-26）

[PR #129](https://github.com/valuetodays/lanlink/pull/129) 产品 #376 在 fmt（九元素 slice pattern）失败，#377 双平台严格 Clippy 对固定四项分组 `chunks_exact_to_as_chunks` 失败；按实际诊断改为 `as_chunks::<4>()` 并显式拒绝 remainder，不绕过门禁。最终 head `088a07aa1691cc614802991470a9cebcbed92e39` 的 [PR 产品 #378](https://github.com/valuetodays/lanlink/actions/runs/51889110962) / [Desktop #92](https://github.com/valuetodays/lanlink/actions/runs/51889110936) 四 jobs success。实际 main `414101e7211b432dd38b76be2457b038734b06b1` 独立 [Main 产品 #379](https://github.com/valuetodays/lanlink/actions/runs/51889560746) / [Desktop #93](https://github.com/valuetodays/lanlink/actions/runs/51889560547) 四 jobs success。实际日志：

| 平台 | Core | Daemon 常规 | Network 常规 | E2b2a Daemon 新增 | Desktop |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 145/145 | 32 passed / 0 failed / 3 ignored | 53 passed / 0 failed / 2 ignored | 7/7 | 46/46 |
| Ubuntu 22.04 | 146/146 | 41 passed / 0 failed / 3 ignored | 47 passed / 0 failed / 2 ignored | 7/7 | 46/46 |

Core/Desktop 零失败、零忽略；Ubuntu D2a/D2b native exact marker PASS，Windows D2c 两 refusal PASS，私有拓扑正例 BLOCKED。E2b2a 独立门禁完成。P02 固定 #249 与实机遗留不变。

### E2b2b 实施边界（本批）

- 仍仅 test build 编译内部构造与候选循环，公开 Startup 不接受新参数。内部 native 构造使用 canonical Instance v1，再验证原私有 journal 目录、恢复并移交同一锁给实际 DiscoverySession::bind_persistent_text；不自动 provision、不接受另一个目录或环境默认值、不回退 legacy。函数签名类型检查但不运行真实 native bind；尚非实际进程验证。
- CandidateSource 复用 DiscoveryOwner / Source / Instance::poll_discovery 与现有 run_until，不添加线程或监听端口。成功 poll 后立即检查 peer table、pending readiness；未准备消费（真实 native 构造固定 false）绝不 activate，仍受 Network E2b1 10 秒单调截止门禁。合成 source 测试显式预备路径：仅当本轮成功 poll 且 readiness true 才调用一次 activate；已 active 不再查询 pending 或重复激活；poll/readiness/activation 失败终止并 abort，不接受再次 poll 或回退。布尔值只用于内部门禁测试，不是产品授权/消费证明。E3 须建立真实有限消费并显式准备后才能开放实际授权；不在 E2b2b 公开启动参数。
- 循环消费 CandidateOwner，正常停止沿既有 DiscoveryOwner::stop；源或 publication 撤销以错误返回，不继续作为普通 disabled discovery 运行；IPC 错误 unwind 及取消保证先 drop DiscoveryOwner/source，再 drop Instance。真实本机 isolated fixture 测试预取消、poll 后停止及 poll 失败三分支，使用合成 source 与实际 verified journal，重开烧掉旧预留段。
- 预计新增 Daemon 5 项（四 candidate tests 加一 owner loop）；Windows 37、Ubuntu 46 passed，仍各3 ignored；Core/Network/Desktop 数量不变。未本地执行 cargo，实际以精确 PR/Main CI 为准。后续 E3 有界状态消费、终止撤销及实际 binary 正负例；P03.04 正式文本 IPC/CLI/GUI 不提前。

## 33. P03.03E2b2b 实证及 E3a1 Network 有界状态消费（2026-12-26）

[PR #130](https://github.com/valuetodays/lanlink/pull/130) 首轮产品 #380（51890227872）双平台 fmt 失败，按日志修复 text_candidate.rs 换行，不绕过门禁。最终 head `4705be335f55ccbfa87f2e7511f24981f36a45aa` 的 [PR 产品 #381](https://github.com/valuetodays/lanlink/actions/runs/51890336087) / [Desktop #95](https://github.com/valuetodays/lanlink/actions/runs/51890336079) 四 jobs success。实际 main `7e85eb748cb795109ac1c8a393842fbe3946c0f4` 独立 [Main 产品 #382](https://github.com/valuetodays/lanlink/actions/runs/51891089556) / [Desktop #96](https://github.com/valuetodays/lanlink/actions/runs/51891089587) 四 jobs success，实际日志：

| 平台 | Core | Daemon 常规 | Network 常规 | E2b2b Daemon 新增 | Desktop |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 145/145 | 37 passed / 0 failed / 3 ignored | 53 passed / 0 failed / 2 ignored | 5/5 | 46/46 |
| Ubuntu 22.04 | 146/146 | 46 passed / 0 failed / 3 ignored | 47 passed / 0 failed / 2 ignored | 5/5 | 46/46 |

Core/Desktop 零失败、零忽略；Ubuntu D2a/D2b exact PASS，Windows D2c 两 refusal PASS，私有拓扑正例 BLOCKED。E2b2b 独立门禁完成；P02 固定 #249 与实机遗留不变。

### E3 分批边界

- E3a1：Core 终态有界消费，Network 同一 owner 的已激活 session 提供有限 volatile batch，不启用实际 Daemon 入口。
- E3a2：Daemon 在同一 owner 成功 poll 后接入有限消费，明确消费失效/容量和隐私边界；不提前公开生产参数，不实施正式文本 IPC。
- E3b：撤销、异常终止清理与未消费终态的处理；E3c：授权隔离实际 binary 正负例、P02 回归、P03.04 交接。Windows 私有正例仍按 D2c 条件阻塞。

### E3a1 实施（本批）

- Core SendState::take_terminal(limit) 按稳定 MessageId 顺序取走最多 limit 个终态；不移动、删除 pending record，不返回正文/datagram，不重置本地序号与 wire packet watermark。limit=0 不改变任何状态；已匹配 ACK 只表示未认证的匹配 claim，不是送达或已读。
- Network DiscoverySession::take_text_batch() 只在尚存活且已激活的 session 内从原 TextInbox FIFO 与 SendState 各消费最多 32 项；无第二套队列、无 wire 行为、无隐式授权，不删除去重历史。None 表示 disabled/pending/terminated，Some 空批表示有效会话暂时无状态。调用者在成功 poll 后同步消费 volatile batch，不得跨撤销保留正文。关闭时的终态缓存与异常清理仍由 E3b 处理。
- 新增 Core 1 项与 Network 3 项常规测试（含合成 transport 和隔离 journal fixture，不执行实际 native text bind）。预计 Core Win146/Ubuntu147，Network Win56/Ubuntu50（各 2 ignored）；Daemon/Desktop 不变。未本地运行 cargo，实际以 PR/Main CI 日志为准；不启用新的 public Startup 参数、IPC、GUI、CLI。

## 34. P03.03E3a1 实证及 E3a2 Daemon 有界状态消费（2026-12-26）

[PR #131](https://github.com/valuetodays/lanlink/pull/131) head `5f49a287438ccfa22bbd6f8891def2bfde5cb916` [PR 产品 #383](https://github.com/valuetodays/lanlink/actions/runs/51894159503) / [Desktop #97](https://github.com/valuetodays/lanlink/actions/runs/51894159478) 四 jobs success。实际 main `aab83446e4ec6bb87d5eeb665c39290dbd7d1b74` 独立 [Main 产品 #384](https://github.com/valuetodays/lanlink/actions/runs/51896534796) / [Desktop #98](https://github.com/valuetodays/lanlink/actions/runs/51896534725) 四 jobs success。实际日志：

| 平台 | Core | Daemon 常规 | Network 常规 | E3a1 新增 | Desktop |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 146/146 | 37 passed / 0 failed / 3 ignored | 56 passed / 0 failed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 147/147 | 46 passed / 0 failed / 3 ignored | 50 passed / 0 failed / 2 ignored | 4/4 | 46/46 |

Core/Desktop 零失败、零忽略；Ubuntu D2a/D2b exact PASS，Windows D2c 两 refusal PASS，私有拓扑正例 BLOCKED。E3a1 独立门禁完成；P02 固定 #249 与实机遗留不变。

### E3a2 实施（本批）

- Daemon test-build 内部 CandidateSource 不再以单一 bool 表示消费已准备，改为显式持有 Option<DiagnosticConsumer>；native 构造要求消费对象作为参数，继续使用原 canonical Instance、journal 和已验证 scope/allowlist。真实 native bind 仅签名类型检查，本批不执行、不公开 Startup 开关。
- 成功 poll 且 peer table 存在才进入 readiness 门禁；等待期无消费者或未 ready 时不激活、不消费。仅首次 ready 且有消费对象时 activate；随后同一 owner 每成功 poll 同步调用一次 E3a1 take_text_batch（激活当轮也可取空批），不新增线程/队列/网络行为。
- 本批采用明确有损的内部诊断消费者：批次正文、精确身份、报文号、MessageId 随消费结束丢弃，只有固定大小的 received/completed/ack_matched 三个累计计数；无日志/持久聊天历史，也不是用户已读、送达证明或正式产品消费接口。ACK 匹配仅为未认证的 claim。每类最多 32 项、completed 只接受终态；全部计数 checked_add 后才统一更新；缺失 active batch、超限、非法状态或溢出一律 terminal abort，不重试、不降级、不跨撤销保留。正常 stop/abort 丢弃诊断消费对象。
- 既有测试保留/调整并新增 Daemon 4 项：真实 Core TextInbox 合成消息的单批消费及激活顺序；active batch missing 终止；两类超限/非终态/计数溢出拒绝无部分提交；active poll 失败后不再消费。预计 Daemon Win41/Ubuntu50 passed，各 3 ignored；Core/Network/Desktop 不变。未本地运行 cargo，以 PR/Main CI 为准。
- 后续 E3b 单独实现异常与撤销清理、未消费终态处理；E3c 授权隔离实际 binary 门禁。P03.04 正式文本 IPC、GUI、CLI 及用户消息交付不提前。P02 未完成、Windows private 正例未验收。

## 35. P03.03E3a2 实证及 E3b1 Network 关闭终态处理（2026-12-26）

[PR #132](https://github.com/valuetodays/lanlink/pull/132) head `0367e00d61a7b6a888d3eca376e80e60d3b29bd2` [PR 产品 #385](https://github.com/valuetodays/lanlink/actions/runs/51897362921) / [Desktop #99](https://github.com/valuetodays/lanlink/actions/runs/51897362895) 四 jobs success。实际 main `96341a176af36558efe52b697cb75a76f065fd99` 独立 [Main 产品 #386](https://github.com/valuetodays/lanlink/actions/runs/51897884896) / [Desktop #100](https://github.com/valuetodays/lanlink/actions/runs/51897884895) 四 jobs success。实际日志：

| 平台 | Core | Daemon 常规 | Network 常规 | E3a2 Daemon 新增 | Desktop |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 146/146 | 41 passed / 0 failed / 3 ignored | 56 passed / 0 failed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 147/147 | 50 passed / 0 failed / 3 ignored | 50 passed / 0 failed / 2 ignored | 4/4 | 46/46 |

Core/Desktop 零失败、零忽略；Ubuntu D2a/D2b exact PASS，Windows D2c 两 refusal PASS，私有拓扑正例 BLOCKED。E3a2 独立门禁完成；P02 固定 #249 与实机遗留不变。

### E3b 分批边界

- E3b1：Network 原关闭缓存的有界消费、已关闭和活跃状态隔离、peer 撤销与关闭回归。
- E3b2：Daemon owner 正常停止、授权撤销与异常退出的关闭终态消费和资源清理，保持错误传播、无降级、无正式 IPC；E3c 再执行实际 binary 授权隔离门禁。

### E3b1 实施（本批）

- DiscoverySession::take_closed_text_results() 仅在先前已激活且 session 实际终止（scheduler None）时允许消费闭合的原 closed_results；每次最多 MAX_TEXT_CONSUME_BATCH（32）项、稳定 MessageId 顺序、一次性从原缓存移除。None 表示 live 或从未激活，Some(empty) 表示已关闭且结果耗尽。仅返回 MessageId 与终态，不包含收件、正文、peer identity 或 wire number，不发包、不回收报文编号、不复活会话。
- 复用 SendState::close 原终态映射：Queued -> CancelledUnsent，Submitting/WaitingForAck -> OutcomeUnknown，既有终态原样保留，已由活跃 batch 消费的结果不重复出现。原缓存最多为既有发送记录容量；重复 stop/abort 不追加已释放结果。终止同时清空 inbox、grant、retry_cursor、retry_first 和 last_poll，保持持久编号 owner close，未消费终态仍仅为 process-local 元数据。关闭后活跃 batch 永不可用。
- 单 peer/scope 文本授权撤销仍按原 Network 语义清除对应 inbox 和 grant、终结对应待发记录但不擅自改变 discovery session lifecycle；存活时只经 E3a1 活跃 batch 消费终态，不允许关闭缓存接口。Daemon 全部撤销处理及进程收尾留 E3b2。ACK 匹配不代表已读或可靠交付。
- 新增 Network 5 项常规测试：从未激活/活跃/关闭区分；正常 stop 保留未消费终态且清除正文和 retry 状态；33 项分批及重复 abort/失败 poll 无重放；poll 与 EXIT 失败保留终态并禁止再次发送；存活 session peer 撤销的活跃消费与关闭缓存隔离。合成 transport/journal fixture，未本地运行 cargo。预计 Network Win61/Ubuntu55（各2 ignored），Core/Daemon/Desktop 不变；精确测试结果以 PR/Main CI 为准。不开放生产文本候选启动/IPC/GUI/CLI；Windows private 正例仍 blocked。

## 36. P03.03E3b1 实证及 E3b2 Daemon 撤销与关闭清理（2026-12-26）

[PR #133](https://github.com/valuetodays/lanlink/pull/133) head `1cedca1800482f38d1efa203cfdf15ce117a5a69` [PR 产品 #387](https://github.com/valuetodays/lanlink/actions/runs/51899544285) / [Desktop #101](https://github.com/valuetodays/lanlink/actions/runs/51899544262) success。实际 main `df5eb6f1091bb791df6d3e8169e338e76ad32fad` 独立 [Main 产品 #388](https://github.com/valuetodays/lanlink/actions/runs/51901937443) / [Desktop #102](https://github.com/valuetodays/lanlink/actions/runs/51901937433) 四 jobs success。实际 Main 日志：

| 平台 | Core | Daemon 常规 | Network 常规 | E3b1 Network 新增 | Desktop |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 146/146 | 41 passed / 0 failed / 3 ignored | 61 passed / 0 failed / 2 ignored | 5/5 | 46/46 |
| Ubuntu 22.04 | 147/147 | 50 passed / 0 failed / 3 ignored | 55 passed / 0 failed / 2 ignored | 5/5 | 46/46 |

Core/Desktop 零失败、零忽略；Ubuntu D2a/D2b PASS，Windows D2c refusal PASS，私有拓扑正例 BLOCKED。E3b1 独立门禁完成；P02 固定 #249 与实机遗留不变。

### E3b2 实施（本批）

- Network 增加只读当前显式 grant 数量，None 表示未激活或关闭、Some(0) 表示活跃 session 已无授权；不发包、不查询外部状态、不授予权限。Daemon 在成功 poll 后取 live batch 前检查，部分撤销仍按 Network 清理剩余授权状态，全部撤销或缺失 grant count 立即 terminal abort，不重新 activate，不隐式降级。
- CandidateSource 正常 stop 或异常 abort 先永久关闭源（包括 persistent number owner），随后仅在此前 active 时消费原 E3b1 closed_results，不再读取活跃 inbox。每批最多 32 项、总数最多 MAX_SEND_RECORDS（1024）、最多 33 次调用（含空 sentinel），拒绝非终态、超限、缺失序列或计数溢出。沿用有损 DiagnosticConsumer，关闭后丢弃计数，不保留正文、身份、报文号或用户消息历史。未激活者无关闭缓存读取。
- 正常 stop 保留源错误，即使 EXIT 失败也尝试清理；若源停止成功则传播关闭消费错误。abort/Drop 为无返回值路径，保留原 poll/publication 错误，次级诊断消费失败不复活或重试；有界未消费元数据随 owner 析构丢弃。原 Instance 所有权释放顺序不变，不添加新的线程、端口或 journal 写入路径。
- 扩展 Network 既有测试检查 grant count；新增 Daemon 4 项：多批 stop 一次性耗尽、stop 错误仍清理、部分/全部撤销、非法/不受限结果拒绝；既有等待/异常 poll 测试补充关闭读取顺序与次数断言。预计 Daemon Win45/Ubuntu54（各3 ignored），其他数量不变。未本地执行 cargo，以实际 PR/Main CI 为准；仍仅 test-build 内部候选，不公开 Startup。E3c 实际 binary 授权隔离验证以及 P03.04 正式文本 IPC/GUI/CLI 均未提前。

## 37. P03.03E3b2 实证及 E3c1 普通 Daemon 进程拒绝门禁（2026-12-26）

[PR #134](https://github.com/valuetodays/lanlink/pull/134) 首轮 [产品 #389](https://github.com/valuetodays/lanlink/actions/runs/51907446858) 双平台 rustfmt 失败，按实际日志修正 text_candidate.rs 单处换行；最终 head `355560d9d05c852c789b155c7ace77c6f7323b68` 的 [PR 产品 #390](https://github.com/valuetodays/lanlink/actions/runs/51908414743) / [Desktop #104](https://github.com/valuetodays/lanlink/actions/runs/51908414729) 四 jobs success。实际 main `00b06ef3b9dcbbd7dbd5653b2fc3167b6547940f` 独立 [Main 产品 #391](https://github.com/valuetodays/lanlink/actions/runs/51908866863) / [Desktop #105](https://github.com/valuetodays/lanlink/actions/runs/51908866875) 四 jobs success，实际日志：

| 平台 | Core | Daemon 常规 | Network 常规 | E3b2 Daemon 新增 | Desktop |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 146/146 | 45 passed / 0 failed / 3 ignored | 61 passed / 0 failed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 147/147 | 54 passed / 0 failed / 3 ignored | 55 passed / 0 failed / 2 ignored | 4/4 | 46/46 |

Core/Desktop 零失败、零忽略；Ubuntu D2a/D2b exact PASS，Windows D2c 两 refusal PASS，私有拓扑正例 BLOCKED。E3b2 独立门禁完成；P02 固定 #249 与实机遗留不变。

### E3c 分批边界

- E3c1：普通实际 Daemon binary 参数拒绝门禁，确认内部 E2b/E3 candidate 未被意外接入正式入口；先建立无网络的负例基线。
- E3c2：依托授权隔离拓扑与已完成的内部 candidate owner 准备并验证专用实验进程，核对原生 bind、pending/active、撤销、退出、journal 和资源恢复；不得让普通 binary 或默认 CI 产物因 all-features 构建意外开启文本入口。进一步按实际隔离拓扑分批；Windows 正例仍 blocked。取得可追溯实证后另行收尾 E3，并交接 P03.04。不得用无网络负例替代真实正例。

### E3c1 实施（本批）

- 新增 Daemon integration test `apps/daemon/tests/text_candidate_refusal.rs`，直接启动 Cargo 提供的实际普通 binary（CARGO_BIN_EXE_lanlink-daemon），而非调用内部 parser 或伪造进程。正常 workspace all-targets/all-features CI 已包含该测试，不改 CI 门禁和产品代码。
- 四项测试：完整单/多 peer 候选仍拒绝；缺失确认、截断或后台候选拒绝；旧 discovery 或维护模式混用拒绝；help 不公布候选参数。使用合成 TEST-NET-1 地址和显式假名，仅传递参数，不允许实际网络访问。每个子进程固定 5 秒截止，Guard 在异常时 kill/wait，正常断言退出码 2、stdout 空（无 READY）、固定 stderr，help 正常退出；独立临时目录断言未启动文件日志。以上与原 main 参数 dispatch 的控制流合证，不把日志未创建单独当作网络隔离证据。
- 新增独立 integration target 4 项，Daemon 常规 unit 数量不变，Core/Network/Desktop 不变。未本地运行 cargo，以实际 PR/Main CI 日志为准。本批未执行真实 native text bind/activate，不宣布 E3c 整体完成；P03.04 IPC/GUI/CLI 未提前。

## 38. P03.03E3c1 实证及 E3c2a Linux 隔离候选进程正常路径（2026-12-26）

[PR #135](https://github.com/valuetodays/lanlink/pull/135) head `da7594c0434adc0e70efc11990f8b09da0ce0bf6` 的 [PR 产品 #392](https://github.com/valuetodays/lanlink/actions/runs/51909982422) / [Desktop #106](https://github.com/valuetodays/lanlink/actions/runs/51909982366) 四 jobs success。实际 main `4ebbcaf31fc3ac76d86a40b2f97f9e58abcca8a0` 独立 [Main 产品 #393](https://github.com/valuetodays/lanlink/actions/runs/51911096288) / [Desktop #107](https://github.com/valuetodays/lanlink/actions/runs/51911096304) 四 jobs success。实际独立 Main 日志：

| 平台 | Core | Daemon 常规 unit | Network 常规 | E3c1 独立实际进程 integration | Desktop |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 146/146 | 45 passed / 0 failed / 3 ignored | 61 passed / 0 failed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 147/147 | 54 passed / 0 failed / 3 ignored | 55 passed / 0 failed / 2 ignored | 4/4 | 46/46 |

Core/Desktop 零失败、零忽略；Ubuntu D2a/D2b exact PASS，Windows D2c 两 refusal PASS，私有拓扑正例 BLOCKED。E3c1 独立门禁完成；P02 固定 #249 与实机遗留不变。

### E3c2a（本批）

- Linux 跨进程正例：独立 test-build Daemon exact ignored 入口，与既有 native 准备函数共用实际 binder（不是 mock transport），使用同一真实 Instance、verified persistent journal 和 CandidateSource/DiscoveryOwner/run_candidate_until，原普通 binary 不编译该入口。采用独立 tmpfs 内显式初建的 fixture journal 和实验 Instance namespace，**不是**实际账户 canonical journal 路径或 v1 IPC endpoint 的验收；候选恢复函数不自动 provision。
- 复用 P02/D2 隔离 controller，unshare user/net/mount 且 private propagation，空网络、无 IPv4 default route、独立 /tmp tmpfs、严格三个合成 IPv4 地址及不同网卡，Rust 再独立检查 namespace/私有挂载/地址。普通 Linux CI 先故意在无 opt-in 的进程执行 exact ignored test 并要求拒绝（exit 101、固定 marker、0 passed / 1 failed）；随后必须实际执行隔离正例，不将拒绝当作正例成功。
- 独立 peer 对端验证实际 wire：持久编号 ENTRY=1，pending SENDMSG 无 ACK，显式 peer ENTRY 后 ANSENTRY=2，重复使用原消息编号验证活跃授权后 ACK=3；另一隔离链路发送 discovery/text，保持 quiet。SIGTERM 经原 signal/STOP/owner 停止路径，要求 EXIT=4、进程成功退出、实际 UDP 端口和 Instance 可再占有、journal 重开从下一预留段分配。只有运行时 marker 与 exact 1 passed / 0 failed / 0 ignored、peer 验证及排除链路 quiet 一并满足才通过；不公布实际私有数据，不添加正式 IPC/GUI/CLI 功能。
- CI 新增 Linux 2 分钟专门 step，普通 Linux Daemon 单测仍预计 54 passed，ignored 由 3 增至 4（该新增用例在独立 step 执行）；Windows、Core、Network、Desktop、E3c1 常规数量不变。未本地执行 cargo 或隔离网络，实际以 PR/Main CI 为准。
- 后续 E3c2b 单独验证实际进程全部撤销/异常终止、journal 恢复；canonical account 路径及真实 Windows 私有正例保留独立验收，不将 Linux test fixture 结果推广到物理 LAN 或正式入口。E3 未整体完成，P03.04 不提前。

## 39. E3c2a 独立 Main 门禁失败与实验同步修正（2026-12-26）

[PR #136](https://github.com/valuetodays/lanlink/pull/136) head `485f74db0b8af95ea64005fbea6d546e862622a1` 的 [PR 产品 #394](https://github.com/valuetodays/lanlink/actions/runs/51912053912) / [Desktop #108](https://github.com/valuetodays/lanlink/actions/runs/51912053944) 四 jobs success，Ubuntu 实际隔离进程 pending 拒绝、active ACK、EXIT、排除链路 quiet 与 owner 恢复均 PASS。合并 main `01b64624da807779f0824b6815901a2d622379ea` 后，[Main 产品 #395](https://github.com/valuetodays/lanlink/actions/runs/51912482463) Windows success、Ubuntu **failure**，[Desktop #109](https://github.com/valuetodays/lanlink/actions/runs/51912482474) 双平台 success。Ubuntu D2a/D2b 与 E3c2a 无 opt-in 拒绝 PASS；E3c2a 隔离正例收到 ENTRY 与 ANSENTRY、pending 无 ACK，但发送允许文本后等待 ACK 超时，未通过正常停止与恢复的完整门禁。不可据 PR 的成功覆盖独立 Main 的失败。

代码检查定位同步缺口：ANSENTRY 在 network poll 内发送，CandidateSource 必须等该 poll 返回并完成显式 readiness、activate、有效 grant 检查和消费之后才可进入稳定 active。实验 peer 以 ANSENTRY 当作 active 屏障，存在同一次 poll 内新文本仍按 pending 处理的竞态可能；此为基于代码及日志的解释，须由后续门禁验证。

修正仅限 test-build 路径和隔离 controller：候选显式配置一次性 active 回调，在成功激活、有效 grant 与消费后输出并 flush 固定 `E3C2A_ACTIVE`；普通 native 准备函数无回调，普通产品 binary 不引入此入口。现有单测扩展验证 pending 无通知、active 仅一次。peer 将 discovery 与 text 两步分离，在有界等待收到实际进程 marker 后仅发送一次原编号文本，保留原 ACK 截止时间、准确 wire 编号、拒绝/隔离/退出/恢复断言，不重试、不 sleep 掩盖、不放宽授权或忽略失败。无新正式产品功能，未本地执行 cargo 或隔离网络；等待修正 PR 双平台及独立 Main 全部门禁通过才推进 E3c2b。

## 40. E3c2a 修复实证及 E3c2b1 全部授权撤销的实际进程验证（2026-12-26）

[PR #137](https://github.com/valuetodays/lanlink/pull/137) head `543003a54d576abee9a661c097fa50bd6baa8fab` 的 [PR 产品 #396](https://github.com/valuetodays/lanlink/actions/runs/51913045420) / [Desktop #110](https://github.com/valuetodays/lanlink/actions/runs/51913045379) 四 jobs success。实际 main `57b8d3f6d04df2c781a7f50cc716cee59a017232` 独立 [Main 产品 #397](https://github.com/valuetodays/lanlink/actions/runs/51913880334) / [Desktop #111](https://github.com/valuetodays/lanlink/actions/runs/51913880340) 四 jobs success。两轮实际日志均含 E3C2A_ACTIVE、真实正常停止和 owner 恢复 PASS、pending refusal / active ACK / EXIT / excluded link quiet PASS；无 opt-in 拒绝门禁 PASS。独立 Main 实际数量：

| 平台 | Core | Daemon 常规 unit | Network 常规 | E3c1 实际进程 integration | Desktop |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 146/146 | 45 passed / 0 failed / 3 ignored | 61 passed / 0 failed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 147/147 | 54 passed / 0 failed / 4 ignored | 55 passed / 0 failed / 2 ignored | 4/4 | 46/46 |

Core/Desktop 零失败、零忽略；Ubuntu D2a/D2b exact PASS，Windows D2c 两 refusal PASS，私有拓扑正例 BLOCKED。E3c2a 自动化研发门禁完成，§39 失败史保留；不将 test-build 隔离验证当作普通账户或真实物理 LAN 验收。P02 固定 #249 与实机遗留不变。

### E3c2b 分批

- E3c2b1（本批）：真实激活 peer 的 EXIT 导致全部授权撤销，candidate terminal，不自动重新授权、不回退 discovery-only，验证实际进程自行返回、无正常退出报文、原生端口/Instance/journal 释放和恢复。
- E3c2b2：实际候选进程强制终止后，跨进程重新占用真实资源与继续持久编号的验证。不得将 E3b2 内部 owner 单测或 E3c2b1 同进程恢复等同于该跨进程实证。
- 后续 E3 收尾依实际门禁及遗留验收边界决定。P03.04 IPC/GUI/CLI 与普通 binary 正式文本入口均不提前。

### E3c2b1 实施（本批）

- 在既有严格 private user/net/mount namespace、tmpfs 与 native topology 门禁之后，同一 exact ignored test-build 入口要求明确 `LANLINK_E3C_SCENARIO=normal|revoke`。controller 分别启动两个实际进程，各自显式初始化新 fixture journal（非 canonical account），不共用编号、peer 状态或 Instance。无 opt-in 拒绝依旧先于任何 provision/bind。
- 两种场景都保留 pending 无 ACK、ANSENTRY、显式 activation marker、单次文本 ACK、排除网卡静默断言。normal 保留 SIGTERM + EXIT；revoke 不发送外部 STOP 或 signal，允许 peer 发送匹配身份与 endpoint 的实际 EXIT，要求 `run_private_fixture` 返回 terminal “text candidate revoked” 且 STOP flag 仍 false。进程内正常释放后重新 bind UDP 2425、获得同一 Instance、从下一 reservation 分配编号，才输出独立 E3c2b1 marker。终态错误是既有 owner 的通用撤销错误；本批通过 wire 刺激、active 前置条件及终态合证，不单独依据其错误字符串区分所有内部失败原因。
- controller 必须观测实际子进程自行结束、exact 1 pass、专属恢复 marker，允许链路无多余报文；再发送 ENTRY 与文本，仍需 quiet，排除链路同样 quiet。无重试、不扩大 ACK 时间、不改变授权/生产入口。正常和撤销两个 exact run 均必须通过现有 CI 专项，常规统计不变。本批未本地执行 cargo 或网络，实际以 PR/Main 日志为准。

## 41. E3c2b1 独立 Main 实证及 E3c2b2 实际强制终止/跨进程恢复（2026-12-26）

[PR #138](https://github.com/valuetodays/lanlink/pull/138) head `fe38b69526cbe6599c96711f2d4f70190f94a73c` 的 [PR 产品 #398](https://github.com/valuetodays/lanlink/actions/runs/51914539156) / [Desktop #112](https://github.com/valuetodays/lanlink/actions/runs/51914539146) 四 jobs success。实际 main `58eb22e2733c980b5767413329b9f9f267555bb2` 独立 [Main 产品 #399](https://github.com/valuetodays/lanlink/actions/runs/51917023516) / [Desktop #113](https://github.com/valuetodays/lanlink/actions/runs/51917023505) 四 jobs success。两轮 Ubuntu 实际日志均含 E3c2a normal PASS、E3c2b1 candidate revoked and owners recovered PASS、active peer EXIT / terminal revocation / no fallback PASS；实际 Main：

| 平台 | Core | Daemon 常规 unit | Network 常规 | E3c1 实际进程 integration | Desktop |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 146/146 | 45 passed / 0 failed / 3 ignored | 61 passed / 0 failed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 147/147 | 54 passed / 0 failed / 4 ignored | 55 passed / 0 failed / 2 ignored | 4/4 | 46/46 |

Core/Desktop 零失败、零忽略；Ubuntu D2a/D2b exact PASS；Windows D2c 两 refusal PASS、私有拓扑正例 BLOCKED。E3c2b1 自动化研发门禁完成，不替代异终止跨进程、canonical account 或真实 Windows/LAN 验收。

### E3c2b2（本批）

- 复用 E3c2a/b1 的严格私有 user/net/mount namespace、private propagation、tmpfs、无默认路由和精确合成拓扑。普通 binary 不变；新增场景仅在现有 exact ignored test-build 入口通过隔离检查后生效。原 normal/revoke 两个独立场景及无 opt-in 拒绝仍为必需。
- `crash` 场景显式新建固定私有 fixture namespace `packet-e3c-crash` 和独立 tmpfs journal；`recover` 场景使用同一个 Instance namespace 及路径，先验证既存 journal，绝不调用 provision。原普通账户 canonical journal 与 IPC endpoint 不接触；固定路径只在 private tmpfs 内有效。
- 实际 peer 首轮验证 ENTRY=1、pending 无 ACK、ANSENTRY=2、同步 active 后 ACK=3、排除链路 quiet。确认 child 仍活跃后只对该子进程发 SIGKILL；要求精确负退出码、无正常测试通过，且 journal 设备/inode/大小未在终止时变化，双链路 quiet，无正常 EXIT。该预期信号终止单独判定，不冒充成功退出。
- 启动全新 recover candidate，无重试地真正取得同一 Instance、journal、UDP 2425；peer 检查下一预留区间（现行 RESERVATION_SIZE=4096）的独立实际 wire 编号 ENTRY=4097、ANSENTRY=4098、ACK=4099、EXIT=4100。复用相同远端身份/消息编号，在新发现前仍无 ACK，必须重新发现并等待显式 active marker。新进程 active 后核对原 journal 的设备/inode 不变且文件追加增长，非重建；走 SIGTERM 正常结束，进程内部验证真实 UDP/Instance 可再占有且下一编号为 8193，exact 1 pass 及专用恢复 marker 同时满足，双链路无额外报文。固定 wire 断言是当前预留区间的独立回归证据，若未来批准调整区间须同步更新该实验。
- 不改产品运行时、授权规则、协议、默认行为及 workflow 超时；保留原 ACK 截止、不重试。常规统计不变；现有 Linux 专项中四次实际进程启动（其中一次预期 SIGKILL，不计四次成功退出）。这是 tmpfs 上进程终止实验，不代表断电持久性、实际磁盘崩溃恢复或 Windows 私有正例。未本地运行 cargo/网络，实际以 PR/Main 为准。E3 收尾和 P03.04 正式 IPC/GUI/CLI 不提前；P02 固定 #249 及全部实机遗留不变。

## 42. P03.03E3c2b2 实际 CI 实证、E3 自动化阶段收尾及 P03.04 交接（2026-12-26）

[PR #139](https://github.com/valuetodays/lanlink/pull/139) head `1c3db0dc60e3e84f9f7333dfda9a5086c722fa58`，[PR 产品 #400](https://github.com/valuetodays/lanlink/actions/runs/51917612034) / [Desktop #114](https://github.com/valuetodays/lanlink/actions/runs/51917612037) 四 jobs success。实际 main `1bf6c76a8ef8781b26226e3152829ef5f006a78b` 独立 [Main 产品 #401](https://github.com/valuetodays/lanlink/actions/runs/51920418583) / [Desktop #115](https://github.com/valuetodays/lanlink/actions/runs/51920418587) 四 jobs success。实际独立 Main：

| 平台 | Core | Daemon 常规 unit | Network 常规 | E3c1 真实普通进程 integration | Desktop |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 146/146 | 45 passed / 0 failed / 3 ignored | 61 passed / 0 failed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 147/147 | 54 passed / 0 failed / 4 ignored | 55 passed / 0 failed / 2 ignored | 4/4 | 46/46 |

Core/Desktop 零失败、零忽略。两轮 Ubuntu 实际 D2a/D2b marker PASS；E3c2a 无 opt-in 拒绝、正常路径 PASS，E3c2b1 撤销路径 PASS，E3c2b2 三条实际 marker（active candidate killed, original journal retained；recovered candidate stopped and owners recovered；fresh authorization, native wire 4097-4100 and journal reuse）均 PASS。预期 SIGKILL 是单独核验的信号终止而非成功退出；独立恢复进程 exact pass。Windows D2c 两 refusal PASS，私有正例 BLOCKED。不抹去 §39 Main #395 的失败记录；同步修正后已有 §40–42 独立 Main 通过实证。

### 42.1 已完成与保留边界

| 范围 | 自动化实证 | 尚未验收 |
| --- | --- | --- |
| P03.03B/C | 共享持久编号、精确 scope/peer、原生适配，见 §14–21 | 底层存储不兑现持久化、回滚/跨设备复制、旧身份迁移未获证明 |
| P03.03D | 同一 session、有限队列/ACK/重试/撤销；Linux D2a/D2b 独立 native 正例，Windows D2c refusal | Windows 私有拓扑正例、物理 LAN、飞秋目标版本 |
| E1/E2 | 持久 native bind、显式候选/一次性 activate、owner 生命周期、等待期限，见 §28–33 | 正式 binary 未启用文本；canonical 账户路径真实文本会话未验证 |
| E3 | 有界状态消费和关闭结果，普通实际 binary 拒绝门禁，Linux 实际隔离正常/撤销/强退/跨进程恢复，见 §34–42 | 现有 DiagnosticConsumer 只保留计数，不是产品交付；正式文本 IPC/GUI/CLI、真实账户路径、Windows 正例及真实 LAN 均未验证 |

P03.03 已实施的自动化研发与 E3 交接范围关闭，不把有意 blocked 正例记为通过、不宣布完整 P03 或产品文本、安全通信已验收。按既有决策允许 P03.04 独立非物理 LAN 研发。P02 仍使用固定 #249（run 51605936870、commit e1ccdec2707f083abcad0da9c7c93197f1a58e8f）；P02.07B3 强退/失联、普通账户、真实断链、飞秋兼容等独立遗留不变。

### 42.2 P03.04 纵向交接计划（以下待实施）

实际代码边界：`crates/lanlink-core/src/ipc.rs` 为严格 v1 lifecycle JSON/framing，`ipc/users_snapshot.rs` 使用 scope/IPv4/port/name_hex/host_hex 表达完整 PeerKey；`subscriptions.rs` Hub 仅既有 fixture/peer fan-out（31 subscriptions、每队列 64 events/1 MiB）；`DiscoverySession` 提供 pending readiness、activation、live/closed 有界 batch，但尚无正式公开发送队列入口；`apps/daemon/src/main.rs` 中 text_candidate 为 cfg(test)，`DiagnosticConsumer` 丢弃正文及终态详情。不能直接公开 test-only fixture 或由诊断计数构造聊天界面。

| 批次 | 实施范围 | 必须满足的门禁 |
| --- | --- | --- |
| P03.04A1 | Core 共享 typed IPC 文本契约设计及 codec（第一代码批），明确禁用/授权状态、发送请求/受理结果、接收及发送状态事件；不 dispatch | 严格对象、版本/请求关联、完整目标身份、正文与帧长度/非法输入、状态与 ID、旧方法兼容和双平台单测 |
| P03.04A2 | 文本专用显式订阅/查询及有界状态边界；准备 Core/IPC client 契约，不接实际网络 | 普通订阅不接收正文，慢读隔离/容量/连接失效/未授权拒绝，无无界记录或历史重放 |
| P03.04B1 | Network 同一 owner 的受控发送入口及 Daemon 正式消费/派发内部接线 | 全量精确 peer/epoch 重新校验，pending/closed 拒绝，有界 admit/queue、终态清理，不将诊断丢弃路径用作正式交付 |
| P03.04B2 | Daemon 本机 IPC dispatch、发送/接收/状态实际进程集成；先隔离验证，明确消费者才可 activation，继续保护普通启动 | 同用户权限、明确启用、正负例、慢读/断开/撤销、真实 native scope 与持久 owner；没有实际授权则无网络行为 |
| P03.04C1/C2 | GUI 真实选设备/输入/发送/接收/状态与 CLI 正式辅助入口；按最小纵向切片推进（GUI 优先） | 共用 typed IPC 与同一 daemon，窗口不阻塞、不伪造消息，CLI JSON/JSONL/退出码、不抢占 UDP |
| P03.04D | 产品显式前台候选接线与综合门禁评审；仅在授权、消费者、错误及权限路径均完成后开放受控入口 | 默认与旧 discovery-only 不变、不自动启用、不自动 provision/迁移、不绕过 D2c 实机正例限制；普通 binary 原拒绝测试仅按已批准精确入口语义演进 |
| P03.05 | 独立产品候选与真实跨系统验收工具（原 §3、§5） | 真实授权环境、Windows/Ubuntu、GUI/CLI 双向、目标飞秋，按版本取证 |

交接约束：延续 v1 严格 framing/typed payload、64 KiB IPC frame 与 8192-byte datagram 上限，禁止截断或兼容猜测。应用 MessageId 的 session/sequence 与线报文号、请求 ID 不混用；避免客户端数字精度丢失，A1 冻结可无损表示。只接受精确当前 PeerKey，显示名/历史 IP/快照本身不授权。请求受理不等于网络提交或收到 ACK，ACK 匹配不是认证/已读/送达保证；断线、超时、撤销或结果缺失不得由 UI/CLI 推断失败或成功、不得自动重发。现有普通订阅不可隐式升级成文本订阅；正式消费者要明确容量、失效/overflow、无消费者和连接终止的边界，不承诺无损聊天或跨进程历史；默认日志不写正文/真实身份/地址映射。A1 只冻结必要字段与验证，不提前实现 B/C/D，不在本文决定所有后续资源参数。平台差异隔离，继续复用 egui/eframe 及当前会话窗口，不进行视觉美化。

本批仅更新正式文档、README、能力矩阵、AGENTS；不变更代码、网络、CI 或实机候选。按照既有路径过滤核查文档 PR 与独立 Main 适用的 CI，Desktop 最新实际代码基线 #115 保留，不以文档-only 没触发 Desktop 冒充新一轮 Desktop 实证。下一批 A1 在文档门禁通过后开始。

## 43. P03.03 交接门禁及 P03.04A1a 状态/发送 IPC codec（2026-12-26）

文档收尾 [PR #140](https://github.com/valuetodays/lanlink/pull/140) head `e0141877123587fd921c15c86b6c4e687f237f19`，[PR 产品 #402](https://github.com/valuetodays/lanlink/actions/runs/51921084798) 双平台 success；合并实际 main `680aa61cb8aa01d17cb03e68ac91206c41112d4d`，[Main 产品 #403](https://github.com/valuetodays/lanlink/actions/runs/51921509524) 双平台 success。实际独立 Main 日志：Windows/Ubuntu Core 146/147、Daemon 常规 45/54（3/4 ignored）、Network 常规 61/55（各 2 ignored），E3c1 进程拒绝各 4/4，零常规失败；Ubuntu D2a/D2b exact PASS、E3c2a refusal/normal、E3c2b1 revoke、E3c2b2 crash/recover 全部实际 marker PASS；Windows D2c 两 refusal PASS、私有正例 BLOCKED。文档-only 无 Desktop 触发，保留 #115 实际代码基线。符合 §42 进入 P03.04 的条件，不视为真实 LAN 验收完成。

### P03.04A1 分批

A1a 本批仅 Core typed 状态查询、发送请求及响应；A1b 再处理接收、发送状态事件及关联，不提前改变订阅、owner、Daemon dispatch、CLI/GUI 或正式启动选项。A2/B/C/D 按 §42 继续。

- 共用 v1 envelope、64 KiB frame、严格 object 与现有错误码。请求 method 为 `text_status`（空 params）、`text_send`（必需 session、peer、encoding、body、request_ack）。完整 peer 沿用 scope/IPv4/port/name_hex/host_hex，额外要求非零 scope 及合法 UTF-8 无控制符身份；仅检查结构，发现/状态查询、codec 通过均不授权。
- 状态成功 result 为 state（disabled/pending/active/closed）和 session（仅 active 非零，否则必须显式 null）。发送成功 result 为 session/sequence，复用 MessageId；请求与响应受严格 request_id 关联，发送成功还须匹配请求 session。三个计数使用非零 canonical decimal u64 字符串，无前导零/符号/溢出，不允许 JSON number 或静默转换。成功受理仅意味着未来 owner 入队，非提交、ACK、认证、已读或送达；本批没有实际受理入口。
- 正文使用现有 ASCII/UTF-8、非空、控制字符及 8192 byte body 预检（LF/TAB 允许），完整 UDP envelope 含本机身份/header/终止符仍须由实际网络 codec 独立验证。禁止截断、隐式编码降级，正文请求类型不提供 Debug。复用 peer key wire codec 与文本正文校验，无行为重写。
- 九项合成单测覆盖全部状态、u64 上界、完整 peer、双 encoding/ACK 位、正文边界/非法内容、严格对象与重复字段、响应排他性和请求/session 匹配、旧方法隔离、版本及 frame 上限。未执行本地 cargo 或网络；PR 及独立 Main 的实际 Windows/Ubuntu 产品和 Desktop CI 结果后续取证，不预填通过数量。
- P02 固定 #249 与实机遗留不变，P03.03 Windows D2c 私有正例、真实文本账户与物理 LAN 仍未验收。默认文本关闭，无新增任何网络行为。

## 44. P03.04A1a 实际门禁及 P03.04A1b 文本事件 codec（2026-12-26）

[PR #141](https://github.com/valuetodays/lanlink/pull/141) 首轮产品 #404 Ubuntu rustfmt 长行拒绝，按日志修正，不改变门禁。最终 head `d90594ed5f4fa081bca1317bcd050487840603d9`，[PR 产品 #405](https://github.com/valuetodays/lanlink/actions/runs/51922309919) / [Desktop #117](https://github.com/valuetodays/lanlink/actions/runs/51922309909) 四 jobs success。实际 main `ed8f904c3458275896f9e382bb43c30a2b5fe821` 独立 [Main 产品 #406](https://github.com/valuetodays/lanlink/actions/runs/51923709295) / [Desktop #118](https://github.com/valuetodays/lanlink/actions/runs/51923709251) 四 jobs success。两轮实际日志：

| 平台 | Core | A1a（含于 Core） | Daemon 常规 unit | Network 常规 | E3c1 实际进程 integration | Desktop |
| --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 155/155 | 9/9 | 45 passed / 3 ignored | 61 passed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 156/156 | 9/9 | 54 passed / 4 ignored | 55 passed / 2 ignored | 4/4 | 46/46 |

常规零失败，Core/Desktop 零忽略。Ubuntu D2a/D2b exact PASS，E3c2a refusal/normal、E3c2b1 revoke、E3c2b2 crash/recover 实际 marker PASS；Windows D2c 两 refusal PASS、私有正例 BLOCKED。A1a 自动化研发门禁完成，不等于正式文本入口或产品验收。

### A1b 实施范围

- Core 新增 `ipc::text::events`，严格 v1 event envelope、明确 subscription_id、event_id、type、data。解码须匹配调用者期望的 subscription_id 和非零 epoch；严禁自动接纳另一 epoch。事件 ID 只做格式校验，排序、消息相关性、overflow、断线及订阅授权由后续有界消费实现，不宣称事件送达保证。
- `text.received` 包含 session、完整 PeerKey、远端 packet_number (u32 JSON integer，复用既有兼容 codec 的 0..=u32::MAX)、encoding、body、request_ack。远端编号不是本机 MessageId、全局唯一 ID 或永久去重键。接收方的 peer 即实际远端身份，重用 A1a 精确身份校验和文本 wire codec 校验完整 canonical datagram 的长度、ASCII/UTF-8 一致性、身份/正文字符；只在内存构建验证，绝不发送。不得记录私有正文或整条接收事件（无 Debug）。
- `text.send_status` 仅含 session、sequence、status；前两者沿用 A1a 无损非零 decimal u64 字符串、与受理结果按 MessageId 相关联。不包含远端 wire 编号或正文，不能由事件构造发送许可。保留现有九种 SendStatus 语义及固定 snake_case 值，无 delivered/read；ACK matched 仅为未经认证的匹配声明。定义可编码的现有状态，不承诺逐一推送每个中间状态；现 owner 仅能有界消费终态，后续 B1 按实际状态来源接入。
- 六项 Core 合成测试覆盖二类事件、全部状态及固定值、remote u32 边界、u64 无损、完整 peer、实际 datagram 长度边界、错误订阅/epoch、严格对象重复/未知字段、版本/帧及普通 fixture/peer codec 隔离。数据不进入既有订阅 Hub；不提前添加 text subscribe、历史重放、dispatch、owner、网络或 GUI/CLI。未在本地运行 cargo 或实际网络，待 PR 和 Main 双平台产品及 Desktop CI 实证。
- 下一步 A2 明确文本专用订阅与有界消费边界；B/C/D 仍遵守 §42。P02 固定 #249 与全部实机遗留不变，默认正式文本关闭、Windows D2c 私有正例及物理 LAN 仍待验收。

## 45. P03.04A1b 实际门禁及 P03.04A2a 显式文本订阅契约（2026-12-26）

[PR #142](https://github.com/valuetodays/lanlink/pull/142) 首轮产品 #407 Ubuntu rustfmt import 顺序和两处元组换行拒绝，按实际日志修正，不调整门禁。最终 head `7c00e81027f6b317a29a8449feb9101304cc6102`，[PR 产品 #408](https://github.com/valuetodays/lanlink/actions/runs/51924351975) / [Desktop #120](https://github.com/valuetodays/lanlink/actions/runs/51924351935) 四 jobs success。实际 main `1c744778413580e90cbca9f1e173c052d174db32` 独立 [Main 产品 #409](https://github.com/valuetodays/lanlink/actions/runs/51925179899) / [Desktop #121](https://github.com/valuetodays/lanlink/actions/runs/51925179963) 四 jobs success。两轮实际日志：

| 平台 | Core | A1b（含于 Core） | Daemon 常规 unit | Network 常规 | E3c1 实际进程 integration | Desktop |
| --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 161/161 | 6/6 | 45 passed / 3 ignored | 61 passed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 162/162 | 6/6 | 54 passed / 4 ignored | 55 passed / 2 ignored | 4/4 | 46/46 |

常规零失败，Core/Desktop 零忽略。Ubuntu D2a/D2b exact PASS，E3c2a refusal/normal、E3c2b1 revoke、E3c2b2 crash/recover 实际 marker PASS；Windows D2c 两 refusal PASS、私有正例 BLOCKED。A1a/A1b 累计 15 项 Core 单测通过，A1 的自动化研发范围完成，非正式产品文本或真实 LAN 验收。

### A2 分批原则

- A2a（本批）：Core 明确 `text_subscribe` typed request、epoch-bound ACK 与后续事件解码绑定。
- A2b（待实施）：在既有 Hub 中显式区分 ordinary 与 text，复用总计 31 subscriptions、每队列 64 events/1 MiB 限额，不能另外开无限或独立倍增容量。文本订阅须由已授权 owner 对非零当前 active epoch 显式批准；旧订阅 API 不接收正文、不隐式升级。明确 no-consumer、overflow、取消/撤销和 in-flight 连接关闭的边界，不承诺历史重放或无损聊天。
- A2c（待实施）：复用 IPC client 连接及 frame deadline，接入 typed 请求/ACK、专用事件消费、错误/EOF/超时/顺序约束；没有真实 dispatch 前，以受控合成端点检验，不提前接入实际网络、UI 或 CLI。实际 owner/Daemon 正式消费及派发留给 B。

### A2a 实施范围

- `text_subscribe` request 只有必需 session（非零 canonical decimal u64 字符串），纳入现有 `TextCommand`；仍用严格 v1 envelope，未注册旧的空 params `subscribe` 为 text。请求 codec 成功仅是结构合法，不产生订阅、权限或网络行为。
- 成功 ACK result 必须有 subscription_id 与 session；由 `TextSubscription` 保存经过校验的 ID、非零 epoch，响应解码对应精确 request_id 和请求 epoch。失败沿用现有明确错误码，不包含成功 result。普通订阅成功回执缺 session，不能供文本 decoder 接受，反向也拒绝；同一标准失败码不用于隐式升级。
- `TextSubscription::decode_event` 以自身 ID/epoch 解码 A1b text event，拒绝不匹配、旧的 fixture/peer 类型，不接受自动换 epoch、不管理顺序或跨连接状态。本批不改现有 Hub、Daemon/客户端连接、默认行为；后续 A2b/A2c 才验证有界队列、关联顺序、连接失效及权限。
- 新增六项测试覆盖显式 request 与无损 u64 上界、非法 params/版本、ACK 关联及普通订阅隔离、明确失败、严格 ACK/构造器边界、事件与订阅绑定隔离。未运行本地 Cargo 或网络，待实际 PR/Main 双平台产品和 Desktop CI 取证。
- P02 固定 #249、P02.07B3/普通账户/真实断链/飞秋和 Windows D2c 正例遗留均不变。正式文本默认关闭，不宣布 P02/P03 完成。

## 46. P03.04A2a 实际门禁及 P03.04A2b 共用容量与文本专用队列（2026-12-26）

[PR #143](https://github.com/valuetodays/lanlink/pull/143) 首轮产品 #410 Ubuntu rustfmt 一处测试元组换行拒绝，按实证修正，不调整门禁。最终 head `140228c8d35d34a4fc5a2a43d7e21346882d9233`，[PR 产品 #411](https://github.com/valuetodays/lanlink/actions/runs/51925840092) / [Desktop #123](https://github.com/valuetodays/lanlink/actions/runs/51925840103) 四 jobs success，实际 main `15086bb085f3f27d197a424ffa7805d577ecf1ad` 独立 [Main 产品 #412](https://github.com/valuetodays/lanlink/actions/runs/51926961303) / [Desktop #124](https://github.com/valuetodays/lanlink/actions/runs/51926961312) 四 jobs success。两轮实际日志：

| 平台 | Core | A2a（含于 Core） | Daemon 常规 unit | Network 常规 | E3c1 实际进程 integration | Desktop |
| --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 167/167 | 6/6 | 45 passed / 3 ignored | 61 passed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 168/168 | 6/6 | 54 passed / 4 ignored | 55 passed / 2 ignored | 4/4 | 46/46 |

常规零失败，Core/Desktop 零忽略。Ubuntu D2a/D2b exact PASS、E3c2a refusal/normal、E3c2b1 revoke、E3c2b2 crash/recover 实际 marker PASS；Windows D2c 两 refusal PASS、私有正例 BLOCKED。A2a 自动化研发门禁完成。

### A2b 实施范围

- 只扩展现有单 owner Core Hub，普通与文本共用总 31 subscriptions、每队列 64 events / 1 MiB（含四字节 framing）限额。普通 fixture/peer 只发 ordinary；文本只发当前 epoch 的 text，明确独立 TextSubscriptionId，旧 pop/unsubscribe/is_subscribed 不读取或处理文本 token。共用 daemon-local 单调 subscription/event ID；类型过滤使单连接事件编号允许有间隔，但不乱序或重放；ID 耗尽沿用 ResourceLimit，不复用旧值。
- `subscribe_text` 只接受显式非零请求 epoch 与独立 owner 传入的当前 Active epoch 完全匹配；如果仍存旧 epoch text queues 则拒绝新订阅，须先撤销。owner 仍必须独立检查 IPC 权限、明确消费者的真实连接和实际网络授权，不能用客户端声称的 session 代替 owner 状态。本批不提供实际授权入口。
- `publish_text` 在当前 active epoch 与事件匹配、至少一个未 overflow 的文本订阅存在时才尝试 fan-out；无消费者/不匹配明确 AccessDenied，不分配 event ID，不静默消费为成功。有目标时先验证/编码所有目标的有界帧，再更新状态；非法输入不部分写入或递增 event ID。返回 event_id、实际入队数和本次新 overflow 数；全体溢出时 queued=0 可见，后续无消费者明确拒绝。慢读队列终态 overflow 清除 backlog、需要显式退出/重新订阅，其他连接不受影响。入队数不是 IPC 实际送达、远端 ACK 或历史持久化。
- `pop_text` 每次重新核对 owner 当前 active epoch 和所属 token，失效后拒绝读取已排队正文。普通/文本取消独立；owner 可撤销全部 text queues（清正文、释放容量、保留 ordinary 和全局 ID），全局失效仍清全部。owner 未来必须关闭对应真实连接和撤销在途帧；Hub 不能撤回已交付的数据。epoch 关闭后终态不保证通知，用户界面不得推断成失败或成功。live 检查不是预留帧容量，B1 必须将接收 admission、授权、队列容量与真实消费者绑定，在 ACK 前校验，不承认已知无法交付的消息。
- 七项 Core 合成单测覆盖显式 active/拒绝无消费者、共享容量、普通/文本 FIFO 全局 ID 与无历史、非法输入原子性、慢读隔离和终态、精确 framing 字节及最后消费者溢出可见、撤销清理和新 epoch 必须重新订阅。旧 Hub 回归不删不降级；无新运行时入口或真实 IPC/网络行为。未在本地运行 Cargo 或网络，待 PR/Main 双平台产品及 Desktop CI 实证。
- 下一步 A2c IPC client 有界消费（合成端点）；B/C/D 仍遵守 §42/45。P02 固定 #249 与实机遗留、Windows D2c 正例、正式真实文本仍未验收，默认关闭。

## 47. P03.04A2b 实际门禁及 P03.04A2c1 单次 typed IPC client（2026-12-26）

[PR #144](https://github.com/valuetodays/lanlink/pull/144) 最终 head `20111a2a547a5c96766fd1e045b9e7a72791cf67`，[PR 产品 #414](https://github.com/valuetodays/lanlink/actions/runs/51927604045) / [Desktop #126](https://github.com/valuetodays/lanlink/actions/runs/51927604088) 四 jobs success，实际 main `0858e11b725a4cb3d7ce2d0f66bc3c160c0d0f82` 独立 [Main 产品 #415](https://github.com/valuetodays/lanlink/actions/runs/51930078396) / [Desktop #127](https://github.com/valuetodays/lanlink/actions/runs/51930078353) 四 jobs success。两轮实际日志：

| 平台 | Core | A2b（含于 Core） | Daemon 常规 unit | Network 常规 | E3c1 实际进程 integration | Desktop |
| --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 174/174 | 7/7 | 45 passed / 3 ignored | 61 passed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 175/175 | 7/7 | 54 passed / 4 ignored | 55 passed / 2 ignored | 4/4 | 46/46 |

常规零失败，Core/Desktop 零忽略。Ubuntu D2a/D2b exact PASS、E3c2a refusal/normal、E3c2b1 revoke、E3c2b2 crash/recover 实际 marker PASS；Windows D2c 两 refusal PASS、私有正例 BLOCKED。A2b 自动化研发门禁完成。

### A2c 分批

- A2c1（本批）：仅在 lanlink-ipc 增加 Windows/Linux typed 状态查询及发送受理单次客户端；复用现有认证原生连接、frame deadline、错误码和 Core codec。单次连接只写一个请求并读取一个对应结果；连接 3s、帧交换 5s 且总计不超过 8s，进度不延长期限。不隐式起 daemon、启用文本、发现 peer、迁移 session 或重试；请求本地合法性先于连接。成功发送结果只是本机受理的 MessageId，不是网络提交或送达。超时、EOF、帧错误等发生在发送过程中时结果可能未知，上层不得推断为未受理或自动重发。严格 request_id、session 与响应类型关联。
- 六项新增合成单测覆盖非法请求本地拒绝、逐字节 fragmented 全部状态、发送与完整目标的编解码及 u64 上界、错误 ID/epoch 与拒绝、EOF/非法 frame、部分写超时及已到期 deadline；断言只写一次请求。合成 transport 不代表实际 native endpoint 文本正例，暂不更改 daemon dispatch。未本地运行 Cargo 或网络，实际结果以 PR/Main 为准。
- A2c2（待实施）：文本专用连接 ACK、epoch/subscription 绑定、单调 canonical event ID（允许共享 Hub 导致间隔）、错误/EOF/超时/撤销后终止并释放连接、无重放/自动重连，受控合成端点验证。普通订阅不改变；无实际网络授权，无 GUI/CLI 接线。B/C/D 按 §42/45 推进。
- P02 固定 #249 与全部实机遗留不变、Windows D2c 正例及正式真实文本仍未验收。默认关闭，不宣布 P02/P03 完成。

## 48. P03.04A2c1 实际门禁及 P03.04A2c2 专用文本事件流（2026-12-26）

[PR #145](https://github.com/valuetodays/lanlink/pull/145) head `73603bcaf691c396e641256ae7d24eba9df301ee`，[PR 产品 #416](https://github.com/valuetodays/lanlink/actions/runs/51930633068) / [Desktop #128](https://github.com/valuetodays/lanlink/actions/runs/51930633146) 四 jobs success，实际 main `59174416f95c2a91f50ab989b7763f35922346a8` 独立 [Main 产品 #417](https://github.com/valuetodays/lanlink/actions/runs/51931444179) / [Desktop #129](https://github.com/valuetodays/lanlink/actions/runs/51931444206) 四 jobs success。两轮实际日志：

| 平台 | Core | IPC client | A2c1（含于 IPC client） | Daemon 常规 unit | Network 常规 | E3c1 实际进程 integration | Desktop |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 174/174 | 26/26 | 6/6 | 45 passed / 3 ignored | 61 passed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 175/175 | 22/22 | 6/6 | 54 passed / 4 ignored | 55 passed / 2 ignored | 4/4 | 46/46 |

常规零失败，Core/IPC client/Desktop 零忽略。Ubuntu D2a/D2b exact PASS、E3c2a refusal/normal、E3c2b1 revoke、E3c2b2 crash/recover 实际 marker PASS；Windows D2c 两 refusal PASS、私有正例 BLOCKED。A2c1 自动化研发门禁完成。

### A2c2 实施范围

- 在 lanlink-ipc 新增单独 `text_subscription::TextSubscription`，Windows/Linux 复用当前 OS 用户的现有 native connector/transfer，建立连接前校验 typed text_subscribe 请求和取消状态；握手连接 3s、帧交换 5s、总计不超过 8s，严格 request_id、session、订阅 ACK，不能用 ordinary ACK 或隐式激活替代。现普通订阅行为不变，仅共用错误映射。
- 每次同步读取一条 typed event，限制 IPC frame 尺寸，允许无 deadline 的空闲等待（可取消）或调用者显式绝对 deadline；首字节后剩余帧固定 5s，取与调用者期限的较小值，分片进度不延长。没有无界队列或缓存，只保留一条事件、当前订阅和上次事件序号。事件必须匹配已接受 subscription_id/epoch，只接收 text.received 或 text.send_status；禁止自动换 epoch、接受 ordinary 数据。
- Hub 实际 event ID 为 e-{canonical 非零 u64}。同连接严格递增，因全局共享编号及过滤允许跳号；拒绝重复、倒序、前导零、错误前缀、零及溢出。顺序不等于无损、送达或与本机发送请求的持久关联。
- 所有接收错误（含空闲/部分帧 timeout、EOF、取消、协议错误、关联到本次订阅的拒绝或 overflow 响应）都是终态：在返回错误前释放 native connection，后续调用返回 Disconnected，不继续读缓冲或重连重放。调用者必须显式建立新订阅；不能将终态推断为消息已送达或已失败。实际撤销/overflow 的 Daemon 关闭连接及授权路径留给 B1/B2，客户端不赋予授权。未实现文本历史。
- 九项合成 transfer/connection 单测覆盖碎片 ACK 与两类事件、序号跳跃及 u64 上界、非法或取消的请求不连接、错误 ACK/epoch/普通 ACK/拒绝、重复及倒序/非法 ID、非所属或普通事件与重复 ACK、overflow/撤销错误、部分 frame EOF/超时/非法长度、caller deadline 与中途取消、真实 owner 对象 drop 和终态后不可再次读取。仅合成字节流和资源生命周期测试，不宣称实际 native 文本端点/网络正例。未本地执行 Cargo；等待 PR/Main 双平台产品及 Desktop CI 实证。
- A2c2 门禁完成后进入 B1，按 §42/45 先看 Network 同 owner 受控发送入口和 Daemon 正式消费边界，不提前 B2 dispatch、GUI、CLI、产品启用。P02 固定 #249、实机遗留及 Windows D2c 私网正例不变；默认文本关闭，不宣布 P02/P03 完成。

## 49. P03.04A2c2 实际门禁及 P03.04B1a Network 有界发送受理（2026-12-26）

[PR #146](https://github.com/valuetodays/lanlink/pull/146) 首轮产品 #418 双平台 rustfmt 拒绝（四处布局差异），按实际日志修正，不改变业务或门禁。最终 head `baf4af8ee8afd4a1a49c95849ec5e1152c9076e0`，[PR 产品 #419](https://github.com/valuetodays/lanlink/actions/runs/51932153191) / [Desktop #131](https://github.com/valuetodays/lanlink/actions/runs/51932153230) 四 jobs success，实际 main `29fea26d431c9e9468717b515733616216acb1b4` 独立 [Main 产品 #420](https://github.com/valuetodays/lanlink/actions/runs/51933276313) / [Desktop #132](https://github.com/valuetodays/lanlink/actions/runs/51933276275) 四 jobs success。两轮实际日志：

| 平台 | Core | IPC client | A2c2（含于 IPC client） | Daemon 常规 unit | Network 常规 | E3c1 实际进程 integration | Desktop |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 174/174 | 35/35 | 9/9 | 45 passed / 3 ignored | 61 passed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 175/175 | 31/31 | 9/9 | 54 passed / 4 ignored | 55 passed / 2 ignored | 4/4 | 46/46 |

常规零失败，Core/IPC client/Desktop 零忽略。Ubuntu D2a/D2b exact PASS、E3c2a refusal/normal、E3c2b1 revoke、E3c2b2 crash/recover 实际 marker PASS；Windows D2c 两 refusal PASS、私有正例 BLOCKED。A2c2 与 §45–48 已实施 A2 自动化研发范围完成，并不表示实际 Daemon 文本端点或 LAN 已验收。

### B1 分批

- B1a（本批）：Network 同一 DiscoverySession owner 的正式 queue-only 发送受理入口，将现有 SendState 用于真实应用层 draft，不直接暴露 test-only submit_text。现有 diagnostic、Daemon dispatch、GUI/CLI、启动选项及默认行为不改。
- B1b（待实施，依实际代码再拆）：将真实 Daemon owner、有界文本消费者与 Hub 连接，先落实接收 admission/ACK 前的容量与有效消费者边界、终态发布/撤销、所有权清理，禁止已知无消费者时承认交付或由 DiagnosticConsumer 伪造。B2 才接正式 native IPC dispatch 与受控实际进程验证；B/C/D 仍遵守 §42/45。

### B1a 实施范围

- `DiscoverySession::queue_text(now, TextQueueRequest)` 使用独立 Network 层借用请求（epoch、完整 PeerKey、显式 encoding、body、request_ack），不依赖 IPC codec、不保留未授权 draft、不额外开队列。now 为同一 owner 单调 elapsed，不来自 IPC/client。discovery-only、pending、closed、零或不匹配 epoch、非 exact 当前 grant 明确拒绝，不自动激活、换 epoch、provision 或降级；在同一 owner 上刷新当前 native snapshot 和在线表，处理失效及状态时钟。
- 复用 SendState 全局 1024、每 peer 64 条含未消费终态的容量；受理前判定容量及最短 header 下的完整 envelope 合法性，显式 ASCII/UTF-8 不自动重选，实际 wire number 由已有 shared/persistent owner 永久保留后再验证确切 datagram 长度。若实际数字位数使合法边界 draft 超长，已分配号不返还、不占 local MessageId、明确 InvalidDraft；无效 body/encoding、授权或容量拒绝不预留编号。无需新增时钟或编号迁移机制。
- 受理返回 MessageId（仅 Queued），无 UDP、无 native route preflight、无 token 消耗、无立即重试。实际 poll 沿用同一刷新/native preflight、C1 共享 token bucket（ACK/new/retry）、有界候选 cursor、不可变 datagram/attempt 与 SendState 既定截止/终态；仍以实际 scope/route/grant 为准。owner clock/snapshot/number 故障映射 SessionFault 并 abort，保持已受理终态结果；正常拒绝不强退整个会话。退出或未发送过期必须可消费结果，不将 ACK 匹配视为认证、送达或已读。
- 七项新增 Network 合成 transport/现有临时 journal 测试覆盖 pending 正例激活且只 poll 提交、错 epoch/全 peer 拒绝及编号未花费、显式编码与实际 wire 数字边界、含终态的每 peer 容量及限流、scope 失效与重新发现不恢复 grant、未发过期及 native preflight 故障、时钟回退及编号耗尽和清理。原 fixture-only 初次立即发送路径保留供历史实验，不改既有断言。未本地执行 Cargo/UDP，等待 PR/Main 实际双平台产品及 Desktop CI；合成验证不代替实际授权 LAN。
- P02 固定 #249 和实机遗留、Windows D2c 私网正例保持；B1a 不改变默认文本关闭，不开放产品 IPC/GUI/CLI，尚未建立正式消费者，不宣布 P02/P03 完成。

## 50. P03.04B1a 实际门禁及 P03.04B1b1 直接消费者接收受理（2026-12-26）

[PR #147](https://github.com/valuetodays/lanlink/pull/147) 首轮产品 #421 rustfmt 拒绝（一处链式调用布局），按实际日志修正，不改变业务或门禁。最终 head `28227e71bcd8098e37fcc8ec2323632952c821f3`，[PR 产品 #422](https://github.com/valuetodays/lanlink/actions/runs/51933990798) / [Desktop #134](https://github.com/valuetodays/lanlink/actions/runs/51933990823) 四 jobs success，实际 main `1f52880c5b68685be28da35ee4f82ad8b079a603` 独立 [Main 产品 #423](https://github.com/valuetodays/lanlink/actions/runs/51942161228) / [Desktop #135](https://github.com/valuetodays/lanlink/actions/runs/51942161058) 四 jobs success。两轮实际日志：

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | B1a（含于 Network） | E3c1 实际进程 integration | Desktop |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 174/174 | 35/35 | 45 passed / 3 ignored | 68 passed / 2 ignored | 7/7 | 4/4 | 46/46 |
| Ubuntu 22.04 | 175/175 | 31/31 | 54 passed / 4 ignored | 62 passed / 2 ignored | 7/7 | 4/4 | 46/46 |

常规零失败，Core/IPC client/Desktop 零忽略。Ubuntu D2a/D2b exact PASS、E3c2a refusal/normal、E3c2b1 revoke、E3c2b2 crash/recover 实际 marker PASS；Windows D2c 两 refusal PASS、私有正例 BLOCKED。B1a 自动化研发范围完成；未验证正式产品 IPC/真实 LAN。

### B1b 分批

- B1b1（本批）：Core 接收的同步消费者受理先于 dedup/ACK；直接以既有 Hub 作合成 bounded consumer 验证容量、慢消费者与拒绝语义。不改变 Network、Daemon 生效路径或诊断 fixture。
- B1b2（待实施）：将上述 direct 模式接到 Network 同 owner 的实际 poll，明确模式在 activation 选择、当前 epoch 的消费者 liveness/受理结果、无消费者时新消息与重复消息 ACK 拒绝，以及 peer/session 失效时已入消费者队列和在途帧的同步清理边界。旧 diagnostic 模式不冒充正式消费。
- B1b3（待实施，按实际接线拆分）：Daemon owner 正式有界 Hub 消费及 typed 终态/发送请求受理、连接关闭与撤销策略；B2 native IPC dispatch 和实际进程验证仍独立。启用时点及消费者 bootstrap 在 B2/D 按 §42 冻结，不提前开放启动选项。

### B1b1 实施范围

- 保留既有纯 ReceiveState 与有界 buffered TextInbox 行为；新增显式 `TextInbox::new_direct` / `receive_to`，delivery mode 构造时固定，禁止混用或静默回落诊断 FIFO；direct 本身不建立第二份 inbox 队列。仍由调用者独立提供真实、精确、已授权 ingress/peer 及当前消费者 liveness。严格解析、身份、dedup 容量先于调用 sink；对于新消息，同步 sink 只有在 bounded delivery state 实际受理至少一份后才可返回 true，然后才建立 dedup 记录并产生 ACK 决策。拒绝返回 ConsumerUnavailable，不写 dedup 或花费 ACK 决策；不承诺传输/已读/持久化。
- 重复消息不重新发布；仅在当前消费者 live 时沿用原 ACK 间隔/次数；无消费者明确拒绝新消息和重复消息，不花费 ACK 决策。已授权 inbound ACK 分类不依赖接收消费者 liveness。dedup 保持原 volatile 首次见到 TTL/容量与 revoke/close 清理；不是永久重放防护，TTL 后旧报文可能重新被受理。实际 native ACK 仍由 Network 做 route/权限/限流校验，尚未接线。
- 六项新增 Core 单测：消费者拒绝与重试/重复 ACK 预算、无消费者与 inbound ACK 独立、非法身份/冲突/容量及 TTL、固定模式与 close/revoke、最后 Hub 消费者溢出拒绝、慢订阅者溢出而快消费者接受且普通订阅隔离。Hub 测试实际用 publish_text 的 queued>0 判定，不以 liveness 或全局事件 ID 冒充入队。无实际连接/UDP，不承诺已接受帧不会在此后撤销/溢出时失效。未本地执行 Cargo，等待 PR/Main 实际双平台产品和 Desktop CI 验证。
- P02 固定 #249、实机遗留及 Windows D2c 私网正例保持；B1b1 不改变默认关闭、不提前正式 IPC/GUI/CLI 或实际产品激活，不宣布 P02/P03 完成。

## 51. P03.04B1b1 实际门禁及 B1b2 Network 直接接收（2026-12-26）

[PR #148](https://github.com/valuetodays/lanlink/pull/148) 首轮产品 [#424](https://github.com/valuetodays/lanlink/actions/runs/51942837923) 双平台 rustfmt 拒绝三处测试调用布局。按日志修正后，head `a726aba65b308caa719a304bb0cd504734cdfb84` 的 [产品 #425](https://github.com/valuetodays/lanlink/actions/runs/51943058548) 和 [Desktop #137](https://github.com/valuetodays/lanlink/actions/runs/51943058560) 四项作业全部通过。合并提交 `5f3b4cb6987bde8bf3cfd4a91e52aef2ed3a91dd` 独立 [Main 产品 #426](https://github.com/valuetodays/lanlink/actions/runs/51943512279) 和 [Desktop #138](https://github.com/valuetodays/lanlink/actions/runs/51943512239) 四项作业全部通过。两轮实际日志一致。

| 平台 | Core | B1b1（含于 Core） | IPC client | Daemon 常规 unit | Network 常规 | E3c1 实际进程 | Desktop |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 180/180 | 6/6 | 35/35 | 45 passed / 3 ignored | 68 passed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 181/181 | 6/6 | 31/31 | 54 passed / 4 ignored | 62 passed / 2 ignored | 4/4 | 46/46 |

常规测试零失败。Ubuntu D2a/D2b、E3c2a 拒绝和正常路径、E3c2b1 撤销、E3c2b2 强退和恢复均有 PASS 记录。Windows D2c 两条 refusal PASS，私有正例 BLOCKED。B1b1 自动化范围完成。

### B1b2 范围与验证

- 在 `discovery_session.rs` 中增加显式 `activate_text_direct`。候选仍须经过原有 poll、精确 peer、接口范围及持久 epoch 校验，并要求有当前 epoch 的活跃消费者。会话独占消费者，激活失败关闭候选和会话。旧 `activate_text` 仍使用诊断 FIFO，直接模式没有回退。
- 经授权的报文在同一 poll 内检查当前消费者，调用 Core `receive_to`，新消息须实际受理才可进入 ACK 决策。重复报文不再发布。已有发送的入站 ACK 匹配不依赖接收者。沿用原有计数、限流、原生预检和持久编号。直接模式的 batch 仅转移发送终态。
- poll 或发送受理刷新发现撤销时，同步通知消费者清理相关排队及在途内容。不能按 peer 取消的实现必须使全部文本流失效。stop、abort、错误和 Drop 只关闭已安装消费者一次。已经发出的字节无法收回。消费者必须同步、有界，不得阻塞等待 IPC。
- 六项 Network 测试使用现有 Fake 传输、临时持久编号与有界测试消费者，覆盖激活拒绝、拒收重试与无重复 FIFO、重复包与 epoch 变化、消费者失效后的入站 ACK、两条撤销路径和关闭/预检失败。尚未本地执行 Cargo，等待双平台产品和 Desktop PR / Main CI。
- 仅验证 Network 与消费者的调用契约。真实 Hub、连接和在途写清理、终态发布及请求授权留给 B1b3/B2。没有新增启动选项或实际产品文本激活。P02 固定 #249、各项实机遗留和 Windows D2c 正例不变。

## 52. P03.04B1b2 实际门禁及 B1b3 Daemon 文本消费（2026-12-26）

[PR #149](https://github.com/valuetodays/lanlink/pull/149) head `4abe7eca5d0fb25f22410ba09527128a3176a7a3` 的 [产品 #427](https://github.com/valuetodays/lanlink/actions/runs/51944201559) 和 [Desktop #139](https://github.com/valuetodays/lanlink/actions/runs/51944201572) 四项作业通过。合并提交 `9819258d7d9e8974c5120dabc8eab0985c58ae09` 的独立 [Main 产品 #428](https://github.com/valuetodays/lanlink/actions/runs/51944624175) 和 [Desktop #140](https://github.com/valuetodays/lanlink/actions/runs/51944624179) 四项作业通过。两轮实际日志一致。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | B1b2（含于 Network） | E3c1 实际进程 | Desktop |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 180/180 | 35/35 | 45 passed / 3 ignored | 74 passed / 2 ignored | 6/6 | 4/4 | 46/46 |
| Ubuntu 22.04 | 181/181 | 31/31 | 54 passed / 4 ignored | 68 passed / 2 ignored | 6/6 | 4/4 | 46/46 |

常规零失败。Ubuntu D2a、D2b 和 E3c2a 正常与拒绝、E3c2b1 撤销、E3c2b2 强退与恢复均 PASS。Windows 两条 D2c refusal PASS，私有正例 BLOCKED。B1b2 自动化范围完成。

### B1b3 内部消费与发送边界

- 新增 `apps/daemon/src/text_delivery.rs`，随正常 binary 编译。TextOwner 接收已有 DiscoverySession、已有 Hub 和 owner 确认的 epoch，要求已有显式文本订阅，通过 Network 一次性 direct 激活。不得由客户端请求创建 owner 或决定 epoch。普通和文本订阅共用容量及事件 ID。私有 Network 回调与同线程 owner 共享状态，进入 Network 前释放状态锁，禁止回调重入、阻塞写或记录正文。
- 直接接收仅在 Hub 实际入队后接受。每个连接最多一帧在途，非阻塞写按帧头及 payload 的累计偏移继续。Core 按 token 检查是否溢出，慢连接的在途帧同步清除，其他活跃消费者可继续。最后一个消费者断开或溢出、会话关闭、任一授权 peer 撤销均结束当前文本 epoch，丢弃全部文本队列与在途帧。Hub 编码后无法按 peer 过滤，选择保守中断所有文本流。普通队列保持，已写入的字节无法撤回。
- 仅已独立授权的本机请求可交给 queue。Daemon 检查 epoch 与活跃消费者，Network 在刷新后再次检查实际消费者和精确 peer，再分配持久编号。避免刷新时另一 peer 撤销导致消费者失效仍受理。受理仅返回 MessageId。每轮 poll 消费有界直接模式 batch，发布前校验整批终态和 epoch。发布失败终止会话，无重放或自动补发。关闭后缺失的结果保持未知。
- 七项 Daemon 测试覆盖真实 Hub 与 Core 接收、事件编解码、部分写、撤销、溢出隔离、无效批次和错误映射。一项 Network 测试用临时持久编号和合成传输验证拒绝不花费编号。未本地执行 Cargo，待双平台产品和 Desktop 的 PR 与 Main CI。
- 本批不在启动路径实例化 TextOwner，不接正式 IPC dispatch。B2 仍须处理授权连接、首个显式订阅的建立、平台连接关闭与写期限、实际进程和真实 Network 联合验证。默认文本仍关闭。P02 固定 #249、既有实机遗留与 Windows D2c 正例不变。

## 53. P03.04B1b3 实际门禁与 B2a 默认关闭的文本 IPC（2026-12-26）

[PR #150](https://github.com/valuetodays/lanlink/pull/150) 首轮 [产品 #429](https://github.com/valuetodays/lanlink/actions/runs/51947078954) 在 rustfmt 拒绝三处布局。按日志修正后的 head `527edf5462c32c52bd9c3e28d7f8830a1d275ffa` 通过 [产品 #430](https://github.com/valuetodays/lanlink/actions/runs/51947144965) 和 [Desktop #142](https://github.com/valuetodays/lanlink/actions/runs/51947144969)。合并提交 `7f2c573c8123a12225f33390d34ed1235b4a5917` 通过独立 [Main 产品 #431](https://github.com/valuetodays/lanlink/actions/runs/51947616537) 与 [Desktop #143](https://github.com/valuetodays/lanlink/actions/runs/51947616524)。两轮各四项作业成功，实际日志一致。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | B1b3（含于 Daemon 和 Network） | E3c1 进程 | Desktop |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 180/180 | 35/35 | 52 passed / 3 ignored | 75 passed / 2 ignored | 7+1 全通过 | 4/4 | 46/46 |
| Ubuntu 22.04 | 181/181 | 31/31 | 61 passed / 4 ignored | 69 passed / 2 ignored | 7+1 全通过 | 4/4 | 46/46 |

常规零失败。Ubuntu D2a、D2b、E3c2a 正常及拒绝、E3c2b1 撤销、E3c2b2 强退及恢复 PASS。Windows D2c 两项 refusal PASS，私有正例 BLOCKED。B1b3 内部消费自动化范围完成。

### B2a 本批改动与测试

- 普通启动与仅发现模式保持文本关闭。Daemon 对已通过本机连接鉴权的 v1 请求使用 Core 统一入口，严格校验外层对象、版本、请求 ID 及方法，再选择对应参数解析器。文本解析失败只结束当前连接，不回退到旧方法。原控制、订阅、快照和未知方法的空参数契约保留。
- 合法 `text_status` 返回 Disabled，无 session。合法 `text_send` 和 `text_subscribe` 返回与请求 ID 对应的 AccessDenied，不注册订阅、不分配报文号、不启动文本会话。沿用单连接一次请求、绝对帧期限及 Windows drain。现有客户端仍使用正式当前用户端点，只有测试 feature 可连接限定的 test- 命名空间。
- 新增两项 Core 路由测试、两项 Daemon 会话测试及一项 Daemon 原生进程测试。后者使用隔离命名空间和独立测试子进程，通过正式平台适配器、会话处理和 typed 客户端交换，使用合成可见设备验证发送与订阅拒绝、状态不变和正常控制退出。未本地执行 Cargo，待 PR/Main 双平台产品和 Desktop CI。该子进程不是正式发布二进制，未验证已激活的文本通信或真实 LAN。
- 后续 B2 分开处理首个显式订阅与候选授权、活跃请求分发、连接写期限与撤销、实际隔离进程正负例。不得从客户端提供的 epoch 或查询结果派生授权，不提前开放产品启动入口。Windows D2c 私有正例、P02 固定 #249 及实机遗留不变。

## 54. P03.04B2a 实际门禁及 B2b1 首订阅准备（2026-12-26）

[PR #151](https://github.com/valuetodays/lanlink/pull/151) 首轮 [产品 #432](https://github.com/valuetodays/lanlink/actions/runs/51948600870) 在 rustfmt 拒绝一处 fixture 签名布局。修正后 head `6d36b4044c01db227d3585272adb11f04f6cc6f6` 通过 [产品 #433](https://github.com/valuetodays/lanlink/actions/runs/51948674546) 和 [Desktop #145](https://github.com/valuetodays/lanlink/actions/runs/51948674532)。合并提交 `8fd1b12144cc76ef4578b5f09fb878393c6af60c` 通过独立 [Main 产品 #434](https://github.com/valuetodays/lanlink/actions/runs/51949173829) 以及 [Desktop #146](https://github.com/valuetodays/lanlink/actions/runs/51949173855)。两轮各四项作业成功，实际日志一致。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | B2a（含于 Core 和 Daemon） | E3c1 进程 | Desktop |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 182/182 | 35/35 | 55 passed / 3 ignored | 75 passed / 2 ignored | 2+3 全通过 | 4/4 | 46/46 |
| Ubuntu 22.04 | 183/183 | 31/31 | 64 passed / 4 ignored | 69 passed / 2 ignored | 2+3 全通过 | 4/4 | 46/46 |

常规零失败。两平台隔离子进程均确认可见设备不会隐式授权。Ubuntu D2a/D2b、E3c2a 正常和拒绝、E3c2b1 撤销、E3c2b2 强退及恢复 PASS。Windows D2c 两项 refusal PASS，私有正例 BLOCKED。B2a 默认关闭路径自动化范围完成。

### B2b1 首订阅契约及内部状态

- 原 v1 `text_status` 只有 active 返回 session，pending 仍为 null。原 `text_subscribe` 需要明确 epoch。为让首个消费者取得待订阅的候选号，新增独立 v1 只读 `text_candidate`，params 仅允许空对象，成功 result 仅含 `candidate_session`（非零 canonical decimal u64 字符串）。不接受客户端给定的候选号，不用 active 响应代替，旧服务端不支持时不得自动降级。查询不注册、不 poll、不发送、不产生 grant。
- 仅允许已独立鉴权的连接访问。没有已就绪的显式候选时拒绝。候选来自持久 owner，首轮成功 poll 后按现有 scope、epoch、精确在线 peer 校验。候选号是订阅关联信息，不能证明身份或授权。Daemon 缓存最近一次就绪检查，不延长首轮 poll 起的 10 秒绝对期限。
- Hub 预留与普通、已确认文本订阅共享 31 个名额和原 ID 序列。预留不能接收事件、证明消费者活跃或维持会话。首次只能预留一条连接，其他请求明确拒绝。完整写出订阅响应后，必须在下一次成功 poll 重新验证同一 epoch 和全部授权条件，再由 Network 一次性激活。响应本身不承诺激活或收件。首连接中止、已预留后就绪丢失、scope/epoch 变化或超时均关闭该候选。容量不足未占位，不刷新期限。后续订阅确认前无历史补发，最后一个活跃消费者断开时未完成的预留也失效。
- B2b1 实施 Core 严格 codec、IPC 只读客户端、普通 Daemon 拒绝路径、Network 就绪查询、Hub 预留与 Daemon owner 状态。新增 Core 4 项、IPC 1 项、Network 1 项、Daemon 4 项测试，并扩展原生 disabled 子进程拒绝断言。未本地运行 Cargo，等待双平台 PR 和独立 Main 产品及 Desktop 验证。
- B2b2 再将候选和活跃路径接入连接分发、完整写确认与关闭清理，处理写期限、控制通道和共享 Hub。之后独立验证隔离进程正负例。当前正式启动仍关闭，未宣称原生首订阅正例或 LAN 已验收。保留 Windows D2c 正例、P02 固定 #249 及实机遗留。

## 55. P03.04B2b1 实际门禁与 B2b2 单连接分发（2026-12-26）

[PR #152](https://github.com/valuetodays/lanlink/pull/152) 首轮 [产品 #435](https://github.com/valuetodays/lanlink/actions/runs/51951478458) rustfmt 拒绝两处布局。按日志修正后 head `c129831c79374cd0dbb77fd14ba38ab94ba18f0a` 的 [产品 #436](https://github.com/valuetodays/lanlink/actions/runs/51951542630) 和 [Desktop #148](https://github.com/valuetodays/lanlink/actions/runs/51951542576) 全部通过。合并提交 `34d3df5bb1c72f4c27c2b6732ca2236bc367a09e` 的独立 [Main 产品 #437](https://github.com/valuetodays/lanlink/actions/runs/51952080756) 及 [Desktop #149](https://github.com/valuetodays/lanlink/actions/runs/51952080779) 全部通过。两轮各四项作业成功，实际日志一致。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | B2b1 新增（含于各模块） | E3c1 进程 | Desktop |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 186/186 | 36/36 | 59 passed / 3 ignored | 76 passed / 2 ignored | 10/10 | 4/4 | 46/46 |
| Ubuntu 22.04 | 187/187 | 32/32 | 68 passed / 4 ignored | 70 passed / 2 ignored | 10/10 | 4/4 | 46/46 |

常规零失败，扩展的原生 disabled 子进程拒绝测试通过。Ubuntu D2a、D2b、E3c2a 拒绝与正常、E3c2b1 撤销、E3c2b2 强退与恢复均 PASS。Windows D2c 两项 refusal PASS，私有正例 BLOCKED。

### B2b2 单连接分发

- 在 Daemon 既有 Session 帧状态机上增加绑定 TextOwner 的入口。普通入口仍为 Disabled。控制、普通订阅、快照访问同一 Hub 和同一 owner 的设备表。仅允许平台已经鉴权的连接进入，对应 owner 须由外层独立授权。发送沿用 owner 单调时钟和 queue，在 Network 调用期间不持有 Hub 锁。查询和发送结果均按 v1 关联请求 ID。
- 每个成功预留的连接持有独占的文本订阅凭据，绑定具体 owner 和订阅 ID。完整回复写完且未超时、未观察到 EOF 或额外输入后才确认。首订阅仍等待下一轮 Network 复核。连接关闭、写失败、超时、owner 更换或撤销均停止继续写，释放预留、队列与在途帧。订阅空闲不占事件帧期限，开始尝试写事件即应用绝对 FRAME_BUDGET，部分进度或 would-block 不延长。
- 新增五项受控传输测试，覆盖只读查询与错 epoch、部分回复和后续终态帧、写失败/EOF/额外输入、撤销中断以及不延长帧期限。实际使用 Session、Hub、typed codec 和候选状态，未用模拟发送成功替代实际 Network 验证。未本地执行 Cargo，待 PR 和独立 Main Windows/Ubuntu 产品及 Desktop CI。
- 本批不改变平台启动入口。下一批接入隔离平台进程轮询、连接回收和实际授权 Network 正负例，尤其验证首订阅断开与网络轮询顺序。默认关闭、P02 固定 #249 与实机遗留、Windows D2c 私网正例均不变。

## 56. P03.04B2b2 实际门禁及 B2c1 平台接线（2026-12-26）

[PR #153](https://github.com/valuetodays/lanlink/pull/153) 的 [产品 #438](https://github.com/valuetodays/lanlink/actions/runs/51953086774) 在 rustfmt 失败，修正后 [产品 #439](https://github.com/valuetodays/lanlink/actions/runs/51953168199) 在 Windows Clippy 报 large_enum_variant。改为仅在文本订阅时分配 Box 后，head `ee944066a9effc841b5681dd4f86e8325b3c3641` 的 [产品 #440](https://github.com/valuetodays/lanlink/actions/runs/51953293219) 和 [Desktop #152](https://github.com/valuetodays/lanlink/actions/runs/51953293297) 全部通过。合并提交 `6109e6e2bd3fa000c5d7cfd8563be5908b6d85a6` 独立 [Main 产品 #441](https://github.com/valuetodays/lanlink/actions/runs/51953760669) 与 [Desktop #153](https://github.com/valuetodays/lanlink/actions/runs/51953760630) 全部通过。两轮各四项作业成功，实际日志一致。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | B2b2 新增（含于 Daemon） | E3c1 进程 | Desktop |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 186/186 | 36/36 | 64 passed / 3 ignored | 76 passed / 2 ignored | 5/5 | 4/4 | 46/46 |
| Ubuntu 22.04 | 187/187 | 32/32 | 73 passed / 4 ignored | 70 passed / 2 ignored | 5/5 | 4/4 | 46/46 |

常规零失败。原生 disabled 子进程回归通过。Ubuntu D2a、D2b、E3c2a 拒绝与正常、E3c2b1 撤销、E3c2b2 强退与恢复均 PASS。Windows D2c 两项 refusal PASS，私有正例仍 BLOCKED。

### B2c1 平台轮询与隔离 IPC 子进程

- TextService 先独占本机 IPC，再调用外层提供的显式候选准备函数。只接收 pending 的 DiscoverySession。实例、单调时钟、Hub 和 owner 随服务持有。正常停止沿用 Network 退出，未启动或已撤销不重发。轮询或设备变更发布失败时终止授权、清空订阅，仍可查询本机状态和停止，不重试。平台错误退出。
- Linux Unix socket 与 Windows 命名管道保持原有鉴权、连接上限与回收方式。每轮在 Network 前检查已有文本连接。已观察到的 EOF、额外输入、读异常或写超时立即释放预留或活跃凭据，阻止刚写完首回复的失效连接被提升。此检查只能发现当时可见的断开，写出前仍复查连接与凭据。普通启动不创建 TextService。
- 三项自动化测试覆盖首回复后断开或多发字节、重复实例及准备失败释放、隔离测试子进程的候选查询、错误 epoch 拒绝、首订阅与合成终态、双订阅逐一退出、旧 epoch 拒绝及本机控制。子进程使用原生 IPC 和正式 typed client，候选和事件仅在测试构建内合成，不能发送 UDP。未本地执行 Cargo，待 PR 及独立 Main 两平台产品和 Desktop CI。
- B2c2 再验证隔离授权 Network、持久化编号和真实 IPC 联动。此处不开放产品启动、GUI、CLI，不计入 LAN 验收。Windows D2c 私有正例、P02 固定 #249 及实机遗留不变。

## 57. P03.04B2c1 实际门禁及 B2c2 隔离网络与 IPC 联动（2026-12-26）

[PR #154](https://github.com/valuetodays/lanlink/pull/154) 的 [产品 #442](https://github.com/valuetodays/lanlink/actions/runs/51954871280) 在 rustfmt 拒绝两处换行。修正后 head `075a7d17be41fb5bea7b974e996156251ec7ede3` 的 [产品 #443](https://github.com/valuetodays/lanlink/actions/runs/51954958047) 和 [Desktop #155](https://github.com/valuetodays/lanlink/actions/runs/51954958033) 均通过。合并提交 `3e10f42a70fb573773873a0b5fe4543403e74749` 的独立 [Main 产品 #444](https://github.com/valuetodays/lanlink/actions/runs/51955424153) 与 [Desktop #156](https://github.com/valuetodays/lanlink/actions/runs/51955424087) 均通过。两轮各四项作业成功，日志一致。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | B2c1 新增（含于 Daemon） | E3c1 进程 | Desktop |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 186/186 | 36/36 | 67 passed / 3 ignored | 76 passed / 2 ignored | 3/3 | 4/4 | 46/46 |
| Ubuntu 22.04 | 187/187 | 32/32 | 76 passed / 4 ignored | 70 passed / 2 ignored | 3/3 | 4/4 | 46/46 |

常规零失败。disabled 原生进程回归通过。Ubuntu D2a、D2b、E3c2a 拒绝与正常、E3c2b1 撤销、E3c2b2 强退与恢复均 PASS。Windows D2c 两项 refusal PASS，私有正例仍 BLOCKED。

### B2c2 隔离进程门禁

- 扩展既有 Ubuntu 专项 `python tools/p02-04/verify-linux-isolation.py --candidate-test "$test_binary"`。保留 E3c2 的网络与挂载命名空间、私有 tmpfs、无默认路由、双链路及直接运行拒绝检查。新增两组分别启动的服务端和 typed IPC 客户端。均为 Daemon 测试二进制的受限进程，仅使用合成身份和数据。常规 ignored 数量不变，专项逐个检查精确测试名、退出状态及结果标记。
- 服务在同一个 IPC 实例持有期间恢复显式初始化的独立 journal，复用候选参数校验与 Network 绑定，经 TextService 处理 Unix socket。发现后仍须匹配 epoch 的显式文本订阅。客户端分别验证提前发送、错误订阅 epoch、错误主机名和错误发送 epoch 被拒绝。
- 正常场景核对授权链路的 ENTRY、ANSENTRY、入站文本 ACK、出站 SENDMSG、停止 EXIT，预期本端编号连续为 1～5。客户端校验入站完整身份、编号、编码、正文与 ACK 请求，再关联发送受理 ID 和 AckMatched 终态。ACK 只表示协议匹配。撤销场景由对端发送 EXIT，要求原流断开、Closed、旧会话发送及再订阅拒绝，仍可通过本机 IPC 正常停止，撤销仅报告一次。
- 两组均检查排除链路静默、停止后无多余报文、端口与实例可重获，重新打开原 journal 后首号 4097。未本地执行 Cargo，待 PR 与独立 Main 产品和 Desktop CI。该项限定 Ubuntu 隔离网络，未验证 Windows 私有正例、真实 LAN 或发布版文本启动。普通启动保持关闭，P02 固定 #249 和实机遗留不变。

## 58. P03.04B2c2 实际门禁及 B2c3 慢读与异常断开（2026-12-26）

[PR #155](https://github.com/valuetodays/lanlink/pull/155) 首轮 [产品 #445](https://github.com/valuetodays/lanlink/actions/runs/51959296430) 在 rustfmt 拒绝两处布局。修正后 head `c3f39017a8d95890d5285faf7491f93c325b8e26` 的 [产品 #446](https://github.com/valuetodays/lanlink/actions/runs/51959386704) 和 [Desktop #158](https://github.com/valuetodays/lanlink/actions/runs/51959386687) 均通过。合并提交 `bb321ce2e58a70d3dd84d555049340aff3e3642a` 的独立 [Main 产品 #447](https://github.com/valuetodays/lanlink/actions/runs/51959872331) 和 [Desktop #159](https://github.com/valuetodays/lanlink/actions/runs/51959872322) 均通过。两轮各四项作业成功，日志一致。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | E3c1 进程 | Desktop |
| --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 186/186 | 36/36 | 67 passed / 3 ignored | 76 passed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 187/187 | 32/32 | 76 passed / 4 ignored | 70 passed / 2 ignored | 4/4 | 46/46 |

两轮常规零失败。Ubuntu 的 B2c2 两组独立进程通过。正常组核对本端报文 1～5、匹配 ACK 与排除链路静默。撤销组核对对端 EXIT、事件流关闭、旧会话拒绝与本机停止。两组停止均释放端口，重开原 journal 的首号均为 4097。D2a、D2b、E3c2a 拒绝与正常、E3c2b1 撤销、E3c2b2 强退与恢复均 PASS。Windows D2c 两项 refusal PASS，私有正例仍 BLOCKED。

### B2c3 测试范围

- 依据 §42.2，已有慢读单测及普通设备事件流压力测试，本批补充文本专用原生连接证据。双平台 Daemon 常规测试 `native_text_pressure_reclaims_only_the_unread_stream` 使用独立测试子进程和真实命名管道或 Unix socket，按快客户端消费进度发布四批各 32 条合成文本事件。每批低于单连接队列上限。检验事件编号、内容、会话状态和控制响应。
- 慢客户端保持句柄且不读。先让快客户端和新增订阅占满全部 31 个名额，确认超额拒绝与控制通道可用，再检查慢客户端只可能收到连续的严格前缀并明确断开。最后由快客户端和后加入者核对同一条新事件，排除历史重放。该测试验证本机输送，不使用 UDP。
- Ubuntu 在 §57 原专项追加独立场景。仅向已激活的唯一测试客户端发送 SIGKILL。两个独立观察进程分别在对端重新 ENTRY 与发送文本之前和之后检查 Closed、UDP 可重绑、候选及旧会话操作拒绝。两条链路均须静默，服务保持运行直至显式本机停止。检查只报告一次撤销，并沿用实例和 journal 恢复断言。
- 未本地执行 Cargo，待 PR 和独立 Main 双平台产品及 Desktop CI。普通启动和仅发现模式保持关闭。P03.04C 先做 GUI 最小切片，正式前台入口仍属 P03.04D。保留 Windows 私有正例、P02 固定 #249 和实机遗留，不扩大自动化结论。

## 59. P03.04B2c3 实际门禁与 C1a 桌面文本状态及本地草稿（2026-12-26）

[PR #156](https://github.com/valuetodays/lanlink/pull/156) 的 head `4ac4e04ee6171bb42cfe12d61a36e24369140fd4` 通过 [产品 #448](https://github.com/valuetodays/lanlink/actions/runs/51961570296) 与 [Desktop #160](https://github.com/valuetodays/lanlink/actions/runs/51961570235)。合并提交 `edd5a3eebace868bab742260979f480bc573cce0` 的独立 [Main 产品 #449](https://github.com/valuetodays/lanlink/actions/runs/51962119737) 与 [Desktop #161](https://github.com/valuetodays/lanlink/actions/runs/51962119742) 均通过。两轮各四项作业成功，实际日志一致。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | E3c1 进程 | Desktop |
| --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 186/186 | 36/36 | 68 passed / 3 ignored | 76 passed / 2 ignored | 4/4 | 46/46 |
| Ubuntu 22.04 | 187/187 | 32/32 | 77 passed / 4 ignored | 70 passed / 2 ignored | 4/4 | 46/46 |

常规零失败。两平台新增原生文本慢读压力测试均通过。Ubuntu B2c3 专项两次确认 Closed、释放 UDP、旧会话拒绝，最后客户端 SIGKILL 后未重新激活，正常本机停止并重开原 journal 首号 4097。D2a、D2b、E3c2a 拒绝与正常、E3c2b1 撤销、E3c2b2 强退与恢复、B2c2 正常及撤销均 PASS。Windows D2c 两项 refusal PASS，私有正例仍 BLOCKED。

### C1a 实施边界

- 复用 egui/eframe 和单会话窗口。设备更新连接建立或用户点击 Check messaging 时，后台线程仅调用同用户 typed IPC 的 text_status。显示上次检查的 Disabled、Pending、Active、Closed 或错误，断开后清空，重连丢弃旧结果并复查。一次最多一个请求。状态不代表所选设备已授权，查询不会发起候选、订阅或发送。真实窗口与连接探针在普通 Daemon 下还须读到 Disabled。
- 双击设备或右键 Open conversation，展示名称、主机、端点、接口及观察状态。支持一个多行本地草稿，Enter 仅换行，暂不发送。普通快照刷新期间隐藏旧观察和编辑器，同一完整 PeerKey 保留草稿。切换目标、关闭、设备消失或断开时清除草稿并重置编辑器撤销记录。正文不写日志或磁盘。
- 编辑按 UTF-8 字节计数，复用 Core 的正文校验，拒绝超限或非法控制字符，替换选区失败时恢复原内容。8192 字节是草稿上限，完整报文仍须计入发送身份和头部。实际发送编码与授权留待后续，禁止静默截断或降级。
- 新增 Desktop 自动化覆盖连接切换、状态区分、多字节边界、控制字符、完整键及编辑器状态隔离。未本地执行 Cargo，待双平台 PR 与独立 Main 产品和 Desktop CI。后续 C1 分批接显式订阅、收件展示、发送及终态关联、IME 与快捷键，C2 为 CLI，D 再评审正式前台入口。普通启动仍关闭，Windows D2c 私网正例、P02 固定 #249 和实机遗留不变。

## 60. P03.04C1a 实际门禁及 C1b 桌面显式订阅与接收（2026-12-26）

[PR #157](https://github.com/valuetodays/lanlink/pull/157) 首轮 [Desktop #162](https://github.com/valuetodays/lanlink/actions/runs/51963362023) 在 rustfmt 拒绝一处布局，修正后 [Desktop #163](https://github.com/valuetodays/lanlink/actions/runs/51963436056) 发现 TextBuffer 缺少 type_id。补齐并增加 egui 粘贴回滚测试后，head `a118b7a6fdb7d6908e0eff9eec955876387eaee3` 通过 [产品 #452](https://github.com/valuetodays/lanlink/actions/runs/51963605372) 与 [Desktop #164](https://github.com/valuetodays/lanlink/actions/runs/51963605365)。合并提交 `8e96587c906ab52ac40cbe200f1d0f72a658d141` 的独立 [Main 产品 #453](https://github.com/valuetodays/lanlink/actions/runs/51964140772) 与 [Desktop #165](https://github.com/valuetodays/lanlink/actions/runs/51964140757) 均通过。两轮各四项作业成功，实际日志一致。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | E3c1 进程 | Desktop | C1a 新增（含于 Desktop） |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 186/186 | 36/36 | 68 passed / 3 ignored | 76 passed / 2 ignored | 4/4 | 52/52 | 6/6 |
| Ubuntu 22.04 | 187/187 | 32/32 | 77 passed / 4 ignored | 70 passed / 2 ignored | 4/4 | 52/52 | 6/6 |

常规零失败。双平台真实 Daemon 状态、设备、watch 和 live 断开与重连探针通过，Ubuntu 实际窗口通过。Ubuntu 隔离 B2c2 正常及撤销、B2c3 强退与恢复通过，Windows D2c 两项 refusal PASS，私有正例仍 BLOCKED。

### C1b 实施边界

- 在主窗口明示订阅覆盖 Daemon 已授权的全部设备，可能激活明文通信。仅在最近检查结果为 Pending 或 Active 时提供 Start receiving。点击后，Pending 只查询一次就绪候选号，Active 沿用观察到的 epoch。均由同用户 typed IPC 独立订阅，拒绝、超时和协议错误不降级。订阅响应只表示握手被接受，不是网络已激活或已授权某一设备的证明。
- 单一后台线程接收专用事件流，不阻塞界面。每帧至多处理 32 个更新。32 项邮箱满时结束本次订阅，通过独立终态通道告知界面。用户停止、设备流失联或重同步、文本流失败时清除收件，丢弃迟到结果。旧工作线程退出前不启动新的订阅，重连只查状态，仍需用户显式订阅。
- 当前订阅在内存中合计保留最近 64 条入站消息，滚动淘汰有提示。设备行显示缓存条数，不声称未读。会话窗口按接口、IPv4 端点、发送者名称和主机的完整 PeerKey 匹配，显示本机接收 UTC 时间和可选择正文。关闭单个窗口不影响全局接收，Stop and clear 结束订阅并清空收件。无正文日志、历史落盘、自动重放或自动重发。发送状态事件暂不生成界面消息。
- 新增七项 Desktop 自动化测试，覆盖候选号选择、被动绘制与合成消息精确分流、错误 epoch 和发送状态隔离、缓存上限、停止与迟到事件、邮箱溢出和断线。计划以双平台产品与 Desktop 的 PR、独立 Main CI 验证，未本地运行 Cargo。合成输入的 headless 测试不替代已激活 Desktop 的原生 IPC 端到端验证，后者单独安排。
- 后续 C1 继续验证隔离接收、实现发送与终态关联、IME 和快捷键。CLI 与正式前台入口仍按 §42.2 分批。普通产品文本保持关闭。Windows D2c 私网正例、固定 P02 #249 和实机遗留不变。

## 61. P03.04C1b 实际门禁与 C1b2 Desktop 隔离接收验证（2026-12-26）

[PR #158](https://github.com/valuetodays/lanlink/pull/158) 首轮 [Desktop #166](https://github.com/valuetodays/lanlink/actions/runs/51966919589) 在 rustfmt 检查发现两处排版差异。修正后最终头 `c5c05df07bbaa4346ae1e66e733580aa5ad89bcb` 的 [PR 产品 #455](https://github.com/valuetodays/lanlink/actions/runs/51967012241)、[Desktop #167](https://github.com/valuetodays/lanlink/actions/runs/51967012300) 均通过。合并提交 `244cf84fdd613ba8d5af5cb4c5b4e04f46e86d0c` 的独立 [Main 产品 #456](https://github.com/valuetodays/lanlink/actions/runs/51967573829)、[Desktop #168](https://github.com/valuetodays/lanlink/actions/runs/51967573818) 均通过。两轮各四项作业成功，实际日志一致。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | E3c1 进程 | Desktop | C1b 新增（含于 Desktop） |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 186/186 | 36/36 | 68 passed / 3 ignored | 76 passed / 2 ignored | 4/4 | 59/59 | 7/7 |
| Ubuntu 22.04 | 187/187 | 32/32 | 77 passed / 4 ignored | 70 passed / 2 ignored | 4/4 | 59/59 | 7/7 |

双平台 Daemon 状态、设备、watch 与 live 探针通过。Ubuntu 实际窗口、隔离 B2c2 正常与撤销、B2c3 强退与恢复通过。Windows D2c 拒绝门禁通过，私有网络正例仍 BLOCKED。

### C1b2 验证范围

- 在专用 CI 账户完成 Desktop 和 workspace 的 locked Release 构建后运行 `python tools/desktop/verify_status.py`。Linux 通过 Cargo JSON 精确定位本轮两套测试程序，先验证无控制器直接运行时在 IPC 前拒绝，再由 `tools/p02-04/verify-linux-isolation.py` 在私有用户、网络、挂载命名空间运行一项显式 ignored 专项。常规测试与专项分别计数。
- 沿用两组 veth、无默认路由与全新私有 tmpfs。Daemon 测试进程只在该环境内使用 v1 套接字和单独的临时编号目录。Desktop 测试进程经原生客户端访问，观察 Pending 时被动绘制不激活，向实际 egui 按钮注入按下与释放，确认订阅和 Active(1) 后才放行对端发包。
- 核对入站 201、线 ACK 3、完整 PeerKey 对应会话绘制及同端点错误主机名不可见。正文绘制后触发对端 EXIT，核对断流、缓存与会话清空、Closed、IPC stop、端口释放和编号恢复至 4097。排除链路保持静默。仅用合成正文，不输出正文。
- 该项使用无窗口 egui 绘制和真实 IPC、UDP。独立的 Release 窗口冒烟仍保留。计划经双平台 PR 和 Main 产品、Desktop CI 验证，未在本地运行 Cargo。此项不覆盖 Windows 私网或跨机实测，不开放正式文本入口，不实施发送、CLI 或历史持久化。P02 #249 固定候选和实机遗留不变。

## 62. P03.04C1b2 实际门禁与 C1c 桌面文本发送及状态关联（2026-12-27）

[PR #159](https://github.com/valuetodays/lanlink/pull/159) 首轮 [Desktop #169](https://github.com/valuetodays/lanlink/actions/runs/51970771681) 在两平台发现同一处 rustfmt 差异。修正后精确头 `2257c118d6d67e956d2f0a316389b116c601be6c` 的 [PR 产品 #458](https://github.com/valuetodays/lanlink/actions/runs/51970871621)、[Desktop #170](https://github.com/valuetodays/lanlink/actions/runs/51970871624) 均通过。合并提交 `44d4849a1ff81d25b22fb29ef2db842341ee7f32` 的独立 [Main 产品 #459](https://github.com/valuetodays/lanlink/actions/runs/51971399939)、[Desktop #171](https://github.com/valuetodays/lanlink/actions/runs/51971399897) 均通过。两轮各四项作业成功。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | E3c1 进程 | Desktop 常规 | C1b2 隔离专项 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 186/186 | 36/36 | 68 passed / 3 ignored | 76 passed / 2 ignored | 4/4 | 59/59 | 不适用 |
| Ubuntu 22.04 | 187/187 | 32/32 | 77 passed / 4 ignored | 70 passed / 2 ignored | 4/4 | 59 passed / 1 ignored | 独立 1/1 |

Ubuntu Main 隔离控制器耗时 2.319 秒。无控制器直接执行在 IPC 前拒绝。私有环境中实际点击、收件绘制、线 ACK、撤销清空、排除链路静默、端口释放和编号恢复 4097 均通过。双平台 watch、live 和 Ubuntu 独立窗口探针通过。Windows D2c 拒绝通过，私网正例仍 BLOCKED。

### C1c 实施范围

- 会话窗口提供显式 Send。要求观察到在线的完整 PeerKey、相同目标的有效非空白草稿、当前订阅与最近查询的 Active 会话一致。Pending 或过期时可手动 Check messaging。最终授权、报文大小和状态由 Daemon 校验，客户端不自行绑定 UDP。固定明文 UTF-8 并请求 ACK，不静默降级。Enter 仍换行。
- 一次仅允许一个在途请求，后台调用一次 typed IPC。启动成功清空编辑器，在当前订阅内只保留最近一次提交的正文与状态供对应会话查看和复制，下一次提交替换。停止订阅或断线清除记录，尚未结束时提示结果未知，保留旧工作槽直至响应被丢弃。无跨会话历史、正文日志或自动重发。
- 按 MessageId 的 session 和 sequence 关联，受理只表示 Daemon 接受。终态可能先于请求响应，最多暂存 32 条同会话终态，满后淘汰最早项。受理后最多等待 Core 的 SEND_DEADLINE，再无匹配则显示结果未知。明确拒绝、明确未提交、ACK 匹配分别展示，匹配不证明身份、送达或已读。
- 新增六项状态测试。延伸 Linux 专项，在收到合成入站后向 egui 粘贴中文并点击 Send，检查线编号 4、来源、UTF-8 与请求确认标志、完整字节和 ACK 匹配绘制，之后执行原撤销清理。沿用双平台产品和 Desktop PR/Main CI，包括 locked Cargo 测试与 `python tools/desktop/verify_status.py`。尚未本地执行 Cargo。
- 普通产品文本入口继续关闭。后续单独推进输入法和快捷键、CLI、正式前台入口及实机验收。固定 P02 #249 不变。

## 63. P03.04C1c 实际门禁及 C1d 输入法与发送快捷键（2026-12-27）

[PR #160](https://github.com/valuetodays/lanlink/pull/160) 精确头 `228e1c33b59d54042ee6aa49c1d49f611b93cfb2` 的 [PR 产品 #460](https://github.com/valuetodays/lanlink/actions/runs/51973438198)、[Desktop #172](https://github.com/valuetodays/lanlink/actions/runs/51973438189) 均通过。合并提交 `45ab1e35b5ab21d8c275b4bce0557e4f7cdb2def` 的独立 [Main 产品 #461](https://github.com/valuetodays/lanlink/actions/runs/51974010004)、[Desktop #173](https://github.com/valuetodays/lanlink/actions/runs/51974010013) 均通过。两轮各四项作业成功。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | E3c1 进程 | Desktop 常规 | C1c 新增（含于常规） |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 186/186 | 36/36 | 68 passed / 3 ignored | 76 passed / 2 ignored | 4/4 | 65/65 | 6/6 |
| Ubuntu 22.04 | 187/187 | 32/32 | 77 passed / 4 ignored | 70 passed / 2 ignored | 4/4 | 65 passed / 1 ignored | 6/6 |

Ubuntu Desktop 的独立隔离专项 1/1 通过，Main 控制器耗时 2.369 秒。验证了实际点击发送、UTF-8 线报文 4、ACK 匹配绘制和原 C1b2 接收、撤销、端口与编号恢复。Linux 实际窗口和双平台 watch、live 探针通过。Windows D2c 拒绝通过，私网正例仍 BLOCKED。

### C1d 实施范围

- 按 [Desktop 计划 C04](25-parallel-development-and-desktop-plan.md)，当前会话编辑框获得焦点时，Enter 请求发送，Shift+Enter 换行。按住 Enter 重复事件或其他组合键不触发发送。按钮和快捷键共用 C1c 的目标、订阅、权限与单一在途限制，未满足条件不缓存发送意图。启动成功清空草稿与撤销记录，焦点留在编辑框。
- 输入法预编辑单独显示，未确认内容不进入正文和编辑撤销记录。只把确认的文字作为编辑交给原有校验，取消时保留原选区内容。组合期间及收到输入法事件的整帧禁用发送，确认与 Enter 同帧时不依赖两者顺序。失焦或换人清除预编辑。
- 增加五项 egui 输入测试，扩展 Ubuntu 隔离专项，在按钮发送 4 之后，模拟中文选词确认、换行和独立 Enter，核对第二条报文 5 的完整多行 UTF-8、ACK 及撤销。继续通过双平台产品、Desktop PR/Main CI 和 `python tools/desktop/verify_status.py` 验证，未在本地运行 Cargo。
- 测试使用合成 egui 事件。Windows 与 Ubuntu 系统输入法、中文字体、实际候选窗口和跨机收发仍需实机验收。普通产品文本入口保持关闭，C2 CLI、D 正式前台另行分批，P02 固定 #249 及实机遗留不变。

## 64. P03.04C1d 实际门禁与 C2 CLI 分批计划（2026-12-27）

[PR #161](https://github.com/valuetodays/lanlink/pull/161) 精确头 `58342d30683370787c386bc247903ae21f34c5f6` 的 [产品 #462](https://github.com/valuetodays/lanlink/actions/runs/51975182782)、[Desktop #174](https://github.com/valuetodays/lanlink/actions/runs/51975182768) 均通过。合并提交 `5ca289c5a3b85efb9a6860f73aafe916a7bec929` 独立 [Main 产品 #463](https://github.com/valuetodays/lanlink/actions/runs/51975734395)、[Desktop #175](https://github.com/valuetodays/lanlink/actions/runs/51975734337) 均通过。两轮各四项作业成功。以下取自 Main 作业日志。

| 平台 | Core | IPC client | Daemon 常规 unit | Network 常规 | Desktop 常规 | C1d 新增（含于常规） |
| --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 186/186 | 36/36 | 68 passed / 3 ignored | 76 passed / 2 ignored | 70/70 | 5/5 |
| Ubuntu 22.04 | 187/187 | 32/32 | 77 passed / 4 ignored | 70 passed / 2 ignored | 70 passed / 1 ignored | 5/5 |

Ubuntu Desktop 隔离专项单独 1/1，控制器 2.519 秒。日志核对按钮发送 4、中文合成确认、Shift+Enter 换行、独立 Enter 发送多行 UTF-8 报文 5、ACK 匹配、对端退出撤销、排除链路静默、端口释放和持久编号恢复至 4097。合成事件不能代替两平台实际输入法、字体、候选窗口或跨机收发。Windows D2c 私网正例仍 BLOCKED。P02.07B3、普通账户、真实断链及飞秋继续保留固定候选 #249（51605936870，`e1ccdec2707f083abcad0da9c7c93197f1a58e8f`）。实机前重新确认拓扑。

### C2 分批范围与门禁

1. C2a 只读 textstatus、显式 listentext / receivetext。复用原生 typed client、订阅中断与错误码，状态查询不取候选。仅显式接收可请求已有 Pending 候选号。普通 listen / receive 不变。只接收本次订阅的新入站消息，终态不能消耗单次接收或延长等待。
2. C2b sendtext。目标使用 users 快照的完整 PeerKey，要求已有 Active 会话并显式订阅观察终态，单次提交。区分未受理、已受理、ACK 匹配、明确未提交、结果未知。按 session 和 sequence 关联，超时、断线、撤销及遗漏不重发。ACK 不证明身份、已读或送达。
3. C2c 用实际 CLI、隔离 Daemon 进程和原生 UDP 验证上述接口、JSON/JSONL、退出码、异常及释放。CLI 不绑定 UDP，不管理持久编号，不记录正文。Windows 无私网条件时仅记录实测范围。

每批以双平台产品及 Desktop PR、独立 Main CI 为门禁，归档真实日志。仅 C2 通过后再评审 §42.2 的 D。普通产品文本继续关闭，不启用旧身份迁移。

## 65. P03.04C2a 实际门禁与 C2b 指定设备发送（2026-12-27）

[PR #162](https://github.com/valuetodays/lanlink/pull/162) 精确头 `54c8a4ec9d4e41460e9bdfa5a0b6625d7c0b7238` 的 [产品 #464](https://github.com/valuetodays/lanlink/actions/runs/51977376067)、[Desktop #176](https://github.com/valuetodays/lanlink/actions/runs/51977376099) 均通过。合并提交 `5599d2e9f397d707588954a17dcf1e328ab981d4` 的独立 Main [产品 #465](https://github.com/valuetodays/lanlink/actions/runs/51977945633)、[Desktop #177](https://github.com/valuetodays/lanlink/actions/runs/51977945639) 均通过。两轮各四项作业成功。Main 日志中 Windows Server 2022 / Ubuntu 22.04 的 CLI 单测各 18/18，Core 186/186、187/187，IPC client 36/36、32/32。Daemon 常规 68、77 通过，分别 3、4 项 ignored。Network 常规 76、70 通过，各 2 项 ignored。Desktop 常规各 70/70，Ubuntu 另有 1 项 ignored 隔离专项独立通过。

新增四项 CLI 单测覆盖独立命令与参数、仅 Pending 取候选、无损 session、收件过滤及多行转义。PR 和 Main 均保留原 CLI、普通订阅和 Desktop 隔离回归。C2a 尚无实际 CLI 激活正例，交 C2c 单独取证。

### C2b 范围

- 显式 --subscribe 与 --stdin，先校验有界 UTF-8，再查 Active 与当前在线设备完整键。只监听已有会话，不取候选。Daemon 在实际排队时重新授权。只提交一次，请求 ACK；发送前建立专用订阅，因此先到的终态由已有有界流承接。其他消息不输出，不改变绝对等待期限。
- 受理响应携带的 MessageId 是唯一关联依据。受理后按 Core SEND_DEADLINE 等待匹配终态。失去响应保守报告未知，丢失事件、超时、断流或取消不推断送达，不重发。机器输出与退出码见 README。测试含 stdin、精确目标、终态和异常表。
- 计划以双平台产品、Desktop 的 PR 和 Main 门禁核查。C2c 仍须验证实际进程。普通启动关闭，Windows D2c 正例、实机及固定 #249 不变。

## 66. P03.04C2b 实际门禁与 C2c 隔离进程验证（2026-12-27）

[PR #163](https://github.com/valuetodays/lanlink/pull/163) 精确头 `3ba9c5055190b4f0a45df248d2d25755f764e6c6` 的 [产品 #466](https://github.com/valuetodays/lanlink/actions/runs/51978491524)、[Desktop #178](https://github.com/valuetodays/lanlink/actions/runs/51978491536) 均通过。合并提交 `697b2dd018b3d7419c3d18bbd3fd4e1f1b374235` 的独立 Main [产品 #467](https://github.com/valuetodays/lanlink/actions/runs/51979006359)、[Desktop #179](https://github.com/valuetodays/lanlink/actions/runs/51979006361) 均通过。两轮各四项作业成功。Main 日志中 Windows Server 2022 / Ubuntu 22.04 的 CLI 单测各 23/23，Core 186/186、187/187，IPC client 36/36、32/32。Daemon 常规 68、77 通过，分别 3、4 项 ignored。Network 常规 76、70 通过，各 2 项 ignored。Desktop 常规各 70/70，Ubuntu 另有 1 项 ignored 隔离专项独立通过。

C2b 新增五项单测覆盖强制显式订阅与 stdin、8192 字节与非法输入、完整在线键、跨会话及非终态过滤、受理后断流、超时、取消和未知结果。普通 Daemon 文本仍关闭。

### C2c 验证设计

- 双平台产品 CI 的 python tools/p01-03/verify-cli-lifecycle.py 运行实际 Release CLI 与普通 Daemon，分别检查未启动、禁用、两种订阅拒绝、状态保持和正常停止。
- Ubuntu Desktop 工作流在 locked Release 构建后由 python tools/desktop/verify_status.py 启动独立 CLI 专项。使用同一轮实际 Release CLI 和 Daemon 测试程序，先要求私有 user/net/mount namespace、新建 tmpfs、无默认路由与双 veth，再开放隔离 v1 端点和临时 journal。独立于原 Desktop 专项。
- 检查 Pending 发送拒绝、显式订阅、授权入站与线 ACK、无重放超时、错误目标拒绝、多行 UTF-8 报文及 ACK、撤销断流、本机 stop、排除链路、日志隐私、端口释放和持久编号。只使用合成数据。Windows 不用 Linux 结果代替正例。
- 本批不开放产品前台。等待双平台 PR 和独立 Main 的实际结果。P02 #249 与所有实机遗留不变。

## 67. P03.04C2c 实际门禁与 D 前台入口评审（2026-12-27）

[PR #164](https://github.com/valuetodays/lanlink/pull/164) 精确头 `199a807a692065117afe9fb1b7c2026ad12cbaef` 的 [产品 #468](https://github.com/valuetodays/lanlink/actions/runs/51979608198)、[Desktop #180](https://github.com/valuetodays/lanlink/actions/runs/51979608215) 均通过。合并提交 `c8e041050ad34503bed8960d04b999a8aef82dd8` 的独立 Main [产品 #469](https://github.com/valuetodays/lanlink/actions/runs/51980149892)、[Desktop #181](https://github.com/valuetodays/lanlink/actions/runs/51980149941) 均通过。两轮各四项作业成功。Main 日志中 Windows Server 2022 / Ubuntu 22.04 的 CLI 单测各 23/23，Core 186/186、187/187，IPC client 36/36、32/32。Daemon 常规 68、77 通过，分别 3、4 项 ignored。Network 常规 76、70 通过，各 2 项 ignored。Desktop 常规各 70/70，Ubuntu 另有 1 项 ignored 隔离专项独立通过。

两平台实际 CLI 均验证 Daemon 未启动、默认 disabled、单次和持续订阅拒绝、状态不变。Ubuntu 私有 CLI 控制器 PR 3.973 秒、Main 4.024 秒，均验证 Pending 发送拒绝、显式订阅激活、入站 201 与 ACK 3、仅新消息及超时、完整目标与错键拒绝、多行 UTF-8 4 与 ACK 匹配、对端退出后断流、日志隐私、端口释放及编号 4097。该项使用 Release CLI 与独立 Daemon 测试进程。C2 的自动化范围通过。

### D 决策与边界

- 仅 Linux 正式前台使用 --text。Windows D2c 私有网络正例仍受阻，保持参数层拒绝，不提供绕过开关。保留两平台 --text-candidate 拒绝及原诊断测试，不能以测试消费者接入产品。未启用时、后台、仅发现及维护模式无变化。
- 复用严格配置解析和持久绑定。三个显式确认、精确网卡与 IPv4/前缀、专用本机别名和至少一个完整对端缺一不可。有效命令才获取 v1 本机所有权，验证当前系统账户固定历史目录，恢复持久号段后绑定。禁止自动创建、修复、迁移或回退。日志只记固定生命周期标签。
- READY 仅表示本机入口就绪。复用 TextService 的 Pending、首次订阅确认、新鲜授权复核及 Active。最后消费者丢失、撤销或故障后不重新激活，Closed 仍可本机查询和 stop。客户端没有独立 UDP 所有权。
- 双平台产品新增实际 binary 拒绝测试。Ubuntu Desktop CI 将以 Release Daemon 与 CLI 在全新私有 user/net/mount 及 tmpfs 内测试，进程在临时根目录内按账号解析专用 home，不能触及用户编号。覆盖无历史拒绝、人工初始化、独占、收发、撤销、重启与单次接收。真实网络、系统输入法、飞秋及 P02 #249 验收不在本批。

## 68. P03.04D Linux 前台入口实际证据与本轮交接（2026-12-27）

[PR #165](https://github.com/valuetodays/lanlink/pull/165) 精确头 `9e00978a6151891fce717f3348f4683a2e34f177` 的 [产品 #470](https://github.com/valuetodays/lanlink/actions/runs/51981076758)、[Desktop #182](https://github.com/valuetodays/lanlink/actions/runs/51981076772) 均通过。合并提交 `5be0495575ff232dc969f3106d5e214e2ab2f19b` 的独立 Main [产品 #471](https://github.com/valuetodays/lanlink/actions/runs/51981631593)、[Desktop #183](https://github.com/valuetodays/lanlink/actions/runs/51981631575) 均通过。两轮各四项作业成功。Main 日志中 Windows Server 2022 / Ubuntu 22.04 的 CLI 单测各 23/23，Core 186/186、187/187，IPC client 36/36、32/32。Daemon 常规 68、77 通过，分别 3、4 项 ignored。Network 常规 76、70 通过，各 2 项 ignored。Desktop 常规各 70/70，Ubuntu 另有 1 项 ignored 隔离专项独立通过。

| 额外门禁 | PR | 独立 Main |
| --- | --- | --- |
| 实际 Daemon 参数拒绝测试，Windows / Ubuntu | 各 5/5 | 各 5/5 |
| Ubuntu Desktop 原有隔离控制器 | 2.620 秒 | 2.622 秒 |
| Ubuntu Release CLI 与 Daemon 测试进程 | 4.073 秒 | 4.023 秒 |
| Ubuntu 正式 Release CLI 与正式 Release Daemon | 6.229 秒 | 6.181 秒 |

实际日志见 [Main Ubuntu 产品](https://github.com/valuetodays/lanlink/actions/runs/51981631593/job/160719225008)、[Windows 产品](https://github.com/valuetodays/lanlink/actions/runs/51981631593/job/160719225253)、[Ubuntu Desktop](https://github.com/valuetodays/lanlink/actions/runs/51981631575/job/160719224991)、[Windows Desktop](https://github.com/valuetodays/lanlink/actions/runs/51981631575/job/160719224714)。表中耗时来自各自隔离控制器，均 exit=0，不能用来推算 LAN 延迟。

- 两平台均验证普通启动 disabled、文本订阅拒绝、旧测试候选拒绝、缺少确认、重复目标、后台模式拒绝。Windows 进一步验证完整 --text 也在参数层拒绝，D2c 私网正例继续 BLOCKED。
- 在 Ubuntu CI 专用运行器，工作流完成 workspace 与 Desktop 的 locked 构建后执行 `python tools/desktop/verify_status.py`。D 专项仅在隔离命名空间的私有 tmpfs 内构造临时系统账户目录。无历史启动拒绝且不隐式建档或发包，显式初始化成功、再次初始化拒绝，运行期间其他维护进程不能抢占编号。
- 正式二进制经原生 IPC 和双 veth 实测发现、订阅、入站、线 ACK 3、错误目标拒绝、UTF-8 4、匹配 ACK、撤销后断流、stop、日志隐私及端口释放。使用同一临时账户重启，首号 4097，仍为 Pending。单次接收显式激活后核对 ACK 4099、正文、最后订阅退出后 Closed、本机 stop、编号检查及端口释放。排除链路保持静默。没有使用用户真实编号或网络。
- 当前范围为 C2 自动化与 D 的 Linux 受控入口。Windows D2c、系统输入法/字体/候选窗口、GUI/CLI 跨设备真实收发和飞秋待验收。ACK 匹配不提供认证、送达或已读保证。P02.07B3、普通账户与真实断链待集中验收，固定 #249 不变。届时先确认授权拓扑，重新枚举 IP 与接口，提供 Git Bash 单行命令和预计耗时。本轮未开展 P03.05 或后续阶段，P02、P03 均保持开放。
