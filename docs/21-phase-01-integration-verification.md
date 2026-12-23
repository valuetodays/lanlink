# 21 · P01.05 综合验证及产物

基线 main `a76a61bb0f9f02528cbbfbd38b82e89c152a66fe`，[CI #97](https://github.com/valuetodays/lanlink/actions/runs/51237043580) 双平台通过。本阶段不添加 GUI、真实网络或协议功能。

| 增量 | 内容 | 状态 |
| --- | --- | --- |
| P01.05A | 双 binary 归档、精确文件集合、下载校验及实际生命周期 | 已实现，待双平台 CI |
| P01.05B | 综合并发/资源恢复、权限反例、异常及日志隐私 | 待实施 |
| P01.06 | 用户 Windows 10/11 + 无图形 Ubuntu 实机验收 | 待实施 |

## A 归档 schema 2

- 保留历史 CLI `/version` / `/buildinfo` 契约和 artifact 名称，Daemon 增加只读 `--build-info`（无需 IPC、日志或启动实例），相同六字段，product=lanlink-daemon。
- 每个 native target 的 Debug/Release 各包含 CLI、Daemon 和各自 build-info，manifest 增加 artifact_schema=2 及两份 Daemon 文件大小。SHA256SUMS 精确包含十个文件，ZIP 精确包含十一文件（含 SHA256SUMS）；下载仍通过当次 upload 返回的唯一 ID 和 ZIP 摘要，缺少任意 Daemon 文件拒绝。
- 下载后验证两 profile 两 binary 自身 metadata、checkout commit、target、profile，执行 Release CLI 同目录 Daemon 真实启停/重复启动/重启和日志隐私。继续运行历史 P00.07 功能 smoke，支持历史六 checksum 文件及当前 schema 2 的十文件，不改变 CLI 版本。
- 测试限定专用 CI 账户；使用原有 `tools/p01-03/verify-cli-start.py ci-download/release`，先确认没有现有 Daemon；不搜索或强杀未知 PID。P01.05B 不依赖局域网或额外第三方依赖。
- 产物只是 CI 候选，不是正式 release。用户实机需取 main push 的对应 target 并核验摘要、commit，Linux chmod 两个 binary。
