# 18 · P01.02 Daemon 生命周期

状态：P01.02A implemented + 双平台 CI verified；P01.02B planned。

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
