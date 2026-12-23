# 18 · P01.02 Daemon 生命周期

状态：P01.02A implemented + 双平台 CI verified；P01.02B1 implemented + CI verified（Linux 端点及实际进程验证）；B2 implemented + Windows CI verified（原生连接与实际进程），B3 planned。

## .02A 范围

新增 apps/daemon，复用 lanlink-core Logger（role=daemon，started、stopped、ownership_rejected，隐私安全，失败反馈 stderr）。所有权成功并写启动日志后输出 READY；不输出路径/SID/UID；退出码 0 成功、1 生命周期失败、2 参数错误。前台 Ctrl+C、Linux SIGTERM 请求正常退出；Windows 控制台关闭/强杀不承诺完成日志，但内核释放所有权。采用 50ms 有界轮询，不引入新 Cargo 依赖。此时不监听 LAN，不处理 IPC 请求，不安装系统服务，不提供 CLI 状态/停止命令。

Linux：检查 XDG_RUNTIME_DIR 绝对路径、目录实际 UID/0700 和可信祖先；未设置时使用 root-owned sticky /tmp 下的专用 UID 目录，拒绝不安全环境。锁文件 0600、O_NOFOLLOW/O_NONBLOCK、真实 UID、普通文件、单硬链接；持有文件锁，不 unlink 锁文件；进程终止由内核释放。后续 .02B 在此锁保护下绑定 Unix socket 并审慎清理陈旧 socket。Windows：获取 process token 当前用户 SID，显式 owner + protected DACL + NETWORK deny，FIRST_PIPE_INSTANCE 与 PIPE_REJECT_REMOTE_CLIENTS，持有首个管道句柄但尚不接受连接。OS 句柄释放即回收端点；不试图终止已占用端点的进程。无默认 TCP 回退。原生 FFI 限于平台模块，Core 仍 forbid unsafe。

## 验证

`cargo test --workspace --all-targets --all-features --locked` 包含 daemon 的独立进程 fixture：第一个进程占有真实 OS 资源，第二个不能取得，强制终止第一个后重新获取，正常释放后再次获取；子进程用独立命名空间，不占用用户真实端点，等待有界。取消循环单测验证停止标志。完整 CI 门禁（fmt、严格 Clippy、构建和测试）已执行。fixture 不是前台产品二进制完整实机验收，不证明不同 Windows 用户、远程拒绝、SIGTERM/Ctrl+C 实机行为、陈旧 socket、IPC 收发/超时或状态/停止服务已验证。

依据：沿用 [P01.01 OS API 与权限契约](17-local-ipc-contract.md)。具体生产适配器和验证继续在 .02B 完成；P01.02 不能在 .02A 单独完成时标 verified。

## .02A CI 证据

