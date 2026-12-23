# 21 · P01.05 综合验证及产物

基线 main `a76a61bb0f9f02528cbbfbd38b82e89c152a66fe`，[CI #97](https://github.com/valuetodays/lanlink/actions/runs/51237043580) 双平台通过。本阶段不添加 GUI、真实网络或协议功能。

| 增量 | 内容 | 状态 |
| --- | --- | --- |
| P01.05A | 双 binary 归档、精确文件集合、下载校验及实际生命周期 | 双平台 CI verified |
| P01.05B | 综合并发/资源恢复、权限反例、异常及日志隐私 | 待实施 |
| P01.06 | 用户 Windows 10/11 + 无图形 Ubuntu 实机验收 | 待实施 |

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
