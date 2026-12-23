# 21 · P01.05 综合验证及产物

基线 main `a76a61bb0f9f02528cbbfbd38b82e89c152a66fe`，[CI #97](https://github.com/valuetodays/lanlink/actions/runs/51237043580) 双平台通过。本阶段不添加 GUI、真实网络或协议功能。

| 增量 | 内容 | 状态 |
| --- | --- | --- |
| P01.05A | 双 binary 归档、精确文件集合、下载校验及实际生命周期 | 双平台 CI verified |
| P01.05B | 综合并发/资源恢复、权限反例、异常及日志隐私 | 双平台 CI verified |
| P01.06 | 用户 Windows 11 / Ubuntu 实机验收；Win10 延期 | [验收证据](22-phase-01-target-acceptance.md)，当前范围 verified |

## A 归档 schema 2

- 保留历史 CLI `/version` / `/buildinfo` 契约和 artifact 名称，Daemon 增加只读 `--build-info`（无需 IPC、日志或启动实例），相同六字段，product=lanlink-daemon。
- 每个 native target 的 Debug/Release 各包含 CLI、Daemon 和各自 build-info，manifest 增加 artifact_schema=2 及两份 Daemon 文件大小。SHA256SUMS 精确包含十个文件，ZIP 精确包含十一文件（含 SHA256SUMS）；下载仍通过当次 upload 返回的唯一 ID 和 ZIP 摘要，缺少任意 Daemon 文件拒绝。
- 下载后验证两 profile 两 binary 自身 metadata、checkout commit、target、profile，执行 Release CLI 同目录 Daemon 真实启停/重复启动/重启和日志隐私。继续运行历史 P00.07 功能 smoke，支持历史六 checksum 文件及当前 schema 2 的十文件，不改变 CLI 版本。
- 测试限定专用 CI 账户；使用原有 `tools/p01-03/verify-cli-start.py ci-download/release`，先确认没有现有 Daemon；不搜索或强杀未知 PID。P01.05B 不依赖局域网或额外第三方依赖。
- 产物只是 CI 候选，不是正式 release。用户实机需取 main push 的对应 target 并核验摘要、commit，Linux chmod 两个 binary。


### A 验收证据（2026-12-23）

[PR #28](https://github.com/valuetodays/lanlink/pull/28)，代码 head `1899e0b9481055eff102d13f0b54ea90bd143630`，[CI #98](https://github.com/valuetodays/lanlink/actions/runs/51237881591) 两个必需 job success，Rust 1.100.1。Python 下载器 10 项单测（本地及双平台 CI）、两 profile 四 binary、严格 11 ZIP 文件、10 checksum 文件、下载 Release 实际启停及 P00/P01 既有门禁通过。

| 项 | Windows Server 2022 x64 | Ubuntu 22.04 x64 |
| --- | ---: | ---: |
| Debug CLI bytes | 833536 | 9678024 |
| Debug Daemon bytes | 859648 | 9661088 |
| Release CLI bytes | 384512 | 796304 |
| Release Daemon bytes | 376320 | 746224 |
| ZIP bytes | 1072514 | 5943509 |
| Artifact ID（PR，不是主线产物） | 17621804725 | 17622627082 |
| 下载目录 Release 生命周期 gate | 10.516s PASS | 10.568s PASS |

```text
Windows
2026-12-23T03:29:37.9477448Z [START] 2026-12-23T03:29:37.943090+00:00
2026-12-23T03:29:48.0186482Z [PASS] missing sibling, no PATH/cwd fallback, exited child is not ready
2026-12-23T03:29:48.2469519Z [PASS] detached readiness, sibling resolution, aliases, restartable stop
2026-12-23T03:29:48.4601501Z [PASS] concurrent start, single owner, recovery and file log privacy
2026-12-23T03:29:48.4671087Z [END] 2026-12-23T03:29:48.456389+00:00 elapsed=10.516s exit=0
Ubuntu
2026-12-23T03:28:52.5144537Z [START] 2026-12-23T03:28:52.514296+00:00
2026-12-23T03:29:02.5192085Z [PASS] missing sibling, no PATH/cwd fallback, exited child is not ready
2026-12-23T03:29:02.8256194Z [PASS] detached readiness, sibling resolution, aliases, restartable stop
2026-12-23T03:29:03.0819316Z [PASS] concurrent start, single owner, recovery and file log privacy
2026-12-23T03:29:03.0828285Z [END] 2026-12-23T03:29:03.082763+00:00 elapsed=10.568s exit=0
```

以上是 PR 产物，最终 main ID 与 CI 证据在 PR #28 验收评论。测试耗时包括故意失败的子进程检查，不是启动性能基准。下一步 P01.05B。


## B 综合 native IPC 自动化验收（CI verified）

基线 main `cd7a1824d3e720a66bcdeddad4c8ae68419ee550` [CI #100](https://github.com/valuetodays/lanlink/actions/runs/51238852991)。新增 `tools/p01-05/verify-integrated-ipc.py ci-download/release`，仅一次性 GitHub-hosted CI runner 允许执行；实际使用当次已验证下载的 Release CLI 及 Daemon，不依赖之前的 target/release。

- 权限：Linux 实际不同 UID nobody 尝试连接生产 socket，验证 0700/0600 和 kernel 拒绝。Windows 创建随机临时普通本地账号，真实 LogonUserW interactive token（不是 restricted owner token、network logon 或 new credentials），核对不同 SID、非管理员和 interactive group，在 impersonation 范围尝试打开当前生产 pipe，要求 ACCESS_DENIED；退出 scope 后 owner status 仍成功。finally 按新建 SID 删除账号并确认不存在；不改 DACL、不写凭据/SID、不在用户机创建账户。依据：[LogonUserW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-logonuserw)、[New-LocalUser](https://learn.microsoft.com/powershell/module/microsoft.powershell.localaccounts/new-localuser)。
- 混合并发：4 个持续 listen，3 轮同时 8 receive + 8 status（共 24+24），检查订阅 ID 独立、同一流 ID 连续、共同事件、内容一致；取消 2 CLI 不停止 daemon，另 2 在取消后仍有新事件，并在实际 stop 后断连。
- 容量：两次 31 订阅满载、拒绝额外订阅、保留控制连接，回收后再次达上限；截断/超长/部分帧、等待超时仍可继续 status/stop。
- 故障恢复：强制结束本测试持有的 Daemon 进程（不查找未知 PID），活跃 listener 确认断连；新 daemon 恢复端点、实际 receive、正常停止；日志区分强制退出与正常 stop，不写合成正文或临时根路径。
- 既有 P01.04 慢订阅者终止、协议错误与日志门禁保持。新增 gate 为有界功能并发回归，不保证任意负载下性能、RSS/长期稳定或同 UID/SID 恶意资源耗尽防御；跨机器 remote reject 实测、真实 Windows 10/11 与 Ubuntu 用户机验收仍需后续授权环境验证。未引入 GUI、第三方依赖、实际局域网通信。

### B 验收证据（2026-12-23）

[PR #29](https://github.com/valuetodays/lanlink/pull/29)，代码 head `6c6fe1a63af7b961b0636eb2526770fdb0a1fb3f`，[CI #101](https://github.com/valuetodays/lanlink/actions/runs/51243440771) 两个必需 job success。原有全部门禁保留，新增下载 Release 综合 gate 实际成功。

| 验收项 | [Windows Server 2022 x64](https://github.com/valuetodays/lanlink/actions/runs/51243440771/job/158285172687) | [Ubuntu 22.04 x64](https://github.com/valuetodays/lanlink/actions/runs/51243440771/job/158285173065) |
| --- | --- | --- |
| 非 owner 访问 | 不同非管理员 interactive SID，ACCESS_DENIED；临时账号删除 | 不同 UID，PermissionError；0700/0600 |
| 混合并发 / 独立订阅 / 取消 | PASS | PASS |
| 两轮 31 订阅、资源回收、坏帧、超时 | PASS | PASS |
| 自有 Daemon 强退、监听断连、重启、停止 | PASS | PASS |
| 落盘日志及隐私 | PASS | PASS |
| START (UTC) | 04:06:19.677030 | 04:05:55.978694 |
| END (UTC) | 04:06:30.563536 | 04:06:07.602477 |
| elapsed / exit | 10.875s / 0 | 11.624s / 0 |

最终 PR head 与 main push CI、主线产物 ID 记录于 PR #29 最终验收评论；不把 PR candidate 当主线产物。

## P01.06 用户集中验收（历史计划及结论）

使用最终 main push CI 的 Windows x64 / Linux x64 产物，核对 schema 2、commit、两 binary 与 SHA256SUMS；在 Windows 10/11 与无图形 Ubuntu 普通用户账户分别验证实际启动、重复启动、状态、停止、监听及接收（仅合成 fixture）、文本与 JSON/JSONL、超时、Ctrl+C 不停止 daemon、强退后的自有端点恢复、实际文件日志及隐私。准备独立验收命令、预期退出码、开始/结束时间、耗时及完整可提交证据，禁止覆盖或强杀用户已有实例。P01.06 验收完成前 P01 仍为 in-progress，P02 不提前执行。跨机器 remote rejection、长期稳定性、资源占用和生产消息传输均不视为已经实机验证。


2026-12-23：维护者提供 Windows 11 / Ubuntu 24.04 实机 PASS，明确 Win10 延期、不扩展 CI；当前范围完成，P02 可开始。完整结果及遗留项见 [P01.06](22-phase-01-target-acceptance.md)。
