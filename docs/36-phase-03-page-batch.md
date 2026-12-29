# P03.05E4 快照分页与产品调度收敛

## 1. E4a 设计（2026-12-29，实施前）

基线 eac4265，承接 [E3c7](35-phase-03-desktop-latency.md#353-产品取舍)。仅对照 Linux 50 ms 的每轮一页和最多两页。保持单份快照、每页 32 行、4096 行上限、忙时明确拒绝、5 秒帧与 20 秒总预算。正式构建、授权、协议、Windows 调度及固定候选不变。

1. 在 session.rs 实验构建或显式测试夹具中，第一帧完整写出且仍有下一数据页才再调用一次原有非阻塞状态机。每轮最多两页，完成帧另轮发送。遇到部分写、背压、断开、撤销或到期沿用原逻辑，不预生成多页，不等待可写。用单测核对页数、奇数尾页、阻塞与释放。
2. 复用独立 Linux Release 测试子进程、真实 Unix IPC、合成大字段、正式收集器。32、256、512、1024、4096 行，两档独立进程，PR 与 Main 反序。分别记录提交至首帧、首帧至完成帧、总耗时。32 行是单页对照。记录子进程 CPU、上下文切换、内存及 status、stop 响应。满表另查慢读占用、忙拒绝、主动断开释放、后续可再查询及停止回收。完整内容、顺序、序号、资源和截止为硬门禁，耗时不设固定倍数。
3. first_send.py 经 Linux 隔离候选构建复用原有双 CLI 与常驻无窗口 Desktop/CLI 八轮对照，复核真实发送、ACK 归属、额外 UDP、撤销与关闭。单设备场景只测回归，多页占用缩短不能直接推导 GUI 体验。原有门禁全部保留。双平台产品与 Desktop PR 通过后合并，独立 Main 重测后补录证据。

## 2. 决策边界

若分页无明显收益或有正确性回退，停止推广。若有收益，E4b 优先验证常驻 Desktop 与正式 CLI 在多页下的并发查询、发送与 ACK 延迟。E4c 汇总决策，再按证据决定 E4d 正式优化。E4e 异常恢复、E4f 资源长稳、E4g 自动化总结仍待开展。保留实机暂缓、P02 #249 和 P03 #535/#224，不关闭阶段。

## 3. E4a 自动化实测（2026-12-29）

[PR #230](https://github.com/valuetodays/lanlink/pull/230) 先提交 [设计 dcbab93](https://github.com/valuetodays/lanlink/commit/dcbab937ec87de1af1a10274ff43289c454bde3e)，分支 7bff30603d3cb3c5d23195bf5e49b6030aae747e，合成检出 40ca208ec6e1a92d679ed7661d3bc2f9b23554ed。[产品 #626](https://github.com/valuetodays/lanlink/actions/runs/52439349651)、[Desktop #277](https://github.com/valuetodays/lanlink/actions/runs/52439349546) 通过。独立 Main 73730cb4382903dfd0844ea3f60ef726c0d71c47，[产品 #627](https://github.com/valuetodays/lanlink/actions/runs/52442025743)、[Desktop #278](https://github.com/valuetodays/lanlink/actions/runs/52442025742) 通过。

Ubuntu 22.04 Release，按 desktop.yml 的 first-send 作业准备产物后执行 `python tools/p03-05/first_send.py`。单独复测原生分页可用 `cargo test --release --locked -p lanlink-daemon --bin lanlink-daemon -- --ignored --exact snapshot_tests::pages::native_pages --nocapture`，另计编译时间。北京时间 [PR 正序](https://github.com/valuetodays/lanlink/actions/runs/52439349546/job/162218254310) 11:18:35.988 至 11:18:52.525，16.538 秒。[Main 反序](https://github.com/valuetodays/lanlink/actions/runs/52442025742/job/162227151652) 11:39:32.003 至 11:39:48.571，16.568 秒。

### 3.1 原生 IPC

各列为提交到首帧 / 首帧到完成帧 / 总耗时，单位 ms。各分段独立截断至微秒。每格两次，32 行仍有单独完成帧。

| 行数 | 每轮上限 | PR | Main |
| ---: | ---: | --- | --- |
| 32 | 1 | 50.759 / 51.159 / 101.918 | 50.697 / 51.170 / 101.867 |
| 32 | 2 | 50.792 / 50.984 / 101.777 | 50.695 / 51.249 / 101.945 |
| 256 | 1 | 50.826 / 402.172 / 452.999 | 50.712 / 402.964 / 453.676 |
| 256 | 2 | 50.797 / 204.237 / 255.034 | 50.796 / 204.241 / 255.037 |
| 512 | 1 | 50.812 / 803.901 / 854.713 | 50.692 / 809.539 / 860.232 |
| 512 | 2 | 50.811 / 403.118 / 453.930 | 55.754 / 398.589 / 454.343 |
| 1024 | 1 | 50.793 / 1607.853 / 1658.646 | 55.747 / 1608.889 / 1664.636 |
| 1024 | 2 | 50.789 / 806.306 / 857.095 | 55.797 / 807.687 / 863.484 |
| 4096 | 1 | 55.896 / 6423.534 / 6479.431 | 50.975 / 6440.070 / 6491.046 |
| 4096 | 2 | 55.889 / 3212.761 / 3268.650 | 55.965 / 3225.316 / 3281.281 |

20/20 完整快照通过。满表总耗时两轮分别缩短 49.55% 和 49.45%（约数），收益集中在首帧之后。status 响应 45.636～50.994 ms，stop 响应 45.659～51.048 ms，含满表慢读中停止。慢读时另发查询共 16/16 明确拒绝，断开后重取、序号、空闲、停止和端点释放通过。65 行单测另核对背压和尾页。

满表时按一页 → 两页列出服务进程各线程的累计 CPU 时间增量、上下文切换增量和查询后 RSS。采样窗口包含 status 和等待空闲。PR 为 16.765 → 13.724 ms、129 → 65 次、9436 → 9444 KiB。Main 为 31.890 → 27.164 ms、129 → 65 次、9488 → 9540 KiB。绝对 CPU 时间跨作业波动明显，不据此推断长稳占用或内存峰值。

### 3.2 单设备回归与取舍

- 单设备只有一页。双 CLI 真实发送，原版 PR 8/16、Main 10/16，两页候选均为 8/16，其余明确拒绝。常驻无窗口 Desktop 与 CLI 同轮查询，各策略两轮均为 Desktop 16/16、CLI 0/16，同时成功 0/16。不能据此认定候选令发送退化，也没有并发改善证据。
- 两档每轮另跑 20 对预检后提交及六方突发，ACK 归属、提前完成检查、额外 UDP、撤销和停机检查通过。从放行至观察到进程完成的两角色 p95（ms），PR 原版 203.652 / 203.564，候选 203.569 / 203.787；Main 原版 203.472 / 203.528，候选 208.315 / 208.129。此值含人为 ACK 顺序和进程等待，不能当作纯网络 RTT。
- 两页方案保留至 E4b 作为缩短多页占用的候选。正式忙拒绝和每轮一页不变。后续用同一批多页设备比较完全重叠和错峰的 GUI/CLI 查询、发送，分开记录拒绝、实际 UDP、ACK 及终态。避免继续细调行数。尚未验证真实 GUI、Windows 多页收益或跨机体验，固定候选和阶段边界沿用 §2。

## 4. E4b 多页并发设计（2026-12-29，实施前）

基线 907a674。仅扩展隔离测试，不调整调度、权限、超时和固定候选。复用 first_send.py、私有双链路控制器、常驻 headless Desktop LiveDevices 和正式 CLI。Linux 50 ms 原版与 E4a 两页构建分别运行，PR 与独立 Main 反序。

1. 仅在允许链路的合成对端补发 255 个不同名称的 ANSENTRY，加原先唯一授权的 allowed 目标，共 256 条、八页。共享测试端点，按 PeerKey 区分，不能推断真实设备容量。预检完整表并校验后续快照行、范围、身份、序号。发现新身份不得扩大文本授权。
2. Desktop 先发刷新指令，随后启动 CLI users 或 sendtext。各做 0、350、650、350 ms 四轮，350 ms 处于 §3 两档耗时之间，650 ms 作错开基准。记录实际启动偏移、刷新结果、CLI 完成及成功发送的 UDP 与 ACK 观察时间。零偏移为尽快启动，不能保证同一系统时刻。按实际结果统计，不硬编码临界胜负。
3. 仅允许完整结果或明确 RESOURCE_LIMIT，每轮至少一方成功。区分拒绝与无 UDP，发送逐条核对来源、序号、合成内容、ACK 及 CLI 终态。保留订阅、额外 UDP、撤销、停机和日志检查。两档都须取得成功查询与成功发送正例。PR 双平台产品和 Desktop 通过后合并，核对独立 Main 再归档。该批只测 Desktop 刷新与 CLI 操作，不代表窗口渲染、双向 GUI 发信或 Windows 实机。

## 5. E4b 实测（2026-12-29）

[PR #232](https://github.com/valuetodays/lanlink/pull/232) 先提交 [设计 5ade5d1](https://github.com/valuetodays/lanlink/commit/5ade5d1c2665cb6dbf05cc25a510cdd160ce41e2)，分支 f03e026c159047fb29220daa1da2122b0cff7df5，合成检出 ebe6ce010e559f340b1851d4649461c9998f3e35。[产品 #630](https://github.com/valuetodays/lanlink/actions/runs/52451314234)、[Desktop #279](https://github.com/valuetodays/lanlink/actions/runs/52451314204) 通过。独立 Main 1e41f648e14a526aeddbd6aab397441946303aa2，[产品 #631](https://github.com/valuetodays/lanlink/actions/runs/52454016288)、[Desktop #280](https://github.com/valuetodays/lanlink/actions/runs/52454016280) 通过。

按 §3 的 first-send 作业执行 `python tools/p03-05/first_send.py`。Ubuntu 22.04 Release，真实 Unix IPC 和隔离 veth，合成数据见 §4。北京时间 [PR 原始日志](https://github.com/valuetodays/lanlink/actions/runs/52451314204/job/162257843421) 12:53:44.846 起依次运行 multi1、multi2，耗时 12.775、11.820 秒。[Main 原始日志](https://github.com/valuetodays/lanlink/actions/runs/52454016280/job/162266729725) 13:17:38.136 起反序运行，耗时 11.897、12.805 秒。查看 END P03.05E4b 中的 samples，每档每轮八条。completed 仅统计旧版预检后双发分组，E4b 不使用该字段。

### 5.1 查询与发送分开统计

下表为 Desktop 刷新和 CLI 操作同时成功的次数。每行合并 PR 与 Main。650 ms 组用于确认错开执行的正例。

| CLI 操作 | 目标偏移 ms | 每轮一页 | 每轮两页 |
| --- | ---: | ---: | ---: |
| users | 0 | 0/2 | 0/2 |
| users | 350 | 0/4 | 4/4 |
| users | 650 | 2/2 | 2/2 |
| sendtext | 0 | 0/2 | 0/2 |
| sendtext | 350 | 4/4 | 4/4 |
| sendtext | 650 | 2/2 | 2/2 |

共 32 对。原版 Desktop 16/16、CLI users 2/8、发送 6/8。候选 Desktop 15/16、CLI users 7/8、发送 6/8。Main 两页零偏移 users 一次由 CLI 取得快照，Desktop 明确拒绝，其余七次零偏移均为 CLI 被拒。所有拒绝均明确，四次发送被拒均未观察到发送报文。12 次成功发送均核对合成报文和 ACK 匹配终态，额外报文、撤销、停机检查通过。ACK 匹配不证明身份、已读或送达。

### 5.2 时序与局限

| 成功样本时间（ms） | 每轮一页 | 每轮两页 |
| --- | ---: | ---: |
| Desktop 刷新范围 | 415.157～460.841 | 212.871～258.514 |
| CLI 发送到观察进程完成，中位数 | 707.432 | 504.960 |
| CLI 启动至对端观察 UDP，中位数 | 655.295 | 453.126 |
| 对端发出 ACK 后至 CLI 完成，中位数 | 53.717 | 52.969 |

每档六次成功发送。控制器与对端同一 Linux 内核，网络命名空间隔离，共用 monotonic_ns 时基。CLI 起点在创建进程前，终点含进程退出，不能解释为纯网络 RTT。发送耗时差主要在观察到 UDP 前。350 ms 时两页已完成刷新，原版仍在分页。sendtext 的 prepare 先查 text::status 再查设备，users 直接请求快照，可能因此落在不同轮次。未插桩受理时刻，不确定单次请求的因果关系。每个偏移样本有限，不能据此要求客户端 sleep，亦未证明长期公平性。

## 6. E4c 工程评估与正式变更建议

1. 推荐 E4d 仅将 Linux 快照每轮上限改为两页，完整写出后才尝试下一页，保留完成帧、背压、断开、撤销和原超时。依据 §3 的满表占用、§5 的错峰双成功及发送耗时。保持 Windows 一页，未实测其多页管道行为。正式提交前保留一页隔离对照，修正测试构建映射，防止两组实际使用同一策略。
2. 零偏移仍会争用。保留单快照和明确忙拒绝，不加入排队或自动重发。[E3c4～7](35-phase-03-desktop-latency.md) 中四票在满表出现 EOF，短等待增加约 800 ms 失败成本。两页优化不承诺解决完全重叠请求。
3. 保持 Linux 50 ms、Windows 10 ms。E2b 的 GUI 主动唤醒、E3 的活动窗口与固定短轮询暂缓合入，避免混合变量。空闲 CPU、冷首发、撤销与异常恢复仍需分开验证。第一批正式策略变更待维护者确认，E4e～g 及实机范围沿用 §2。独立 Main 的 first-send 作业已接近 25 分钟预算，后续增加场景前优先拆分 CI，保留所有门禁。

## 7. E4d 正式实施设计（2026-12-29，已确认）

在 216a584 上按 §6 采用 Linux 每轮最多两页，拆分 CI。仅在数据页完整写完且还有下一数据页时再执行一次原状态机。保留断开、撤销和期限复查，第二次写不完整时交回下一轮。Windows 一页，完成帧单独处理，不调整轮询、队列、忙拒绝、授权及固定候选。

1. session.rs 使用正式默认路径，新增跨平台测试校验默认首轮和部分写。Linux 测试可显式退回一页，E3c4～7 原生压力、到达与时序继续一页，E4a 原生两页和常规产品测试走默认。E3c3～5 队列构建固定一页；stock50 和 multi1 改用隔离一页，pages50 和 multi2 直接运行正式 Daemon。对照构建继续核验身份与二进制差异。
2. desktop.yml 的 first-send 分成两个独立 Linux 作业，保持原首发检查名，关闭矩阵快速失败，各自保留 25 分钟预算。streams 运行 E3c1～2，snapshots 运行 E3c3～7、E4a～b 及两页预检后公平性。first_send.py 无参数继续全量。保留构建身份、锁文件、隔离网络、正反序和严格失败传播。
3. 先验双平台产品、Desktop 和两组实际日志，再合并、复验独立 Main，记录正式路径数据和 CI 耗时。若有回退，只回退分页默认及相应对照映射，不引入隐式开关。E4e 及后续任务仍按 §2 推进。

## 8. E4d 实施与独立 Main 证据（2026-12-29）

[PR #234](https://github.com/valuetodays/lanlink/pull/234) 依次提交 [实施设计](https://github.com/valuetodays/lanlink/commit/b0d6eef3850fab4599963ffdbb73ee6fe28242c0)、正式分页与隔离映射、CI 拆分。分支 789861a099fbf96ca2bd94ea76514dd4bc9549f1，合成检出 e40a6905e4cde5ce93cc96ea519137a988ffdef9。[产品 #634](https://github.com/valuetodays/lanlink/actions/runs/52466250987)、[Desktop #281](https://github.com/valuetodays/lanlink/actions/runs/52466251030) 通过。独立 Main 94d51a23881c30654eb0e9b4163e1e0a5ffd6db6，[产品 #635](https://github.com/valuetodays/lanlink/actions/runs/52469498052)、[Desktop #282](https://github.com/valuetodays/lanlink/actions/runs/52469498006) 均通过。以上对应仓库正式默认值，未发布新版，未更换实机固定候选。

### 8.1 正式路径

Linux 每轮最多两数据页，Windows 一页。两轮双平台均执行 default_snapshot_budget_and_partial_write，首次限写 7 字节后交回，恢复后分别核对 64、32 行进度及释放。Linux 65 行尾页、满表慢读与停止、原生背压及回收检查通过。保留原轮询、单快照、明确忙拒绝和所有截止时间。只有隔离构建使用 lanlink_ci_single_page，未新增用户配置。Windows D2c 仍仅有拒绝保护证据。

每轮 E4a 原生单测子进程各 10 例，4096 行从查询提交到完成帧，单位 ms。原生测试通过 fixture 对比，E4b 的 multi2 另直接执行工作区 Release Daemon。

| 轮次 | 一页对照 | 两页默认 | 上下文切换（一页 / 两页） |
| --- | ---: | ---: | ---: |
| PR | 6476.872 | 3267.097 | 129 / 65 |
| Main | 6489.712 | 3278.967 | 129 / 65 |

E4b 按 §4 的 256 条合成记录复测，两轮合计每档 16 对。两档 Desktop 均 16/16。350 ms 组 users 双成功从 0/4 到 4/4，650 ms 组均为 2/2。两档 CLI 发送均为 6/8，12 次成功均核对 UDP 和 ACK，零偏移查询和发送仍全部是 CLI 收到明确拒绝。成功发送观察到进程完成耗时一页 657.051～707.960 ms、两页 459.466～504.937 ms。该值包含预检和进程开销。收益在于缩短占用，不能承诺同时到达时的公平性。E3c4～7 保留原一页条件，E3c6 后位分别成功 8/16、9/16，E3c7 两轮各 18/18 判定一致。

### 8.2 专项作业

按 desktop.yml 准备依赖和 Release 产物，分别执行 `python tools/p03-05/first_send.py --suite streams`、`python tools/p03-05/first_send.py --suite snapshots`。下表为日志首尾跨度 / 脚本单调时钟耗时，单位秒，不含排队。streams 两轮均执行全部 18 个 E3c1 组合；snapshots 两轮均有三档压力、到达、时序、分页、设备争用和两页公平性记录。无参数顺序全量入口保留，本批 CI 验证分组入口。

| 作业 | PR | Main |
| --- | ---: | ---: |
| 首发与消息流 | [921.23 / 758.053](https://github.com/valuetodays/lanlink/actions/runs/52466251030/job/162306857763) | [956.13 / 768.624](https://github.com/valuetodays/lanlink/actions/runs/52469498006/job/162317464862) |
| 快照与并发 | [377.85 / 252.115](https://github.com/valuetodays/lanlink/actions/runs/52466251030/job/162306857481) | [575.00 / 281.149](https://github.com/valuetodays/lanlink/actions/runs/52469498006/job/162317465184) |

独立 Ubuntu Desktop 主作业仍接近 25 分钟预算，[PR](https://github.com/valuetodays/lanlink/actions/runs/52466251030/job/162306857868) 约 22 分 52 秒、[Main](https://github.com/valuetodays/lanlink/actions/runs/52469498006/job/162317465126) 约 21 分 46 秒。拆分增加并行构建成本，未证明整体 CI 分钟数下降。后续 E4e 优先复核 ACK 超时重试、撤销、断开和异常恢复，不向该主作业继续堆叠长测。P02、P03 保持开放。
