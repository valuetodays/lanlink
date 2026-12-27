# P03.05C 一次性 CLI 发送耗时分解

## 1. 问题与边界

以 `4c1d6a45daca892782c6d060b48242acce5cf122` 为起点。[B2 §5](32-phase-03-stability.md#5-b2-双向文本实测) 的独立 main Desktop #231 在 Ubuntu 上观测到出站 p50 364.191 ms。该数包含启动和回收一次性 CLI。常驻接收端的计时边界不同，不能用二者相减估算网络或 ACK 开销。本批只定位时间分布，保留原协议、端口归属、授权、日志、限流、重试与超时。

[sendtext.rs](../apps/cli/src/sendtext.rs) 依次查询文本状态、读取设备快照、精确匹配在线 PeerKey、先建立订阅再提交、按消息编号等终态。[Daemon 主循环](../apps/daemon/src/main.rs) 和 IPC 均有等待，现有端到端时间不能区分各段。先查串行步骤的累计占比，再判断是否值得单独验证调度因素。不据此调整轮询、复用旧快照、跳过检查或推断 GUI 性能。

## 2. 实施顺序

1. C1 在同一签出下用 Cargo 单独编译 Release CLI，锁定依赖并隔离目标目录。仅最终二进制传入编译条件 `lanlink_ci_timing`。正常构建、全部 Cargo features 和正式产物均不启用，无运行时产品开关。沿用原始 Daemon。诊断版只在成功的 sendtext 结束时向控制器 stderr 管道写一行固定阶段名和整数纳秒，不记录参数、正文、目标、身份、编号、原始报文或绝对时间。不发布计时二进制。
2. C2 复用 [Linux 隔离控制器](../tools/p02-04/verify-linux-isolation.py) 和 [最近秩统计](../tools/p03-05/stability_stats.py)。先按原 B2 验证普通 CLI 且 stderr 为空，再在全新隔离环境按同样顺序执行 C。每组各三次启动，每次每方向预热一条并统计十条，逐条验证实际 UDP、ACK 匹配、会话和序号。保留 600 ms 最小间隔、排除链路、撤销、资源回收和日志隐私断言。两组不混算，预热同样校验结构。
3. C3 双平台跑解析及统计边界测试。实际分段仅 Ubuntu Desktop 作业执行。PR 产品与 Desktop 双平台成功后合并，再核对独立 main 同两组门禁，分别归档原版和诊断版统计及诊断明细。失败或缺样不得当作成功数据。复跑采用同一提交的 Desktop 工作流，控制器自动记录 UTC 起止和单调耗时，新增隔离运行预计约 25～35 秒，另计构建。

## 3. 计时定义

外层单调时钟从创建发送进程前到退出、读管道并校验 stdout 后。内部使用 Rust Instant，相邻标记的差值如下。读取、校验诊断行和汇总不计入内部阶段。不同进程间只比较持续时间。

| 阶段 | 结束边界 |
| --- | --- |
| setup | 从 main 入口至读完 stdin、装好中断处理器，即将查状态 |
| status | 确认已有活动会话 |
| snapshot | 取得完整设备快照 |
| resolve | 解析并精确匹配在线目标 |
| subscribe | 专用文本订阅连接完成 |
| submit | 构造请求、提交并取得受理编号 |
| terminal | 返回对应终态，可能已在订阅中排队 |
| finish | 释放订阅、输出结果并记录命令结束 |
| outside | 外层耗时减上述八段之和，包含 chroot、加载、诊断写出、退出、父进程等待及校验等，不能单独归为进程启动 |

每行必须严格匹配规定顺序和字段数，各值为非负整数纳秒，内部和不得超过外层，九段逐条还原外层。错误只输出固定诊断，不回显管道。按批次顺序保存 30 行数字及列名，报告各段均值、p50、p95、最大值和各段总和占外层总和的比例。分位数不可相加。用同次普通 CLI 的外层分布观察计时干扰，不作固定毫秒门槛或因果推断。

ACK 仅指匹配，不证明身份、送达或已读。P02 #249 与 P03 #535 / Desktop #224 固定候选均不变。实机、真实断链、跨设备、Windows 私网正例及桌面体验继续保留，P02、P03 均开放。

## 4. 门禁与实测

[PR #196](https://github.com/valuetodays/lanlink/pull/196) 初次 head `ce52e488ef474159237f1b53c8e7426a08413f74` 在 [Desktop #232 Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52128069870/job/161188170796) 失败。计时版放在系统临时目录，控制器即将把 /tmp 挂成私有 tmpfs，按设计拒绝该路径。C 尚未开始采样，整次排除。改用工作区 target 下自动清理的独立目录，保留原检查。

- 最终 PR head `f204da9b19d767f18562ecca10cdc5162e6b1748`，CI 合成签出 `a063c57cdc723f44e979758869b54235e9c48c96`。[产品 #548](https://github.com/valuetodays/lanlink/actions/runs/52128866503) 和 [Desktop #233](https://github.com/valuetodays/lanlink/actions/runs/52128866546) 双平台通过。
- 独立 main `d5b3192aca6fd2f84272ec1aa78709989a8bdc2d`，[产品 #549](https://github.com/valuetodays/lanlink/actions/runs/52129906101) 和 [Desktop #234](https://github.com/valuetodays/lanlink/actions/runs/52129906116) 双平台通过。Windows 2022 和 Ubuntu 22.04 各跑 14 项 tools/p03-05 测试，其中 4 项新增计时校验。实际分段为 Ubuntu 22.04、Rust 1.100.1、Release。
- [脱敏数据](acceptance/p03-05c-send-latency.json) 分开保存 PR 与 main。sha 为触发提交，checkout 为实际签出。计时组每行按 columns 排列，逐行之和与 totals_ns 一致，两次各复核 30 行，按最近秩取第 15、29 和 30 项。每组另外验证 30 条入站，不计入出站统计。

| Ubuntu 日志与 CLI | 出站 | p50（ms） | p95（ms） | 最大（ms） | 控制器耗时（秒） |
| --- | ---: | ---: | ---: | ---: | ---: |
| [PR #233](https://github.com/valuetodays/lanlink/actions/runs/52128866546/job/161190727471) 原版 | 30/30 | 363.437 | 365.735 | 366.183 | 24.986 |
| PR 计时版 | 30/30 | 363.252 | 366.509 | 366.981 | 25.018 |
| [main #234](https://github.com/valuetodays/lanlink/actions/runs/52129906116/job/161194041305) 原版 | 30/30 | 363.497 | 365.976 | 366.479 | 24.989 |
| main 计时版 | 30/30 | 363.414 | 366.114 | 366.326 | 25.002 |

main 两组出站 p50 相差 0.083 ms，p95 相差 0.138 ms。原版先跑，两组相互独立，不能用差值估算探针的精确开销。以下分段仅取 main 计时版，外层均值为 355.873 ms。

| 阶段 | 均值（ms） | p50（ms） | p95（ms） | 最大（ms） | 总耗时占比（%） |
| --- | ---: | ---: | ---: | ---: | ---: |
| setup | 0.097 | 0.095 | 0.102 | 0.135 | 0.027 |
| status | 47.844 | 45.664 | 50.823 | 50.833 | 13.444 |
| snapshot | 100.377 | 101.382 | 101.433 | 101.458 | 28.206 |
| resolve | 0.004 | 0.004 | 0.005 | 0.005 | 0.001 |
| subscribe | 50.374 | 50.698 | 50.733 | 50.788 | 14.155 |
| submit | 50.568 | 50.708 | 50.764 | 51.321 | 14.210 |
| terminal | 94.568 | 101.316 | 101.344 | 101.365 | 26.573 |
| finish | 0.091 | 0.092 | 0.103 | 0.104 | 0.026 |
| outside | 11.950 | 12.503 | 15.258 | 15.347 | 3.358 |

## 5. 判读和下一步

1. 对每行先合并 status、snapshot、resolve、subscribe 四段，提交前的这部分均值 198.599 ms，p50 为 197.746 ms，占总耗时 55.806%。其中设备快照占比最大。本地精确匹配均值仅 0.004 ms，保留完整目标检查。启动及退出所在的 outside 段共占 3.358%，不应优先改进程启动。
2. terminal 的 30 个样本中，26 个在 101.291～101.365 ms 附近，另 4 个在 50.656～50.686 ms 附近。它包含等待 Daemon 处理及订阅事件，并可能与提交前后的 UDP 处理交叠，不能解释成网络 RTT。未对 Daemon 内部单独打点。
3. Linux [主循环](../apps/daemon/src/main.rs) 每轮 poll 后休眠 50 ms。[会话状态机](../apps/daemon/src/session.rs) 写完快照页后切换到 UsersNext 并返回 Pending，下一轮才能发送下一页或完成帧。单页也有这一步。多个约 50 或 101 ms 的阶段与轮询节奏相符，缺少只改变调度的对照，尚不能认定每段等待的具体原因。
4. 建议下一批先做隔离调度对照。仅在测试构建中改变轮询间隔，固定客户端与输入，同时测发送分布、空闲 CPU、并发订阅及撤销响应，保留原版对照。若收益稳定，再评估有界地推进已就绪工作或按需唤醒。不能仅凭这组数据缩短正式版固定间隔或放宽每轮工作量上限。GUI 常驻路径另测。

复跑入口为 [Desktop client](../.github/workflows/desktop.yml) 中的 `python tools/desktop/verify_status.py`，依赖工作流前置构建和专用账户。Ubuntu 的 [verify_send_timing](../tools/desktop/verify_status.py) 执行锁定离线的 cargo clippy 与 cargo rustc，只给 CLI 最终目标传入该 cfg，先比对两版 build-info，再执行隔离控制器的 --timed-cli。双平台解析测试命令为 `python -m unittest discover -s tools/p03-05 -p 'test_*.py' -v`。本批自动化已复核，§3 所列实机与阶段边界不变。
