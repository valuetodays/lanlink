# 18 · P01.02 Daemon 生命周期

状态：P01.02A implemented + 双平台 CI verified；P01.02B1 implemented + CI verified（Linux 端点及实际进程验证）；B2/B3 planned。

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
