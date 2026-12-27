# 32 · P03.05B 稳定性与性能验证

2026-12-27，起点 `b126118387c9be70678a41806fd3e92c3a53bf71`（[产品 #539](https://github.com/valuetodays/lanlink/actions/runs/52120211099)）。[A5 实际范围](31-phase-03-integrated-acceptance.md#7-a5-配套验证与自动化结论) 是短时本机预检。以下为设计，实测另列。保留 P02 #249 和 P03 #535/#224，不替换候选，不启动实机，不扩展产品监控功能。

## 1. 覆盖与缺口

- P01.05B 已在下载的 Release 上做过四个监听端、20 个并行请求、31 槽位两轮和不同用户拒绝。P02 有 512 条最大键有序事件、慢读溢出和恢复。P03.04 的 native_text_pressure_reclaims_only_the_unread_stream 有四批各 32 条合成文本事件。三者沿用原门禁。
- P03.05A 有共用 Daemon 收件、反序 ACK、强退和日志验证。12 轮候选预检是反复启动新进程，不能回答同一进程在持续订阅和短连接反复进出时是否累积资源。
- 现有隔离控制器时间包含环境创建和清理。另取业务边界测量。两批都保留默认关闭、显式授权、编号持久性、唯一 UDP 所有者、每 peer 限流和原有超时。不给产品添加专用放行路径。

## 2. B1 双平台单进程稳定性

1. 仅在 GitHub hosted 专用账户运行。复用 tools/p01-04 的原生命名管道和 Unix socket 客户端、受控 Release Daemon、合成 fixture.message 和既有资源回收。禁止在 Python 优化模式关闭断言。先查端点空闲，测试期间不授权发现或文本。
2. 同一 Daemon 先暖机。四个常驻订阅持续读，校验每条类型、合成内容、订阅归属、各流 ID 严格连续以及共同事件区间。另按每秒约一轮连接、订阅、校验首条事件并关闭，穿插新的 status 连接与真实 CLI、Desktop 查询。慢机不补发积压轮次。首条事件耗时从调用 connect 前到完整事件校验后，包含等待下一次合成发布。status 包含单独连接。两者分开统计。
3. 先执行约 35 秒的 PR 回归，至少 30 个有效样本。首次合入 main 后做 600 秒基线，至少 300 轮。后续常规运行用短测，支持手动重跑基线。限制总时长，子进程和帧均有截止时间。禁止失败重试选优，事件缺口、错误归属、重复订阅 ID、进程异常、端点未释放、发现或文本被激活、日志泄漏均失败。
4. 记录暖机后的空载、四订阅期间定期采样、关闭后同等空载。仅统计受控 Daemon，Windows 记录进程句柄、工作集和进程累计 CPU，Linux 记录 /proc 的 fd、VmRSS 与用户态加内核态 CPU。CPU 换算为单核占比。常驻客户端由控制器承载，CLI 与 Desktop 子进程不计。关闭后有界等待回到暖机资源数以内，验证重新订阅和正常停止。内存记录首尾和采样峰值，不用一次差值判定泄漏。不同平台绝对值不可直接对比。
5. [能力矩阵](07-capability-matrix.md) 的整棵进程树、空闲桌面和冷启动指标另测。本批没有冻结性能阈值，不用 CI 调度噪声改变产品超时。10 分钟覆盖有限时长，不能代表整日运行。

## 3. B2 Ubuntu 隔离文本延迟

沿用 tools/p02-04/verify-linux-isolation.py 的 Linux 私有 user/net/mount namespace、双 veth、无默认路由、隔离文件系统、唯一授权对端和 Release CLI/Daemon。保留原有前台场景及其断言，新增明确的采样场景。仅合成文本，禁止输出正文、地址、身份、路径或原始 IPC 数据。

- 在显式授权、持久编号恢复和主动订阅之后采样。校验每个方向的正文、会话、递增编号、发送结果、ACK 原号和来源。按原限速留间隔，禁止人为放宽 token bucket。每方向预热 3 条，再测 30 条，任何失败都阻断。保留排除链路安静、撤销、退出及端口重获。
- 入站从控制器要求对端注入，到确认对端拿到 ACK 且常驻 CLI 读完并校验一条 JSONL。出站从启动一次性 CLI 前，到对端核对报文、回 ACK 且 CLI 成功返回匹配结果。包含进程调度和 IPC，出站还含 CLI 启动与设备查询。二者均非纯网络 RTT。ACK 不证明身份、送达或已读。
- 两批用单调时钟计时，UTC 起止，记录成功数、样本量、p50、p95、最大值。百分位取升序第 ceil(p × n) 项，按平台、场景和运行分开。PR 和独立 main 通过后归档实际证据。Windows D2c 私网正例仍待实机，禁止把 Ubuntu 数据外推到 Windows LAN。

## 4. B1 持续连接实测

[PR #193](https://github.com/valuetodays/lanlink/pull/193) head `ad54f81eb7902bbe5372541342aec95964303af8`，双平台 [产品 #540](https://github.com/valuetodays/lanlink/actions/runs/52121699346) 和 [Desktop #227](https://github.com/valuetodays/lanlink/actions/runs/52121699288) 成功。PR 的 35 秒回归中，Windows 和 Ubuntu 分别完成 35 轮，四路共同连续区间分别为 682 和 697 条。

独立 main `e4e89a6cc76f4e857e9f5b82b0f17d35a076ce16` 的 [产品 #541](https://github.com/valuetodays/lanlink/actions/runs/52122506946) 和 [Desktop #228](https://github.com/valuetodays/lanlink/actions/runs/52122506974) 双平台通过。下表仅取 #228。每端同一 Release Daemon 运行 600 秒负载，60 次定期采样，另计暖机和结束检查。四个原生常驻读取器均未观察到跳号、重复或归属错误。共同区间按四路连续 ID 的交集计算，每条只计一次。

| Runner 日志 | 完成轮次 | 共同连续事件 | 单核 CPU | 资源（暖机 / 负载采样最大 / 回收后） | 驻留 KiB（同顺序） |
| --- | ---: | ---: | ---: | --- | --- |
| [Windows Server 2022](https://github.com/valuetodays/lanlink/actions/runs/52122506974/job/161170407508) | 600 | 11,638 | 0.172% | 句柄 184 / 188 / 183 | 工作集 6,316 / 6,664 / 6,644 |
| [Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52122506974/job/161170407275) | 600 | 11,960 | 0.195% | fd 5 / 9 / 5 | VmRSS 2,716 / 2,772 / 2,772 |

| 600 次测量，单位 ms | p50 | p95 | 最大 |
| --- | ---: | ---: | ---: |
| Windows 连接至首条合成事件 | 47.000 | 78.000 | 79.000 |
| Ubuntu 连接至首条合成事件 | 75.171 | 98.257 | 100.908 |
| Windows 独立连接查询 status | 16.000 | 32.000 | 32.000 |
| Ubuntu 独立连接查询 status | 50.171 | 50.452 | 50.668 |

关闭订阅后两平台资源数均回到暖机数以内，重新订阅和停止检查通过。工作集收尾比暖机高 328 KiB，VmRSS 高 56 KiB。定期采样可能错过瞬时峰值，单次首尾差值不能判定泄漏或排除慢增长。Windows 短测 CPU 曾报告 0.000%，仅表示计数差在本次观测中为零，不作零开销结论。事件源为原有本机合成事件，不能把总数换算为文本吞吐能力。

复核方式为 GitHub Actions → Desktop client → Run workflow，选定待测提交对应的分支，勾选 600 秒选项。预计两平台并行约 15～20 分钟，默认短测在构建之外约 36 秒。脚本仅供 GitHub hosted 专用账户使用，见 [stability.py](../tools/p03-05/stability.py)。日志中 [END] P03.05B1 的 resources 和 resident_kib 数组顺序同表，CPU 只统计 Daemon。使用签出版本、固定工具链、两个锁文件和 Release profile。

## 5. B2 双向文本实测

[PR #194](https://github.com/valuetodays/lanlink/pull/194) 首次 head `38b64029519930f5864cb2e208e3d5a36f16f27a` 的 [Desktop #229 Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52122532630/job/161170492432) 失败。首批各完成 10 条，第二次启动后的激活检查失败，未纳入百分位。测试误将会话号固定为 1。[packet_journal.rs](../crates/lanlink-core/src/packet_journal.rs) 每次重开时递增 epoch，另保留 4096 个包号。修正后对状态查询、入站数据和出站结果逐批断言 1、2、3，同一批发送序列从 1 开始，首包号依次为 1、4097、8193。未改产品代码、超时或限速。

- 最终 head `8b73474b808c014610afcd1b2503b77d269f2179`，[产品 #543](https://github.com/valuetodays/lanlink/actions/runs/52123373691)、[Desktop #230](https://github.com/valuetodays/lanlink/actions/runs/52123373659) 双平台成功。
- 独立 main `bbcde36d3db7c302470582a94be944c9a51b5751`，[产品 #544](https://github.com/valuetodays/lanlink/actions/runs/52124451039)、[Desktop #231](https://github.com/valuetodays/lanlink/actions/runs/52124451001) 双平台成功。B1 短测两端各完成 35 轮，B2 只在 Ubuntu 隔离环境执行。

每次执行使用同一份临时 journal 做三次显式启动，每批每方向预热一条并统计十条。入站和出站交替，每对开始间隔至少 600 ms，不赶进度。每批结束要求撤销、CLI 断流、无多余输出、正常停止、端口可重获、日志脱敏和排除链路安静。控制器自身的启动、停止与间隔时间不计入单条延迟。

| Ubuntu 日志与方向 | 成功数 / 目标数 | p50（ms） | p95（ms） | 最大（ms） |
| --- | ---: | ---: | ---: | ---: |
| [PR #230](https://github.com/valuetodays/lanlink/actions/runs/52123373659/job/161173157305) 入站 | 30 / 30 | 18.568 | 37.787 | 38.540 |
| PR #230 出站 | 30 / 30 | 362.245 | 365.280 | 365.852 |
| [main #231](https://github.com/valuetodays/lanlink/actions/runs/52124451001/job/161176627191) 入站 | 30 / 30 | 23.985 | 52.472 | 53.399 |
| main #231 出站 | 30 / 30 | 364.191 | 366.274 | 366.733 |

常驻收件与一次性发送的计时路径不同。出站包含 CLI 启动、状态与设备查询、临时订阅、提交、UDP 对端响应和终态读取。当前数据不足以把耗时归因于其中某一步，也不能得出 GUI 发送延迟。后续如需优化，先用相同输入对各步骤单独计时，再改产品。

## 6. 结论与保留项

[B1、B2 脱敏结果](acceptance/p03-05b-stability.json) 记录 CI 日志的统计摘要、起止时间与耗时，并单列失败样本。未记录逐条明细。B1 长样本与 B2 正式双向样本完成本批自动化设计，不代表多小时稳定性、全进程树内存、最大吞吐量或真实设备网络表现。保留 [P03.05A §3](31-phase-03-integrated-acceptance.md#3-门禁与保留项) 全部待验项。P02 和 P03 均开放，不改变固定候选与授权条件。
