# 22 · P01.06 目标机集中验收

状态：P01.06 在维护者确认的当前验收范围（Windows 11 x64、Ubuntu 24.04 x64）verified；Windows 10 x64 实机延期（未执行、非 PASS）；现有 Windows Server 2022 / Ubuntu 22.04 CI 矩阵不扩展。2026-12-23 维护者确认此范围，不阻塞 P02。P01.05A/B 已在 [main CI #103](https://github.com/valuetodays/lanlink/actions/runs/51244346041) 双平台通过，见 [PR #29 最终验收记录](https://github.com/valuetodays/lanlink/pull/29#issuecomment-7978960275)。不以 runner 结果替代 Windows 10/11 和 Ubuntu Server 目标机。

## 1. 固定候选（2026-12-23）

固定产品候选 main commit `8d7afddabe1590d9d1216bbbf30d2c9392639f73`，主线 push #103。此次工具验收仅修改工具和文档，不新增产品功能；使用已通过 P01.05 的同一固定候选，避免本轮目标机版本漂移。

| 平台 | Artifact ID | ZIP SHA256 |
| --- | --- | --- |
| Windows x64 | [17624777927](https://github.com/valuetodays/lanlink/actions/runs/51244346041/artifacts/17624777927) | `0b2ee6507e6a24c722aae5ba72cfd3b93448acb9cd8108764d406c27cffd6cc6` |
| Linux x64 | [17626316177](https://github.com/valuetodays/lanlink/actions/runs/51244346041/artifacts/17626316177) | `82f03023753a5683da3f1c6032ae9ae69bbb69b93acebc8a87d87a9954fccd32` |

候选为 CI artifact，不是正式发行包。若过期，选择新的通过 main push run，同时替换完整 commit、run ID、两平台 artifact ID 和 ZIP SHA256，同轮目标机使用同一 commit。

## 2. 操作步骤

先关闭并停止自己已知的 LanLink 实例；使用一次性或专用普通本地测试账户，不以管理员/root 操作，不允许同账户同时从其他终端启动/停止 LanLink。CLI 使用固定 UID/SID 生产本机端点，不能通过日志目录隔离 IPC。脚本先核查身份及状态，已有 Daemon 则失败，不操作其进程；只对自己 Popen 创建的前台进程强退。后台 start 仅在确认未运行后测试，且只在独立日志中存在自建 daemon 启动标记时尝试清理；禁止在有其他 LanLink 操作的账号使用。异常退出可能残留后台实例，需维护者确认其来源再停止，不搜索或按名称强杀进程。

下载对应 ZIP 并命名 `artifact.zip`（不解压），下载本仓库 [verify.py](../tools/p01-06/verify.py) 至同一目录。Python 3.8+ 标准库即可，无需 Rust、Cargo、pip、网络、sudo、Windows 管理员权限，不修改系统 PATH、日志目录或账户配置。脚本提取到唯一临时目录，完整校验 ZIP SHA256、严格 11 文件集合、10 内部 SHA256、manifest 和四个二进制 build info，Linux 只在临时副本 chmod，结束自动清理。

Windows 10/11（PowerShell 或 CMD，一行；`py -3` 不可用但已有 Python 3 时用 `python` 替换）：

```powershell
py -3 .\verify.py .\artifact.zip --commit 8d7afddabe1590d9d1216bbbf30d2c9392639f73 --run-id 51244346041 --sha256 0b2ee6507e6a24c722aae5ba72cfd3b93448acb9cd8108764d406c27cffd6cc6 --isolated-account > p01-06-windows.txt
```

Ubuntu 无图形环境：

```bash
python3 ./verify.py ./artifact.zip --commit 8d7afddabe1590d9d1216bbbf30d2c9392639f73 --run-id 51244346041 --sha256 82f03023753a5683da3f1c6032ae9ae69bbb69b93acebc8a87d87a9954fccd32 --isolated-account > p01-06-linux.txt 2>&1; echo "exit=$?"; cat p01-06-linux.txt
```

Windows 可用 `type p01-06-windows.txt` 查看输出；分别保留当前 Win11、Ubuntu 报告；Win10 待环境具备后补做。失败也保留报告，不要修改测试来强行通过。若没有 Python，先报告环境限制，不需要安装 Rust。单次综合报告记录 UTC 开始/结束、毫秒精度耗时、退出码、系统版本、目标、Python、Rust/Cargo PATH 探测与 PASS/FAIL，输出不主动包含路径、账号、机器名或正文。分享前仍检查隐私。

## 3. 用例

| 场景 | 预期 |
| --- | --- |
| ZIP、内层 SHA、四 binary metadata | 全部一致；错误 ZIP/manifest/commit 不执行 |
| 无 Daemon、非法 timeout | exit 3 NOT_RUNNING / exit 2 |
| 后台 start、重复 start、status | running，仅一条 daemon started |
| 空闲 receive（1 秒）、正常 stop | exit 5 TIMEOUT；服务仍 running；停止 exit 0、之后 NOT_RUNNING |
| 两个独立 listener | 同一事件 fan-out、独立 subscription ID、单流有序 |
| receive 文本/JSON，监听 JSONL 与 JSON 别名 | 合成正文符合契约；stdout/stderr 分离 |
| 取消其中一监听 | 私有 console Ctrl+C（Windows）或 SIGINT（Linux），exit 130；另一监听继续收到新事件 |
| 强制结束自建前台 Daemon | 活跃 listener exit 12 DISCONNECTED；新 Daemon 能 receive、正常 stop |
| 文件日志 | CLI 成功/拒绝与 Daemon 启停可观察，不写合成正文、临时根路径 |

脚本内的 Ctrl+C 为 OS 信号自动测试，不代表人工键盘操作的可接受性。真正不同账户的权限负例、31 槽位、较高混合并发、畸形帧及溢出由 P01.05 的隔离 CI 负责；不在用户机自动创建账号、提权或施加负载。不测试跨机器 remote rejection、长期稳定性、性能指标、真实局域网或 GUI。若需要补充实机不同账号测试，另行明确授权的隔离环境与步骤。

## 4. 验收记录

| 目标机 | 状态 | UTC 开始/结束、耗时、exit |
| --- | --- | --- |
| Windows 10 x64 | deferred（无可用环境，维护者确认延期） | 未执行；无结果 |
| Windows 11 10.0.22621 x64 | PASS | 05:12:36.323283 / 05:12:38.795568；2.469s；exit=0 |
| Ubuntu 24.04.5 LTS x64（目标为无图形 Ubuntu） | PASS | 05:14:19.416379 / 05:14:21.930112；2.514s；exit=0 |

CI 的工具自测使用当次下载、校验的 CI 解压副本，显式 `--ci-extracted` 仅允许 GitHub-hosted runner 且匹配 checkout/run ID/event，用户运行必须使用可信 ZIP 和独立 digest。两平台必需 CI 通过后才合并验收工具 PR；验收工具 [PR #30](https://github.com/valuetodays/lanlink/pull/30) 已合并，main `5af8702c00c538e7b0d00c94edea451efc01c0fc` [CI #105](https://github.com/valuetodays/lanlink/actions/runs/51249931470) 双平台通过（工具自测 Windows 2.407s，Ubuntu 2.318s），见 [最终验收评论](https://github.com/valuetodays/lanlink/pull/30#issuecomment-7979823803)。实际用户机使用上文固定 #103 候选，非 #105 构建。


### 4.1 维护者实际报告（2026-12-23 UTC）

来源：维护者返回的两份完整脚本 stdout；未记录机器名、账号或路径。两份 expected_commit、run_id、target 与固定候选一致，实际 ZIP、十项内部校验及四个 binary metadata 通过。

| 环境 | Python | Rust/Cargo PATH | 其他 |
| --- | --- | --- | --- |
| Windows 11 10.0.22621 | 3.12.10 | present / present | x86_64-pc-windows-msvc |
| Ubuntu 24.04.5 LTS | 3.12.3 | not-on-PATH / not-on-PATH | x86_64-unknown-linux-gnu；glibc 2.39；kernel 6.8.0-155-generic |

两份均实际输出以下八条 PASS：

```text
[PASS] trusted ZIP digest and exact eleven-file archive
[PASS] ten inner SHA256 checksums
[PASS] all four binary identities, manifest, target and commit
[PASS] no existing daemon; no unknown service modified
[PASS] background start, duplicate start, idle timeout, stop
[PASS] two CLI listeners, text/JSON/JSONL, Ctrl+C, continued delivery, forced exit and restart
[PASS] file logs and synthetic body privacy
[PASS] P01.06 automated scenarios
```

以上为一次功能验收耗时，不是性能或长期稳定性指标。Ubuntu PATH 探测不等于确认全盘未安装 Rust；脚本无需 Rust/Cargo。脚本不探测是否运行桌面环境，未追加 GUI 验收。

### 4.2 阶段结论和遗留项

维护者明确确认：本轮只验收 Win11/Ubuntu，Win10 延缓，不扩展 CI 矩阵。P01 当前范围 verified，可转入 P02；Win10 仍为支持目标，P00 Win10 已通过不代表 P01 通过。遗留项 `P01.06-WIN10`（deferred，环境具备后按本指南重跑可信候选并记录结果，正式发布前补齐）。现有 Windows Server 2022 / Ubuntu 22.04 必需门禁保持，不以 CI Server 替代 Win10。C20 仅已验证的本机生命周期范围，C21/C24 仅 P01 部分；跨机器远程拒绝、真实 LAN、性能、长稳及 Desktop 不在此次结论内。P02 设备发现及在线状态仍待实施，不在本次文档 PR 开发。
