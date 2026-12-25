# 19 · P01.03 正式 IPC 与 CLI 生命周期

状态：P01.03A、B1、B2、C1、C2 代码已通过双平台 CI；下一步 P01.04。基线 main `ab14b6df932d5d787bd4b2b54f920c854c548462`（P01.02 双平台 CI #54 成功）。仅本机 IPC；不实现 LAN 消息、订阅、GUI 或系统服务安装。

## 分步实施

| 子任务 | 交付 | 验收 |
| --- | --- | --- |
| P01.03A | Core 中共享正式生命周期 codec 与 framing，Daemon 改用该 API | 严格 v1 请求/响应、分片、超界、版本、关联、重复字段、合法 JSON 转义；实际双平台 daemon |
| P01.03B1 | Linux 生产本机 IPC 客户端 | SO_PEERCRED、固定端点、连接 3s、交换 5s、状态/停止、拒绝和超时 |
| P01.03B2 | Windows 生产本机 IPC 客户端 | 已打开 handle 的 owner SID、最小权限和 Identification SQOS、连接 3s、交换 5s、不回退 TCP、状态/停止、拒绝和超时 |
| P01.03C1 | CLI status/stop | 双语法、停止收敛、状态、稳定退出码及文本/JSON、日志隔离、实际进程 |
| P01.03C2 | CLI start | 双语法、后台启动/就绪、重复启动、异常与既有命令回归 |

## A：协议与依赖