[PR #14](https://github.com/valuetodays/lanlink/pull/14) 代码 head `d875aafec06a95bbf5f3f80bbf708a8de068e51c`，[CI #38](https://github.com/valuetodays/lanlink/actions/runs/51063083051) 两个必需 job success，Rust 1.100.1，实际日志如下（UTC）：

| 平台 | Daemon 单测及进程 fixture | 开始 / 结束 | 测试 harness 耗时 |
| --- | --- | --- | --- |
| Ubuntu 22.04 | 3 passed / 0 failed；竞争与强杀恢复通过 | 12:57:12.570 / 12:57:12.635 | 0.06s |
| Windows Server 2022 | 3 passed / 0 failed；竞争与强杀恢复通过 | 12:57:28.379 / 12:57:28.453 | 0.07s |

本次 CI 同时通过 workspace fmt、Clippy -D warnings、locked 构建、测试、debug/release 构建和既有 P00/P01.01 回归。测试耗时包含 fixture，不作为 IPC 性能数据。Daemon 产物归档、生产二进制端到端启停、日志隐私与权限负例完整验证留待 .02B/.05；现阶段不修改 C20/C21/C24 成熟度。最终合并 head 的 CI 见 PR 验收记录。

## .02B1 Linux 原生端点与跨会话生命周期

- 修订 .02A 的目录选择：同一挂载命名空间内统一按 effective UID 使用 root-owned sticky /tmp 下的私有目录，不读取 XDG_RUNTIME_DIR。避免 SSH、桌面及无界面运行时持有不同锁；若目录不可信 fail closed。不同 mount namespace、root 或同 UID 攻击、外部临时文件清理策略不在承诺内。系统部署需在 daemon 存活时保留该目录和锁文件；后续正式安装阶段确认 tmpfiles 策略。
- 获取锁后检查 socket path：仅当前 UID、普通 pathname socket、单硬链接，通过非阻塞 connect 返回 ConnectionRefused 并复核 dev/inode 才清理。成功连接、满队列或任何其他结果拒绝启动；符号链接/普通文件不删除。标准库 UnixListener 绑定、socket 0600，先关闭 listener 再按原 inode 清理 socket、最后释放锁。锁文件保留。初次 bind 到 chmod 期间目录 0700 保护访问。
- Linux 原生 getsockopt(SOL_SOCKET, SO_PEERCRED) 验证已连接 peer UID；非阻塞 accept 每 50ms 最多一连接，暂时验证并关闭，不发送数据、不接收命令。真实双向四字节 fixture 验证适配器；生产客户端连接截止、正式请求帧 I/O、Windows accept 和双向认证、跨平台状态/停止仍待 B2/B3/P01.03。当前不提供用户可用 IPC 命令，不提前更新 C20/C21/C24。
- 依据：[unix(7)](https://man7.org/linux/man-pages/man7/unix.7.html)、[connect(2)](https://man7.org/linux/man-pages/man2/connect.2.html)、[Rust UnixListener](https://doc.rust-lang.org/std/os/unix/net/struct.UnixListener.html)。无新增 Cargo 依赖；unsafe 限 Linux ABI 的 socket/connect/getsockopt。

验证命令：`cargo test --workspace --all-targets --all-features --locked`；仅授权一次性 Linux CI runner，在 release build 后 `bash tools/p01-02/verify-linux.sh`（实际生产 Daemon，隔离日志、两种 XDG 目录及 unset、sudo -u nobody、强杀、SIGTERM、最多 2 分钟 CI 上限）。本地工具环境无 Rust，CI 执行证据见下。

### .02B1 CI 证据（2026-12-22）

[PR #15](https://github.com/valuetodays/lanlink/pull/15) 代码 head `66263349eb003b480852e1334f415a71e8ed5d8d`，[CI #42](https://github.com/valuetodays/lanlink/actions/runs/51065268783) 双平台必需 job success；初次 [CI #41](https://github.com/valuetodays/lanlink/actions/runs/51065058486) 两平台在 rustfmt 断言换行处失败，修复格式后重新运行，不跳过门禁。

| 验证 | 实际结果 |
| --- | --- |
| Ubuntu 22.04 daemon 测试 | 6 passed / 0 failed / 0 ignored，0.06s；包含实际 socket 双向字节与 peer UID、活 socket 保留/陈旧恢复、普通文件和符号链接拒绝 |
| Ubuntu Release 实际进程脚本 | 13:08:08.052–13:08:08.374 UTC，脚本整数秒 elapsed=0s，exit=0；不同 XDG 目录和 unset 互斥、真实 nobody UID 内核拒绝、同 UID 连接后无协议响应、SIGKILL 后陈旧 socket 恢复、SIGTERM 正常退出并移除 socket/记录日志全部 PASS |
| Windows Server 2022 | 既有全套 CI 回归 success；B2 正式连接尚未实现 |

最终 PR head 与合并后 CI 见 PR 验收评论。仅证明上述环境的本机行为，不是实机 Ubuntu 24.04、其他挂载命名空间或 LAN 通信验证。下一步 P01.02B2。

## .02B2 Windows 原生连接与可取消 I/O

- 保留当前 SID 显式 owner、protected DACL exact-user allow、NETWORK deny、PIPE_REJECT_REMOTE_CLIENTS、FIRST_PIPE_INSTANCE；首个 pipe 句柄持续持有，跨连接不会释放所有权。使用 FILE_FLAG_OVERLAPPED 与独立 manual-reset event、stable heap OVERLAPPED，非阻塞 ConnectNamedPipe / GetOverlappedResult 轮询；处理连接先于 accept 及客户端提前关闭，当前不读取、不响应协议，只断开后继续接受。服务端边界由内核 DACL/remote reject 执行，不使用客户端自报 PID/用户名。
- 请求取消时 CancelIoEx 后等待操作实际完成再释放 OVERLAPPED、event、pipe（Microsoft 文档明确取消不等于完成）；本机管道预期快速收敛，但不声称内核故障下硬截止。Rust fixture 使用实际同 SID client 最小权限与 SQOS Identification，在发送前 GetSecurityInfo 核对 owner，验证双向合成字节、owner 不符、空闲 accept 取消、read 超时及主动取消之后重用管道。客户端及 read/write wrapper 当前只在 fixture 编译，B3 将接入正式控制服务，不暴露临时命令；尚无阻塞写取消/跨 Windows 账户或远程实际负例证据。无新增 Cargo 依赖。
- CI 增加 Windows Release 实际进程测试：启动、重复启动拒绝、restricted token 内核 DACL 拒绝、连续三个客户端连接并断开、强杀后重启。restricted token 不是实际另一用户；生产 binary 的正常 Ctrl+C 退出与正式 status/stop 留 B3/.05/.06。验证只在授权一次性 CI runner 执行；保留 P00/P01.01/B1 回归。当前本地无 Rust 工具链，CI 证据如下。
- 官方依据：[ConnectNamedPipe](https://learn.microsoft.com/windows/win32/api/namedpipeapi/nf-namedpipeapi-connectnamedpipe)、[CancelIoEx](https://learn.microsoft.com/windows/win32/api/ioapiset/nf-ioapiset-cancelioex)、[GetOverlappedResult](https://learn.microsoft.com/windows/win32/api/ioapiset/nf-ioapiset-getoverlappedresult)、[Named Pipe Security](https://learn.microsoft.com/windows/win32/ipc/named-pipe-security-and-access-rights)、[GetSecurityInfo](https://learn.microsoft.com/windows/win32/api/aclapi/nf-aclapi-getsecurityinfo)。

### .02B2 CI 证据（2026-12-22）

[PR #16](https://github.com/valuetodays/lanlink/pull/16) 代码及测试 head `01e9fea1ae7181cff449604f93679d007c60618f`。

| 验证 | 实际结果 |
| --- | --- |
| Windows daemon 测试（[CI #46](https://github.com/valuetodays/lanlink/actions/runs/51069538396) attempt 1） | 6 passed / 0 failed，0.16s；原生双向交换、owner 不符拒绝、pending accept 取消、read 超时和主动取消后复用 |
| Windows Server 2022 Release 真实进程（[CI #47](https://github.com/valuetodays/lanlink/actions/runs/51070122192)） | 13:32:25.788–13:32:26.638 UTC，脚本 elapsed=0.930s，exit=0；实际重复启动 exit=1，restricted token 拒绝，三次连续连接后断开（首次及重启后各三次），强制终止恢复 PASS |
| Ubuntu 22.04 | CI #46 attempt 1 全套回归成功；CI #47 初次 job 在产物下载失败，不视为最终门禁成功 |

CI #45 两平台 rustfmt 函数声明换行失败后修复；CI #46 attempt 1 Windows 产物下载失败，attempt 2 Windows 真实进程脚本退出码断言失败；改用 Diagnostics.Process.Start 持有实际子进程句柄、捕获 stdout/stderr 并保留严格断言，CI #47 Windows 实际报告 exit=1 与 ownership unavailable 并通过。最终精确 PR head 及 main CI 见 PR 验收评论。不将 fixture I/O 视作正式 CLI、完整协议、写阻塞取消或 Windows 实机验收。下一步 P01.02B3。

## .02B3 有界生命周期控制服务

- 两平台原生端点复用同一控制处理器：4 字节大端长度、1–65536 字节 UTF-8 JSON、单连接单请求、5 秒单调时钟总预算（头、正文、响应和等待客户端关闭共享预算）。本阶段只接收正式 v1 协议的严格生命周期子集：五个必需字段可任意排序，JSON 空白允许，v=1、kind=request、未转义的 ASCII 标识、空 params 对象；拒绝重复字段、额外字段、未知版本/kind、坏帧等。正式通用 JSON 解析、完整错误映射及 CLI 由 P01.03 完成，不引入第二种线协议，不新增依赖。
- status 返回 running，stop 返回 stopping；响应完整写入本机传输后才允许停止，不能将写入视为客户端已确认。未知方法返回关联 UNKNOWN_METHOD；坏帧直接关闭，不记录 payload。Linux 非阻塞读写；Windows 将既有 fixture 的 overlapped I/O 提升为正式服务，超时/停止取消后必须回收内核操作。依据 [DisconnectNamedPipe](https://learn.microsoft.com/windows/win32/api/namedpipeapi/nf-namedpipeapi-disconnectnamedpipe)，断开可能丢弃未读取的数据；避免阻塞 FlushFileBuffers；等待对端读响应后关闭，最多剩余帧预算，然后 DisconnectNamedPipe。客户端必须在完成响应读取后关闭连接。当前串行处理一个连接，慢连接最多占用一个帧预算；并发 32 连接目标尚未验证。
- 实际 Release 进程验证：保留不同用户/受限 token 拒绝、重复启动、强杀恢复及 Linux SIGTERM；新增 status/unknown/stop、超界帧、停滞半帧约五秒超时、后续连接恢复、正常退出和端点释放。单测覆盖分片、无效请求、未知方法、写失败不停止、长度与截断。Windows C# 与 Linux Python 仅为 CI 测试客户端，不是公开 CLI。Windows 生产客户端 owner 校验和连接预算留 P01.03；C# 实际进程探针校验 owner。
- 正式验收以本 PR 双平台必需 CI 及合并后 main CI 的实际结果为准；本机无 Rust 工具链，不宣称本机编译或用户机器验收。下一步 P01.03（CLI start/status/stop）。

### .02B3 CI 证据（2026-12-22）

[PR #17](https://github.com/valuetodays/lanlink/pull/17) 代码 head `dee951d55f423d1ab6b692a77b709981b39dae8a`，[CI #51](https://github.com/valuetodays/lanlink/actions/runs/51074644329)：Ubuntu 22.04 与 Windows Server 2022 必需 job 均 success。

| 验证 | 实际结果 |
| --- | --- |
| Ubuntu daemon 单测 | 9 passed / 0 failed / 0 ignored，0.06s |
| Windows daemon 单测 | 9 passed / 0 failed / 0 ignored，0.15s |
| Ubuntu Release 实际进程 | 13:53:16.579–13:53:22.106 UTC，脚本 elapsed=6s，exit=0；UID 拒绝、跨 XDG 会话互斥、status、超界/停滞半帧、unknown、重连、SIGKILL 恢复、SIGTERM 与 IPC stop、socket 清理全部 PASS |
| Windows Release 实际进程 | 脚本 elapsed=11.973s，exit=0；重复启动拒绝、restricted token 拒绝、status、超界/停滞半帧、unknown、重连、强杀恢复、IPC stop 与重启后再 stop 全部 PASS |

两平台既有 P00/P01.01 回归、rustfmt、Clippy -D warnings、编译、锁定依赖、归档完整性均通过。初次 [CI #50](https://github.com/valuetodays/lanlink/actions/runs/51074469228) 因 Linux 闭包布局不符 rustfmt 在双平台失败，已修复后重新执行，未跳过检查。最终文档 head 与合并后 main CI 见 PR 验收评论；尚未验证用户实机、完整 JSON、生产客户端、32 并发或真实 LAN。下一步 P01.03。

## 维护：Issue #37 Linux ownership lock 显式释放（2026-12-23）

- [Issue #37](https://github.com/valuetodays/lanlink/issues/37)：[CI #120 attempt 1 Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/51279187845/job/158402374605) 原有路径类型测试第二次 acquire 返回 AddrInUse 而非 PermissionDenied；同 head 重试与 main CI #121 成功。源码未改变，不能因重试给出已修复结论。
- [flock(2)](https://man7.org/linux/man-pages/man2/flock.2.html) 和 [Rust File::unlock](https://doc.rust-lang.org/std/fs/struct.File.html#method.unlock)：Linux 锁与 open file description 关联，fork/dup 类描述符共享锁。即使 CLOEXEC，fork 至 exec 的窗口仍可能持有副本，只关闭原描述符不足以释放锁。不能确定历史 CI 是否恰由该窗口造成。
- 先独立提交回归测试，精确 head `ac8db16d29ee40792a2c2a8ea4206e1f9cc473db` [CI #122 Ubuntu job](https://github.com/valuetodays/lanlink/actions/runs/51281490428/job/158410030998)，实际旧实现 `ownership_released_even_with_duplicate_descriptor` FAILED，AddrInUse（8 passed / 1 failed）。真实 File::try_clone 固定保持共享 open file description，确定性复现锁保留机制，不依赖 fork 调度或 sleep，也未复现历史事件的确切时序。
- 修复：仅成功 try_lock 后创建 OwnershipLock，Drop 通过 File::unlock 显式解锁（失败时尽力关闭描述符）。锁仍位于 Instance 的 socket/connection 字段之后，先关闭会话/listener、清理旧 inode 再释放；启动失败同样由 guard 清理。失败获取锁的不拥有者不会 unlock。保留路径类型/owner/mode/inode/link 校验、拒绝重复启动、锁文件不 unlink、不允许同 UID 攻击保证、不新增依赖或 unsafe。强杀依然依赖内核关闭所有引用，不保证异常遗留描述符或内核故障时立即恢复。
- 两个新增 Linux 真实锁测试：正常退出时重复描述符存活仍可重获所有权；启动失败时副本存活仍返回 PermissionDenied 且普通文件保持原样；两者均验证新所有者不被旧副本关闭所影响。原有路径负例、进程竞争/SIGKILL 恢复及权限门禁不变；不使用串行化或重试掩盖错误。验证命令：`cargo test -p lanlink-daemon --locked`，完整 workspace 和 Release 实际进程由双平台 CI 执行，最终证据见 [PR #38](https://github.com/valuetodays/lanlink/pull/38)。无本地 Rust 工具链，不声称用户实机验证。
