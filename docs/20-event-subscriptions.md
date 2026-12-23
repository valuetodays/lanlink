# 20 · P01.04 合成事件、订阅与接收

状态：A Core 已通过双平台 CI；B1/B2 Linux/Windows 订阅输送已通过实际进程 CI；C 已通过双平台 CI；P01.03 已通过双平台 CI。基线 main `39776c999c5cd1fa38ccd174991f77587eeec45c` [CI #81](https://github.com/valuetodays/lanlink/actions/runs/51107694950)。

## 增量顺序

| ID | 交付 | 验收 |
| --- | --- | --- |
| P01.04A（CI verified） | Core v1 订阅 ACK、合成事件 codec 与有界 fan-out | 正常、非法帧、独立 FIFO、订阅上限、字节/数量上限、溢出隔离、取消回收单测 |
| P01.04B1（Linux CI verified） | Linux Daemon 多连接/订阅输送及取消 | 原生 IPC、控制连接可用、慢/断连、停止收敛 |
| P01.04B2（Windows CI verified） | Windows Daemon 对等能力 | 同一权限策略、首实例所有权、多实例、取消及真实进程回归 |
| P01.04C（CI verified） | IPC client + CLI listen/receive | 双语法、JSONL/JSON、等待超时、Ctrl+C、独立订阅及日志隔离 |

A 不改变实际 Daemon/CLI 行为，仍不公开 listen/receive。B 具体拆分以代码验证调整；不引入新运行时或第三方依赖。P01.05 仍保留综合并发/权限、分发；P01.06 实机验收。

## 事件语义及协议

- 复用 [本机 IPC v1](17-local-ipc-contract.md) 4 字节大端长度前缀、65536 payload 上限、严格版本与对象规则，不改变 status/stop。
- 连接完成 OS 身份校验后发送一个 `subscribe` 请求，params 为空对象。服务端注册订阅，先写 ACK，再写事件。订阅的起始点为服务端注册时；ACK 之前已入该订阅队列的新事件在 ACK 后可见，不发送历史。未来 listen/receive 使用同一 subscribe，receive 在第一个事件后退出、等待超时由 client 实施。CLI 具体选项/输出见末尾 C 实现。
- 各订阅广播同一个事件的 event_id，subscription_id 每个订阅独立，单订阅 FIFO；ID 为 daemon 实例内单调编号（s-1、e-1），不承诺跨重启唯一、持久化、离线补发、游标、网络 ACK 或 exactly-once。P01 不提供 inbox；真实消息、持久化、重连补发留后续产品阶段。
- 仅支持合成 `fixture.message` 类型，data.text UTF-8 最多 8192 字节（不是字符数，允许 JSON 转义；最坏扩展仍小于帧上限）；后续产品事件用显式 schema，不接收任意 JSON 对象。只使用合成数据；不默认将 event 正文写入日志。
- 成功 ACK 与生命周期 result 区分；失败沿用固定 error.code。已 ACK 的订阅发生溢出时使用同一 request_id 的失败 response 作为终止帧（不允许第二次成功 ACK），然后关闭；若终止帧无法有界送达则明确断连，不能静默漏掉事件继续订阅。B/C 实现输送/处理；A 只返回队列终态。无法解码、未知版本、关联 ID 不匹配均拒绝。

```json
{"v":1,"kind":"request","request_id":"r-1","method":"subscribe","params":{}}
{"v":1,"kind":"response","request_id":"r-1","ok":true,"result":{"subscription_id":"s-1"}}
{"v":1,"kind":"event","subscription_id":"s-1","event_id":"e-1","type":"fixture.message","data":{"text":"synthetic"}}
{"v":1,"kind":"response","request_id":"r-1","ok":false,"error":{"code":"SUBSCRIPTION_OVERFLOW"}}
```

## 有界队列（A）

- Core 单所有者 Hub，无 IO/线程/等待。最多 31 个订阅，为 32 个连接目标保留至少一个控制连接；B 还须独立限制实际连接/在途帧，不以 Core 数量等同 OS 连接限制。
- 每订阅最多 64 个待发事件、1 MiB 已编码帧字节（含 4 字节长度头）。单次 publish 先校验输入、暂存至多 31 个 payload 再广播，不会因某个慢订阅而等待；每个订阅单独核算。超过任一限制，清空该订阅队列并置永久 overflow 终态（SUBSCRIPTION_OVERFLOW）；其他订阅继续。连接结束时 unsubscribe 释放容量；重连得到新的订阅且不回放。pop 只移除一个 payload，B 只能另持至多一个受限在途帧，不能累积未发送的 pop；队列限制不代表实际 RSS 上限。
- ID 计数 checked_add，耗尽明确 RESOURCE_LIMIT，不回绕。无订阅时发布不保存历史。编解码复用 ipc 私有严格对象、版本、identifier、编码限制；无 unsafe、无新增依赖。
- A 测试：`cargo test -p lanlink-core --locked` 与现有全工作区双平台门禁。未接通 Daemon，不代表真实订阅、慢连接取消、CLI 接收或目标机验收通过。


## A 验收证据（2026-12-23）

[PR #24](https://github.com/valuetodays/lanlink/pull/24)，代码 head `a9c61b53c647b91fd1e6615393e9fdb64b44f24a`，[CI #83](https://github.com/valuetodays/lanlink/actions/runs/51212803913) 两个必需 job success（Rust 1.100.1）。

| 检查 | Ubuntu 22.04 x64 | Windows Server 2022 x64 |
| --- | --- | --- |
| 新 subscription codec 单测 | 4/4 | 4/4 |
| 新 queue / fan-out 单测 | 4/4 | 4/4 |
| Core 全部单测 | 24/24，2.01s | 24/24，2.01s |
| Rustfmt、严格 Clippy、locked build/test、P00 与 P01.01–.03 实际进程及产物回归 | PASS | PASS |

CI #82 因 rustfmt 差异失败，修正格式后 #83 两平台通过；不跳过门禁。Core 单测时间来自完整 suite，并非事件传输延迟或性能基准。仅 Core 已验证，未验证 IPC 多连接、实际事件接收、取消、CLI listen/receive 或真实 LAN。最终文档 head 与 main CI 见 PR #24 验收评论。下一步 B1 Linux Daemon 多连接与订阅输送。


## B1 Linux 多连接与订阅输送（Linux CI verified）

- 沿用 P01.02 的同 UID 原生 Unix socket 与所有权锁，不改变端点、权限、陈旧 socket 处理或客户端验证。Linux 使用单线程非阻塞连接状态机（apps/daemon/src/session.rs），每轮最多 32 个接入尝试、32 个活跃连接，单连接每轮最多 4 次状态推进、最多一个事件写出。不存在按连接无限创建线程、等待同步读写或一次清空整个队列；外层 50ms 轮询。Windows 仍保留既有生命周期处理，B2 再接入同等能力。
- 每连接一个请求，头与 body 逐步接收，长度先校验再分配；接受连接时开始 5s 绝对期限，覆盖原始请求和 ACK/控制回复；部分读写不延长期限。事件独立 5s 写期限。出现坏帧、断连、额外订阅输入、IO 错误或超期只结束对应连接。Linux 完整写入 stop 回复后才请求 Daemon 停止；退出关闭全部连接及监听后释放所有权。保留 31 订阅容量，剩余 1 个活跃连接可用于控制（若同用户非订阅连接占满 32 个，新的连接仍受内核 backlog 与客户端超时约束，并非抗同 UID 恶意耗尽保证）。
- 注册订阅先写 ACK，再每轮从 Hub pop 最多一个 payload；每连接仅持一个待写帧。慢连接无法推进时继续服务其他连接；队列溢出在当前在途帧发送完后发终止错误，若写超时则断开；退出或 EOF 回收对应订阅。订阅是单请求、后续接收专用连接，客户端不能提前 half-close 写端，额外输入或 EOF 意味着取消。没有历史回放。
- 合成事件源仅在专用测试环境变量 LANLINK_TEST_FIXTURE_EVENTS=1 明确启用时产生固定 synthetic-fixture 正文（约 7 KiB），间隔至少 50ms，不追补错过的 tick；正常模式不会生成模拟消息。不开放外部 publish 接口、不写事件正文入文件日志。B2/C 可沿用同一测试源约定；该开关不是正式消息功能。
- 新增专用 CI gate：隔离 Linux 用户，实际 Release daemon，Python 原生 AF_UNIX、严格分帧。验证默认无合成事件、31 订阅及第 32 个订阅拒绝、容量释放、部分帧/慢订阅与 status/stop 隔离、两个实际订阅者同事件 ID、快速订阅者连续序号、慢订阅者终止、重连与退出、文件日志隐私。完整双平台工作区 CI 与既有进程测试仍执行；Windows 订阅未实施。运行（仅授权隔离环境）：`cargo build --workspace --release --locked` 后 `python tools/p01-04/verify-linux-subscriptions.py`。


### B1 验收证据（2026-12-23）

[PR #25](https://github.com/valuetodays/lanlink/pull/25) 代码 head `a93b26e987f4a221122e2f33e12cc30a470e771c`，[CI #87](https://github.com/valuetodays/lanlink/actions/runs/51214859651) 两个必需 job success（Rust 1.100.1）。

| 检查 | 实际结果 |
| --- | --- |
| Ubuntu 22.04 x64 实际 Release daemon 订阅专项 | PASS；UTC 01:06:47.634542–01:06:56.296492；8.662s；exit=0 |
| Linux 容量与控制 | 无默认合成事件、31 订阅、资源上限拒绝、释放重用、部分请求不阻塞 status、活跃时 stop PASS |
| Linux 真实流 | 双订阅同 event ID、快连接连续 120 条事件、慢连接终止、重连及活跃 stop PASS |
| 文件日志 | 两次正常 stop、合成正文及完整日志路径不泄漏 PASS |
| 双平台门禁 | Rustfmt、严格 Clippy、locked build/test、P00/P01.01–.03 进程及产物回归 PASS；Windows 尚无订阅输送 |

#86 因 Rustfmt 差异失败，修正后 #87 通过。慢订阅专项断言接受显式 SUBSCRIPTION_OVERFLOW 或断开（未单独记录此次实际终止类型）；Core 单测继续证明队列溢出稳定错误码。8.662s 为整套 fixture 耗时，非延迟/吞吐基准。未验收 32 个恶意同 UID stalled 连接抗耗尽、Windows 事件、多订阅 CLI、目标用户机器或真实 LAN。最终文档 head、main CI 见 PR #25 验收评论。下一步 B2 Windows 多连接/订阅输送。


## B2 Windows 多连接与订阅输送（Windows CI verified）

- 保留当前 SID 的本地命名管道、显式 owner/DACL、NETWORK 拒绝、PIPE_REJECT_REMOTE_CLIENTS、最小客户端权限及 owner 校验。首次创建仍使用 FILE_FLAG_FIRST_PIPE_INSTANCE；其余 31 个实例由已经持有首实例的服务创建（全部 maxInstances=32）。32 个实例固定持有并复用、退出统一释放，未引入新 crate 或运行时；现有 DACL/权限负例持续执行。并非抗同 SID 或管理员恶意占满保证。
- 将 B1 的 Session 抽象为共享 Transport，继承 5s 绝对请求/ACK 与独立事件写入期限、最多 31 订阅、逐连接有界状态迁移、队列溢出/断连行为。Windows 单线程轮询 10ms（Linux 保持 50ms），合成源仍至少 50ms 一条、默认关闭。Windows 每实例最多一个在途读与写，OVERLAPPED/event 与私有堆缓冲区均保留至实际完成；取消使用 CancelIoEx 并 GetOverlappedResult 收割完成后再释放内存或复用实例。取消完成的内核等待不是硬实时保证，P01.05 仍需压力与资源测量。
- Windows 发完普通/终止回复后，使用剩余帧期限等待读端关闭或异常；不调用可能无限阻塞的 FlushFileBuffers。DisconnectNamedPipe 会丢弃未读缓冲数据，故正常客户端先读完整回复再关闭；超时/异常才断开复用。stop 回复完整写出后走相同有界收尾，然后退出；其他订阅仍能并行推进。Windows 只对实际服务端传输接通，正式 client/CLI listen/receive 未开放。
- 依据 Microsoft 官方文档（2026-12-23 查阅）：[CancelIoEx](https://learn.microsoft.com/windows/win32/fileio/cancelioex-func)、[ReadFile](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-readfile)、[DisconnectNamedPipe](https://learn.microsoft.com/windows/win32/api/namedpipeapi/nf-namedpipeapi-disconnectnamedpipe)；取消请求不等于已经完成，缓冲区与 OVERLAPPED 不得提前释放；断开会丢弃未读数据。
- 新 gate（仅授权可丢弃 Windows CI 用户）：`cargo build --workspace --release --locked` 后 `python tools/p01-04/verify-windows-subscriptions.py`。Python ctypes 使用本机最小权限管道、PeekNamedPipe 和有界等待，实际 Release daemon 测试 31 个唯一订阅、32nd 订阅 RESOURCE_LIMIT、33rd OS 连接 busy、默认无 fixture、额外订阅输入拒绝、容量释放、部分请求隔离、双订阅同 event ID、快速订阅连续 120 条、慢订阅终止、重连及活跃时 stop、正常生命周期日志和正文隐私。Python 测试客户端不是正式 client；仍运行 P01.01–.03 的权限及 client 回归。

### B2 验收证据（2026-12-23）

[PR #26](https://github.com/valuetodays/lanlink/pull/26) 代码 head `2084034c9f67e9827305dc0ce65adb0479a3fa1b`，[CI #90](https://github.com/valuetodays/lanlink/actions/runs/51225651795) 两个必需 job success（Rust 1.100.1）。

| 检查 | 实际结果 |
| --- | --- |
| Windows Server 2022 x64 实际 Release daemon 订阅专项 | PASS；UTC 02:13:35.484246–02:13:43.065794；7.578s；exit=0 |
| Windows 容量、额外输入、部分请求隔离、fan-out、重连、active stop | PASS；慢订阅实际终止为 disconnect |
| Ubuntu 22.04 x64 实际 Release daemon 订阅回归 | PASS；UTC 02:12:57.272121–02:13:05.940407；8.668s；exit=0 |
| 两平台日志、工作区格式/Clippy/locked build/test、P00/P01.01–.03 进程及产物门禁 | PASS |

耗时为整套专项，不是吞吐/延迟指标；Windows 只观察到 disconnect，不推断实际触发原因为 overflow 或写超时，队列稳定错误码由 Core 单测覆盖。未验证真实目标机、不同 Windows 账户或远端负例、硬实时取消/压力资源上限、正式订阅 client、CLI listen/receive 或真实 LAN。最终文档 head 和独立 main CI 见 PR #26 验收评论。下一步 P01.04C。


## C 正式订阅客户端与 CLI（CI verified）

- 在 lanlink-ipc 中复用现有连接认证及 v1 codec，专用连接一次 subscribe、严格关联 ACK / event / terminal response。不会自动启动、重连、补发或发送 stop。
- `lanlink /listen` / `lanlink listen` 持续等待；`--jsonl`、`--json` 或 `/json` 每事件输出一个紧凑 JSON 对象及换行，无 ACK 或日志混入 stdout。
- `lanlink /receive /timeout:30` / `lanlink receive --timeout 30`：默认 30 秒，允许 1–86400 整数秒，等待从订阅 ACK 后开始；返回首个新事件后关闭连接。可附 `--json` 或 `/json`。默认文本每行一事件，控制字符按 Rust escape_debug 转义。无历史。
- 建连 3s、ACK 交换 5s；listen 空闲等待不限时，收到首字节后整帧 5s 绝对期限，receive 同时受剩余等待预算约束。只保留一帧，不设额外无界缓存。关闭连接由 daemon 回收订阅。
- 退出码沿用 P01.03：0 成功接收（receive），2 参数错误，5 TIMEOUT，11 SUBSCRIPTION_OVERFLOW；新增 12 DISCONNECTED（EOF/连接中断）、130 CANCELLED（Ctrl+C），不改变 IPC wire error 集合。错误输出 stderr；机器格式使用固定 JSON error，复用文件日志记录命令结果/耗时，不记录正文。
- CLI 专用 Ctrl+C handler 只设置原子标记；Linux 非阻塞读写、Windows overlapped 取消并等待完成；不终止 daemon。建连仍受 3s 期限约束。若 stdout 消费者阻塞，CLI 写入本身可能等待；不宣称任意 stdout 下有硬实时取消。
- 验证：严格格式/Clippy、工作区单元及集成、双平台 Release 真实进程 gate（tools/p01-04/verify-cli-subscriptions.py），覆盖参数、空闲超时、断连、并行 fan-out、格式、Ctrl+C、容量恢复及日志隐私；终止帧关联及 overflow 退出码另有单测，服务端慢消费者测试继续保留。目标机验收及进一步权限/并发在 P01.05/.06；不提前实现真实 LAN 或 GUI。


### C 验收证据（2026-12-23）

[PR #27](https://github.com/valuetodays/lanlink/pull/27)，代码 head `906ce497d5efe892c1cfb00b82bac26441265724`，[CI #95](https://github.com/valuetodays/lanlink/actions/runs/51236224848) Windows Server 2022 x64、Ubuntu 22.04 x64 两个必需 job success（Rust 1.100.1）。

| 验证 | Ubuntu | Windows |
| --- | --- | --- |
| rustfmt、严格 Clippy、locked check/build/test、历史 P00/P01 回归 | PASS | PASS |
| CLI 订阅解析、输出与终止码单测；IPC codec 关联、断连及取消单测 | PASS | PASS |
| Release CLI + Daemon 实际进程 gate | PASS（4.495s） | PASS（4.031s） |

实际进程 gate 输出（UTC）：

```text
Windows
2026-12-23T03:19:36.6868098Z [START] 2026-12-23T03:19:36.672647+00:00
2026-12-23T03:19:40.7112530Z [PASS] no daemon, invalid arguments, idle timeout, disconnect
2026-12-23T03:19:40.7112938Z [PASS] concurrent CLI fan-out, JSON/JSONL/text, Ctrl+C, capacity recovery
2026-12-23T03:19:40.7113234Z [PASS] file logs and body privacy
2026-12-23T03:19:40.7113483Z [END] 2026-12-23T03:19:40.705640+00:00 elapsed=4.031s exit=0
Ubuntu
2026-12-23T03:18:57.8006799Z [START] 2026-12-23T03:18:57.800554+00:00
2026-12-23T03:19:02.2955850Z [PASS] no daemon, invalid arguments, idle timeout, disconnect
2026-12-23T03:19:02.2956941Z [PASS] concurrent CLI fan-out, JSON/JSONL/text, Ctrl+C, capacity recovery
2026-12-23T03:19:02.2957595Z [PASS] file logs and body privacy
2026-12-23T03:19:02.2958125Z [END] 2026-12-23T03:19:02.295431+00:00 elapsed=4.495s exit=0
```

CI #93 rustfmt 模块顺序失败，修正后 #94 Ubuntu 全绿但 Windows 私有控制台 Ctrl+C 空闲监听超时。CLI 显式清除继承的忽略 Ctrl+C 属性（[SetConsoleCtrlHandler](https://learn.microsoft.com/en-us/windows/console/setconsolectrlhandler)），保留真正的 CTRL_C_EVENT 测试，#95 双平台通过；没有降级为 kill 测试或跳过失败。测试耗时为 suite 耗时，不代表事件传输性能。溢出终止在客户端单测和既有真实 daemon 慢消费者 gate 有证据，未强制真实 CLI 产生 overflow。接收等待期间可取消，stdout 阻塞下的硬实时取消不作保证。当前仍是本机合成事件，不代表真实 LAN、用户机验收或综合权限压力通过。

下一步 P01.05 综合并发、权限、异常恢复、CLI/Daemon 双 binary 产物追溯及下载验证；P01.06 用户集中 Windows/Linux 实机验收；P02 才进入真实局域网发现。最终 PR head 及独立 main CI 在 PR #27 验收评论记录。