- 复用 [v1 契约](17-local-ipc-contract.md) 的 4 字节大端长度和 1–65536 字节 UTF-8 JSON。保留请求/响应字段及原有顺序编码（解析不依赖顺序）；合法 JSON 转义接收，例如 `st\u0061tus`；解码后 request_id/method 必须是 1–64 ASCII 字母/数字或 -/_。生命周期 params 仅允许空对象，后续方法以显式结构扩展。不接受非对象、重复/未知字段、额外尾随内容、无效 UTF-8、非法版本/kind、非整数版本、未知状态/错误码、响应 ID 不符，以及 ok 与 result/error 不一致或显式 null。坏帧、未知版本、未知 kind 不向对端发送响应；格式有效但 method 未知返回 UNKNOWN_METHOD。解析错误仅暴露固定字符串，不包含正文。
- 使用锁定 Serde 1.0.230、serde_json 1.0.157（raw_value，用于精确校验嵌套对象与缺失/显式 null），移除 B3 自写 JSON 子集 parser。已有 serde_core/serde_derive 版本保留；新增运行时依赖 serde、serde_json 及必要间接 itoa/memchr/zmij，不引入 IO runtime。通过 crates.io 官方索引核对版本/校验和；由于当前本机无 cargo，锁条目依据注册表元数据构造，由 CI cargo metadata --locked 及后续 locked 构建实际验证。
- 不使用 Value 默认对象映射覆盖重复键；顶层与嵌套用 deny_unknown_fields 的 typed struct，且预检查 JSON object，避免结构体数组表示；RawValue 保存字段存在性并再次严格解码。Core 不含 unsafe、OS API 或网络监听；共享 read_frame/write_frame 先校验长度再分配，完整读/写使用同一个单调截止，不因字节到达重置，超期后不接受迟到完成。连接预算提供共享常量但尚未应用到生产客户端，留 B。
- 保留 B3 的原生端点、权限、串行连接和成功写完 stop response 后退出策略；不承诺 32 并发、完整事件 schema、客户端或用户 CLI 已可用。未知版本对端关闭而非错误响应，作为兼容限制记录；B 根据实际响应/断连区分可辨错误，不虚构对端版本。
- 依据 [RFC 8259](https://www.rfc-editor.org/rfc/rfc8259)、[Serde container attributes](https://serde.rs/container-attrs.html)、[serde_json RawValue](https://docs.rs/serde_json/1.0.157/serde_json/value/struct.RawValue.html)、[crates.io index](https://github.com/rust-lang/crates.io-index)。Serde 是通用协议解析依赖而非 LAN 传输或 GUI 选型。

## 验证

`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`cargo test --workspace --all-targets --all-features --locked`；Linux/Windows 既有真实 Release Daemon 脚本扩充合法 JSON 转义、重复转义键、未知版本、错误 params 类型与后续状态请求成功。最终以 PR 双平台及 main CI 为准，未执行的测试不标已通过。

## A 验收证据（2026-12-22）

[PR #18](https://github.com/valuetodays/lanlink/pull/18) 代码 head `687570b5d315a87f38ec1b5e23769aa91a7cf08f`，[CI #56](https://github.com/valuetodays/lanlink/actions/runs/51077036413)，两个必需 job 均 success（Rust 1.100.1）。

| 检查 | Ubuntu 22.04 | Windows Server 2022 |
| --- | --- | --- |
| 新 IPC 单元测试 | 6/6 | 6/6 |
| Core 全部单元测试 | 16/16，2.00s | 16/16，2.01s |
| Daemon 单元测试 | 8/8，0.06s | 8/8，0.15s |
| 实际 Release Daemon 脚本 | elapsed=6s，exit=0 | elapsed=13.915s，exit=0 |
| 已有 P00、P01.01/02 回归及 Cargo.lock | PASS | PASS |

两个真实进程脚本均报告 JSON escapes, duplicate fields, version and object shape PASS，并真实 IPC stop/端点恢复 PASS。保留原有权限、重复启动、超界/停滞帧、未知方法、强杀恢复用例；单测还覆盖响应关联、互斥字段、64 KiB 分片及截断。旧 Daemon 专用解析测试迁移至 Core，故 Daemon 数量由 9 降为 8，并非删除该覆盖。初次 [CI #55](https://github.com/valuetodays/lanlink/actions/runs/51076860847) rustfmt 差异导致失败，修正后 #56 通过；锁文件通过 metadata --locked、locked Clippy/build/test 和工作区锁文件无更改检查。最终文档 head 与合并后 main CI 见 PR 验收评论。未验证生产客户端、CLI、用户实机或 LAN，下一步 P01.03B。

### A 的 main 后续门禁

P01.03A PR #18 双平台验收已通过并合并。旧 main CI #58 的 Windows 归档查询连续三次失败，见 [CI 修复记录](13-ci-quality-gate.md)；不将这些失败尝试标为通过。先完成 CI 稳定性修复且新 main 双平台全绿，再进入 P01.03B。此次不修改产品源代码。

[CI #59](https://github.com/valuetodays/lanlink/actions/runs/51081443089) 已实际验证归档修复的 PR 双平台成功；两个平台首次下载异常均在第二次尝试恢复。[main CI #61](https://github.com/valuetodays/lanlink/actions/runs/51082302306) 在 main 71b01bed1b4a671e4f9c220ed95bb95421253dc0 双平台成功，归档修复已验收，详见 [PR #19](https://github.com/valuetodays/lanlink/pull/19) 评论；B1 据此开始。

## B1：Linux 生产客户端（CI verified）

B 拆分为 B1 Linux + 共享客户端入口、B2 Windows；B2 完成后再开放 C CLI。新增非空 `crates/lanlink-ipc` 供未来 CLI/Desktop 复用，Core 仍无 unsafe；Linux daemon 复用该 crate 已有的原生端点校验、非阻塞 connect 和 SO_PEERCRED 封装（从 daemon 平移），不改变监听、锁、信号或服务协议。暂仅 Linux 导出 request API，不提供 Windows 假实现；B2 补齐 Windows。无新增第三方依赖。

- 固定当前 EUID 的 /tmp/lanlink-{uid}/v1.sock，客户端只读取元数据，不创建目录、不修改权限、不锁定或删除 socket。校验 root sticky /tmp、0700 当前 UID 目录、0600 单链接当前 UID socket，拒绝链接及其他文件类型。连接后、发送前校验内核 peer UID，无法确认即拒绝。信任边界仍为同 UID，不防同 UID 冒充或管理员。
- 每次 connect 创建 CLOEXEC 非阻塞 fd；EAGAIN/Interrupted 关闭 fd 后限时重试，连接总预算 3s，满 backlog 不挂死；其他失败不重试。依据 [connect(2)](https://man7.org/linux/man-pages/man2/connect.2.html) 与 [unix(7)](https://man7.org/linux/man-pages/man7/unix.7.html)。本地系统调用以可用本地 /tmp 为前提；不承诺异常内核或挂载卡死时的硬实时保证。
- 连接成功后一个绝对单调 5s deadline 覆盖完整请求写及响应读；每次新连接只发送一次，绝不自动重发 stop。关联 ID、版本和响应形状由 Core 校验；status 仅接受 running，stop 仅接受 stopping。stop 成功是响应，不代表已完成退出，C 再收敛。
- NOT_RUNNING：连接前缺失/拒绝连接；ACCESS_DENIED：权限、路径类型/模式、无法验证 peer；TIMEOUT：预算超期；INVALID_FRAME：畸形、截断、连接重置/断管或不符 ID/状态；UNSUPPORTED_VERSION：收到明确的不支持版本的响应（沉默断开无法推断版本）；其他本地 IO 错误 INTERNAL；合法服务端错误码原样返回。
- 测试：真实 native socket 缺失、陈旧、普通文件/符号链接/宽权限拒绝且不改动；已连接 fd UID 验证与不匹配；满 backlog 3s；沉默 peer 5s、截断、错误关联/版本/状态及服务端错误；无效 ID 在连接前拒绝。专用 CI 执行独立 Release daemon 的真正客户端 status/status/stop/退出/NOT_RUNNING（canonical 端点，因此该测试默认忽略，只在明确隔离账户执行，不允许误停用户运行中的 daemon）。既有跨 UID 拒绝、强杀恢复、IPC 权限和双平台门禁继续运行。用户实机验收留 P01.06。

验证命令：工作区 fmt/Clippy/test/locked；Linux 专用 gate `cargo test -p lanlink-daemon --release --locked --test ipc_client -- --ignored --nocapture`。实际结果如下。

### B1 验收证据（2026-12-22）

[PR #20](https://github.com/valuetodays/lanlink/pull/20) 代码 head 7d20945bd5f9fa86535fb29f256894afc67a7911，[CI #63](https://github.com/valuetodays/lanlink/actions/runs/51088063959) 两个必需 job success，Rust 1.100.1。

| 检查 | 实际结果 |
| --- | --- |
| Ubuntu 22.04 lanlink-ipc 单测 | 6 passed / 0 failed / 0 ignored，5.00s（并行执行，含真实满 backlog 3s 与沉默 peer 5s） |
| Ubuntu Release 实际 daemon | 1 passed / 0 failed / 0 ignored，0.22s；status/status/stop/退出/前后 NOT_RUNNING；客户端 fixture elapsed=223.862448ms；脚本 UTC 14:54:26–14:54:27，exit=0 |
| Ubuntu Core / Daemon 单测 | 16/16、8/8 |
| Windows Server 2022 Core / Daemon 单测 | 16/16、8/8；Linux 专用测试未运行且无 Windows 客户端实现 |
| 双平台现有回归 | fmt、严格 Clippy、locked 构建和测试、下载产物校验与 P00/P01.01/.02 原生脚本成功 |

[CI #62](https://github.com/valuetodays/lanlink/actions/runs/51087860028) 首次因 rustfmt 格式差异失败，修正后 #63 通过，未跳过检查。Linux production_client_and_daemon 在通常工作区测试中标 ignored，但专用 CI step 明确执行成功；绝不把 ignored 计为通过。测试中的 peer UID 不匹配为同账户 fd + 故意错误 UID 校验，既有真实跨 UID 的 daemon 端拒绝继续回归，尚未实测不同用户伪装服务端、用户实机及真实 LAN。耗时是 fixture 整段运行，不是性能基准。最终文档 head、合并及 main CI 见 PR #20 评论。下一步 B2 Windows 生产客户端，再到 C。

## B2：Windows 生产客户端（CI verified）

基线 main 2b00b62b107f29ed5824c46f60b31054111fb295，[CI #65](https://github.com/valuetodays/lanlink/actions/runs/51089016629) 双平台成功。B2 使 lanlink-ipc 的 request 入口同样支持 Windows；不增加公开 CLI 命令，不增加第三方依赖。将 daemon 已验证的 Windows 原生管道、当前 SID、owner 查询、OVERLAPPED 生命周期与 3 项原生 fixture 移至 lanlink-ipc，daemon 保留控制协议、信号和进程生命周期；双方共用同一 native transport。Linux 的帧读写、关联/状态及异常映射移至共同 exchange 逻辑，不改变其语义。

- 固定本机 `\\.\pipe\lanlink-v1-{SID}`。CreateFileW 请求 FILE_READ_DATA | FILE_WRITE_DATA | READ_CONTROL | SYNCHRONIZE（0x00120003），OPEN_EXISTING，FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION（0x40110000）；不请求 GENERIC_WRITE、FILE_CREATE_PIPE_INSTANCE 或高于 Identification 的 SQOS。成功打开后，GetSecurityInfo(SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION) 从该 handle 查询 owner，校验当前 process token 的 SID；失败/不匹配关闭且不发帧。与 B1 同账户信任边界相同，不防同 SID、管理员/已失陷系统。
- 连接预算 3s，ERROR_PIPE_BUSY 每次间隔至多 5ms 重试，缺失端点立即 NOT_RUNNING；权限及 owner 无法验证 ACCESS_DENIED；其余连接 IO INTERNAL；不自动创建端点、不回退 TCP。使用绝对单调截止覆盖 SID 查询、打开和 owner 验证，正常本地内核调用返回后检查截止，不承诺异常内核卡死时的硬实时保证。
- 完整请求和响应共用 5s deadline；底层使用同一个原生 overlapped transfer，超期 CancelIoEx 并等待取消完成后才回收 OVERLAPPED/缓冲区；关闭之前消费响应，不 FlushFileBuffers、不重发请求。断管/无数据/断开（109/232/233）和无法完整读写的消息片段（234）归 INVALID_FRAME，版本/关联/状态/业务错误由公共 exchange 处理。
- 新增 Windows 独立命名空间负例：不存在、无效 ID、已打开 handle owner 错配、busy 3s、沉默 peer 5s、错误关联/版本/状态/合法业务错误、断管。迁移既有 native 3 项测试；现有 Windows restricted token/强杀/重复启动等回归仍运行。owner 错配 fixture 是当前账户的真实 pipe 与故意错误的 expected SID，不是不同 Windows 登录账户模拟；完整跨账户/远程访问仍待 P01.05/.06。
- 双平台均明确运行真实 Release Daemon 与正式 Rust IPC 客户端的 status/status/stop/正常退出/NOT_RUNNING 集成测试；生产端点仅在隔离 CI 用户执行，默认 cargo test 标 ignored，专用 gate 不跳过。用户真实 Windows 10/11、Ubuntu 与 LAN 尚未执行本阶段实机验收。

官方依据：[Named Pipe Client](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-client)、[CreateFileW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew)、[Named Pipe Security and Access Rights](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)、[GetSecurityInfo](https://learn.microsoft.com/en-us/windows/win32/api/aclapi/nf-aclapi-getsecurityinfo)、[CancelIoEx](https://learn.microsoft.com/en-us/windows/win32/fileio/cancelioex-func)。

验证：工作区 fmt、严格 Clippy、locked 构建/测试与既有产物、两个平台真实 Daemon gate；`cargo test -p lanlink-daemon --release --locked --test ipc_client -- --ignored --nocapture`。实际结果如下。

### B2 验收证据（2026-12-22）

[PR #21](https://github.com/valuetodays/lanlink/pull/21) 代码 head e8fc518ceeac1887dbf1781b841e8d20372298ed，[CI #67](https://github.com/valuetodays/lanlink/actions/runs/51090521502) 双平台必需 job success，Rust 1.100.1。

| 检查 | Ubuntu 22.04 | Windows Server 2022 |
| --- | --- | --- |
| lanlink-ipc 单测 | 6/6，5.00s | 9/9，5.00s（含迁移的原有 3 项 native 测试与新增 6 项） |
| Core / Daemon 单测 | 16/16、8/8 | 16/16、5/5（3 项移至 lanlink-ipc，不是删除） |
| 专用 Release 实际进程集成 | 1/1，0.22s，fixture 223.712455ms | 1/1，0.33s，fixture 332.6869ms |
| gate UTC 开始/结束、状态 | 15:05:33–15:05:34，elapsed=1s，exit=0 | 15:05:55–15:05:57，elapsed=2s，exit=0 |
| 工作区 fmt、Clippy、locked build/test、归档及 P00/P01.01/.02 回归 | PASS | PASS |

Windows 测试已证实真实 pipe busy 连接 3s、沉默对端交换 5s、连接身份错配拒绝、合法状态/错误与错误 ID/版本/状态、断管、读及 accept 取消回收全部通过；双平台真实 Release 进程均通过 status/status/stop/正常退出/停止前后状态检查。测试耗时为 fixture 整段运行，不是 IPC 性能基准。初次 [CI #66](https://github.com/valuetodays/lanlink/actions/runs/51090345089) 因 rustfmt 失败，修正后 #67 成功，不绕过门禁。#67 的两平台集成 stdout 仍写历史 B1 标签，最终证据提交统一为 B，不改变测试逻辑。最终 head 与独立 main CI 见 PR #21 评论。

下一步 P01.03C：将已验证的双平台 IPC client 接入 CLI，实际 start/status/stop、两类命令语法、稳定退出码、文本/JSON 和日志隔离；现在还没有公开这些 CLI 命令。用户实机、Windows 独立登录账户冒充/远程负例、事件及 LAN 能力仍未验收。

## C1：CLI status/stop（CI verified）

C 分为 C1 status/stop 与 C2 start/后台进程启动、重复启动、就绪；先实现 C1，不公开 start，避免在同一增量改变前台 daemon 与后台 process 管理。C1 只使用现有认证 IPC，不引入第三方依赖、网络监听、PID 查找或强杀；CLI 本身继续 forbid unsafe。

- 命令：`lanlink status` / `lanlink /status`、`lanlink stop` / `lanlink /stop`，两者可附一个 `--json`；严格区分大小写，不接受额外参数。保留 help/version/buildinfo 既有字节输出契约（help 增加新命令）。
- 成功文本 stdout 为 running 或 stopped 单行；JSON stdout 为 {"ok":true,"state":"running"} 或 {"ok":true,"state":"stopped"} 单行。失败 stdout 空、stderr 固定 Error: CODE 或 JSON {"ok":false,"error":"CODE"} 单行；语法、日志初始化/写入及 stdout IO 失败保留原 stderr 诊断，不伪造业务 JSON。CLI 日志仅固定事件与数字退出码，不输出路径、SID、UID、参数或内容。
- 退出码：0 成功；1 INTERNAL/本地 IO/日志故障；2 参数错误；3 NOT_RUNNING；4 ACCESS_DENIED；5 TIMEOUT；6 INVALID_FRAME；7 UNSUPPORTED_VERSION；8 ADDRESS_IN_USE；9 UNKNOWN_METHOD；10 RESOURCE_LIMIT；11 SUBSCRIPTION_OVERFLOW。status 不运行也返回 3；stop 不运行返回 3（不把未执行操作标成功）。
- stop 只发送一次，收到合法 stopping 才进入额外最多 10s 收敛；每次 status 探测最多 500ms，每次间隔最多 50ms；确认 NOT_RUNNING 才输出 stopped；超时、断开时的坏帧只作为有界探测重试，不当作成功；其他明确错误立即返回。新增 IPC request_until 以同一个外部单调截止限制连接 3s、交换 5s，避免单次探测突破总预算。stopped 表示观察到端点不可用，不声称已经获得进程退出码或防止同用户并发重启；集成测试另持真实子进程句柄核验正常退出。收到 stop ACK 前任何错误不再发送 stop。
- 现有工作区单元测试验证命令解析、错误映射、JSON/stderr 分离、收敛状态机和不重发。新增专用 CI gate 使用实际 Release CLI 和前台 Daemon，独立临时日志目录、两轮真实 status/stop、双语法、文本/JSON、无服务、进程退出、日志隐私和原有功能回归；只在 CI 隔离用户操作 canonical 端点，明确拒绝已运行的服务，不自动替换。测试失败时只清理由 fixture 启动的子进程。

验证命令（仅隔离用户）：`cargo build --workspace --release --locked` 后 `python tools/p01-03/verify-cli-lifecycle.py`；完整双平台 fmt/Clippy/locked/test、原生 IPC 与归档回归门禁仍运行。实际结果如下。

### C1 验收证据（2026-12-22）

基线 main 729613aebd8172d89a782c3a86be93042b4a0144、[CI #69](https://github.com/valuetodays/lanlink/actions/runs/51091466749) 双平台通过。[PR #22](https://github.com/valuetodays/lanlink/pull/22) 代码 head 33ab0cdf87599e462f6f89f50949cc239c0263af，[CI #71](https://github.com/valuetodays/lanlink/actions/runs/51101416413) 两平台必需 job success，Rust 1.100.1。

| 检查 | Ubuntu 22.04 | Windows Server 2022 |
| --- | --- | --- |
| CLI 单元（含新增 4 项） | 6/6，0.10s | 6/6，0.10s |
| CLI 既有进程测试 | 10/10 | 9/9（Linux 非 Unicode 专项不适用） |
| IPC 单元（含新增 expired deadline） | 7/7 | 10/10 |
| C1 实际 Release CLI/Daemon | PASS，0.542s，exit=0 | PASS，0.750s，exit=0 |
| C1 脚本 UTC 开始/结束 | 15:52:51.313469–15:52:51.855848 | 15:53:27.211170–15:53:27.961816 |
| fmt、Clippy、locked 构建/测试、产物下载校验、P00/P01.01/.02/.03B | PASS | PASS |

两次独立前台 daemon 由 fixture 启动，CLI 实际 status/stop 文本与 JSON、无服务返回 3、错误参数拒绝、停止收敛、真实子进程 exit=0、日志 started/stopped 与隐私断言均通过。初次 [CI #70](https://github.com/valuetodays/lanlink/actions/runs/51101242082) 因 Rustfmt 一处 match arm 格式失败，修正后 #71 success，没有跳过门禁。脚本耗时不是性能指标；仍未实测用户机器、后台 start、跨账户权限全矩阵或 LAN。最终文档 head 与独立 main CI 见 PR #22 评论。下一步 C2。


## C2：CLI start（CI verified）

- `lanlink start` / `lanlink /start`，可附单个 `--json`；严格解析，与 C1 共用退出码和输出格式。初始 authenticated status 若已 running，幂等返回 running（0），不启动另一个进程；仅 NOT_RUNNING 允许启动，其他明确错误拒绝。Linux 及 Windows 只执行当前 CLI 可执行文件同目录固定名称的 daemon，缺失立即 INTERNAL，不搜索 PATH/cwd，不用 shell，不新增依赖或安装系统服务。
- Linux daemon 内部 --background 调用 setsid 建立无控制终端的新会话，stdin/stdout/stderr 接空设备，保留 SIGTERM 与 IPC stop。Windows 使用 CreateProcessW（明确 application path、DETACHED_PROCESS、bInheritHandles=FALSE、不设置 STARTF_USESTDHANDLES），不继承控制台和捕获管道；安全包装只拥有本次创建的进程及线程 handle，立即释放线程 handle。背景模式不输出 READY、不安装 Windows 控制台 handler；前台模式及 READY 行不变。
- 启动前 status 使用现有 3s/5s 预算；spawn 成功后最多 10s 单调就绪预算，每次 status 最多 500ms、间隔 50ms。只有经验证的 running 响应意味着就绪；进程提前退出仍短暂等待可能的竞争赢家，到期且子进程退出返回 INTERNAL，否则 TIMEOUT。失败尽力清理本次直接创建的子进程，Windows 用 owned handle、Linux 用 Child，不搜索 PID 或强杀其他实例；成功释放句柄，不关闭 Daemon。成功仅表示观察到同用户服务 running，不保证并发 stop 之后仍运行。保留文件日志配置、环境及 cwd；不记录参数、完整路径、SID 或 UID。
- 依据 [setsid(2)](https://man7.org/linux/man-pages/man2/setsid.2.html)、[Microsoft Process Creation Flags](https://learn.microsoft.com/en-us/windows/win32/procthread/process-creation-flags)、[Create processes / handle inheritance](https://learn.microsoft.com/en-us/windows/win32/procthread/creating-processes)。不保证注销、重启、登录会话管理器或 Windows Job Object 终止后的存活，不做 breakaway 或提权。
- 验证：仅独立 CI 用户在 `cargo build --workspace --release --locked` 后执行 `python tools/p01-03/verify-cli-start.py`。覆盖缺失 sibling/拒绝 PATH 与 cwd 回退、退出但未就绪的真实子进程、非法参数、正常启动及 CLI 退出后独立 status、重复/并发 start、单一 started 事件、正常 stop/日志/恢复与隐私。另有单测拒绝非 NOT_RUNNING 的启动、Windows native struct ABI 大小与路径约束。既有 C1 真正前台子进程退出及全部工作区回归保留。当前 CI artifact 仅包含 CLI；完整 CLI/Daemon 双产物归档留 P01.05，目标用户 Windows 10/11 与 Ubuntu Server 实机留 P01.06。

### C2 验收证据（2026-12-23 CST）

[PR #23](https://github.com/valuetodays/lanlink/pull/23) 代码 head `1d0289349b6e012a3011c61ee5d2ea68a8f252ed`，[CI #79](https://github.com/valuetodays/lanlink/actions/runs/51106645476) 两平台 required job success：

| 检查 | Ubuntu 22.04 | Windows Server 2022 |
| --- | --- | --- |
| 实际 Release CLI/Daemon C2 | PASS，10.668s，exit=0 | PASS，10.985s，exit=0 |
| UTC 起止（12-22） | 16:15:59.516636–16:16:10.184702 | 16:16:17.158273–16:16:28.141626 |
| fmt、严格 Clippy、locked 构建与测试、归档及既有回归 | PASS | PASS |

#74 fmt 失败；#75 Linux 完整通过（C2 10.664s），Windows 后台测试 2 分钟超时，runner 清理发现遗留 daemon。考虑 Windows 继承句柄导致捕获管道无法 EOF 的可能性，采用上述 native 无继承启动；#77 fmt、#78 未使用导入门禁失败，修正后 #79 双平台通过。未人为跳过失败。专项耗时包含故意提前退出且等待 10s 的负例，不代表正常启动性能。最终文档 head 与独立 main CI 见 PR #23 评论。下一步 P01.04 合成事件 listen/receive。

### Issue #95 Linux 并发启动：端点发布顺序修正（2026-12-25，CI verified）

- 事实：PR #94 的 [产品 CI #286 attempt 1](https://github.com/valuetodays/lanlink/actions/runs/51715900061/job/159870754573) 在 Ubuntu 下载 Release 并发 `/start --json` 第二调用返回 4 (ACCESS_DENIED)，预期 0；同 SHA attempt 2 全通过，main #287 两平台通过。重跑成功不证明缺陷消除。详见 [Issue #95](https://github.com/valuetodays/lanlink/issues/95)。
- 代码发现：旧实现将 Socket 直接 bind 到客户端查找的正式路径，再 chmod 0600；客户端按安全契约拒绝其他模式。Linux pathname socket 初始模式受 umask/ACL 影响，存在可见的中间权限状态；该机制已由下方确定性测试验证，不能从原日志确定当时具体 errno 来源。[unix(7)](https://man7.org/linux/man-pages/man7/unix.7.html)。
- 修正：在持有既有 per-UID ownership lock、0700 私有目录内，先处理正式路径与独立同 namespace 的 .tmp staging Socket（只清理同 UID、单链接、可证明陈旧且 inode 未变化的 Socket），bind staging、chmod 0600、设置 nonblocking，复核 owner/type/nlink/mode/inode；用 Linux `renameat2(RENAME_NOREPLACE)` 原子发布为原 .sock 名称。目标已出现则失败、不覆盖；不支持原子操作的环境直接失败、不降级。staging 与正式 Socket 均沿用 inode 保护清理；异常退出留下 staging 可由下次安全恢复，活跃、异常路径保持不动。无需修改进程全局 umask；连接地址及认证契约不变。[rename(2)](https://man7.org/linux/man-pages/man2/rename.2.html)（Ubuntu 22.04+ 支持范围，仍以实测为准）。
- 验证计划：Linux 实际 native socket 固定旧中间模式后通过真实 fixture client 验证 ACCESS_DENIED，chmod 后可连接；新流程在准备阶段正式路径 NOT_RUNNING，发布后 0600 同 inode、真实 owner 连接可用，禁止覆盖新目标，staging 活跃/陈旧/异常类型恢复；现有跨 UID 与客户端权限拒绝负例不变。Linux 两个实际 CLI 同步并发启动/正常停止 10 轮，逐轮准确检查两个 exit 0、单一 owner、状态、退出与日志；Windows 仍一轮，原产品/GUI 双平台门禁继续运行。
- 不修改 CLI 错误映射、超时、Windows、网络功能、候选 #249 或安全边界；同 UID 信任模型不变。CI 结果见下方，尚未验证真实用户机器。

实际证据：PR #96 精确 head `6834161279ef3baaaf840d57aa0e9c4e5a3f794a`， [产品 #289](https://github.com/valuetodays/lanlink/actions/runs/51719681429) / [Desktop #16](https://github.com/valuetodays/lanlink/actions/runs/51719681428) 双平台通过；首次 #288 仅 Rustfmt 差异已修正。squash main `12414eb499667307c74093683c75c48f94263d6b`，[产品 #290](https://github.com/valuetodays/lanlink/actions/runs/51722503814)、[Desktop #17](https://github.com/valuetodays/lanlink/actions/runs/51722503786) 双平台 success。四项新增 Linux native regression 均实际通过；Linux 下载版/源码构建版各10轮并发启动/停止，分别12.907s/12.905s（完整脚本）；Windows 各1轮，10.516s/10.500s；单 owner、恢复、日志隐私通过。Desktop 各20/20，进程验收 Windows 9.860s、Ubuntu 10.414s exit=0。旧中间模式确实触发真实 native client ACCESS_DENIED，原子发布消除此机制；不能从历史日志断定原偶发失败的唯一根因。Issue #95 已关闭，真实用户机仍待验收。
