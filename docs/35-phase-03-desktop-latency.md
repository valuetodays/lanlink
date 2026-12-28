# P03.05E · 常驻 Desktop 延迟与调度优化验证

## 1. 基线与观测缺口（2026-12-28，设计待实施）

起点 main `16ed71f923a8f04935a9b20191109875a575f229`，产品提交 `ba8e2724ea03fb1ceb7f43f371a9c0acbb80124a`。独立 [产品 #553](https://github.com/valuetodays/lanlink/actions/runs/52134061196)、[Desktop #236](https://github.com/valuetodays/lanlink/actions/runs/52134061291)、[文档 #555](https://github.com/valuetodays/lanlink/actions/runs/52135862325) 均已通过。详见 [D 的证据及决策](34-phase-03-poll-comparison.md#5-结论与决策)。

- Linux Daemon 的 run_until 仍是每轮处理后休眠 50 ms，Windows 为 10 ms。D 的 10 ms 隔离组一次性 CLI 发送 p50 为 72.797 ms，对照为 361.713 ms；短期空闲 CPU 不能替代长期耗电证据。
- [Desktop::update](../apps/desktop/src/main.rs) 先轮询状态和 LiveDevices，再绘制，默认每 100 ms 请求重绘，状态查询忙时 50 ms。LiveDevices 的设备快照最小查询间隔 250 ms 是另一条链路，不应混为文本发送等待。
- [Inbox::compose / Outbox::submit](../apps/desktop/src/inbox/outbox.rs) 使用真实 egui 点击或 Enter、单独的发送线程、独立 IPC 请求；先写 Requesting 行，再由帧轮询受理结果。常驻接收线程通过 [TextSubscription](../apps/desktop/src/inbox/receive.rs) 转发终态和收件至有界邮箱，Inbox::poll 合并会话状态；终态可能早于受理回复，保持现有 early 关联和会话检查。
- 现有 [private_receive](../apps/desktop/src/inbox/tests/private_receive.rs) 已有合成输入、真实 IPC/UDP、逆序 ACK 和重发，但以 10 ms 间隔轮询测试状态，不代表原生窗口的 100 ms 空闲帧节奏。现有 Xvfb 窗口 smoke 也未测正式会话收发。不得直接将 D 的 CLI 百分位套到 Desktop。

## 2. 实施顺序及验收门禁

| 批次 | 范围 | 完成判据 |
| --- | --- | --- |
| E1a | 常驻 Desktop 会话路径基线、真实 Release Daemon，复用隔离对端 | 真实合成点击、IPC、UDP、匹配 ACK 和收件产出，数值覆盖及统计门禁 |
| E1b | 原生 eframe 窗口的更新/重绘基线；有需要再细化 E1a 分段 | 保留真实窗口和会话状态关联，明确可观测与不可观测边界；若环境不可行，记录缺口，不将 E1a 冒充原生显示 |
| E2a | 针对 E1 证据选择最简单的候选调度与失败边界 | 文档先行，分别评审 Desktop 邮箱唤醒和 Daemon 轮询，不提前认定最终方案 |
| E2b | 隔离构建验证所选方案，对照正式原版及固定短间隔 | 相同签出、输入、限额及构建设置，实验产物不归档、不添加公开运行参数 |
| E3 | 综合对照、负载及异常回归 | GUI/CLI 延迟、空闲 CPU、上下文切换、公平性、活跃/空闲转换及安全回归均有独立证据 |
| E4（条件） | 基于数据决定是否改变正式调度 | 解释收益与成本；若不值得则维持原版 |

逐批小 PR；涉及产品、测试或 CI 的批次必须双平台产品及 Desktop CI 通过才合并，再复核独立 main。仅文档改动按原工作流的路径触发及必需检查处理。证据另行归档，失败样本不得选择性重跑或删除。E1～E3 期间不修改正式调度策略。

## 3. E1a 详细设计

### 3.1 复用与隔离

以 [verify-linux-isolation.py](../tools/p02-04/verify-linux-isolation.py) 的 foreground、measure_text、既有 Desktop 测试进程入口为基础。使用正式 Release Daemon、私有网络/挂载命名空间、私有 tmpfs、临时账户与 journal、允许及排除 veth；原版 Release CLI 只作控制和状态查询。Desktop 测试目标复用实际 Inbox、Draft、Outbox、接收线程和 egui Context，使用同一进程与同一显式订阅跨多条文本。该目标优先锁定 Release 测试 profile 并严格选取 Cargo 返回的 executable，不能冒充正式分发 binary。未具备隔离条件直接调用必须在 IPC 前拒绝；不新增产品命令行选项或默认授权。

每轮三批，每批独立启动和显式授权，预热一对、统计十对；收、发交替，起点间隔至少 600 ms、不赶进度。保持原限流，断言每次 epoch、序号、线包号、正文、对端 ACK、会话行和排除链路安静。末尾执行真实 peer EXIT、订阅退出、历史清空及状态关闭、正常停止、端口回收与日志脱敏。只保留合成输入，报告不写正文、端点或身份。若使用现有 fixture 的固定 epoch，应改为显式校验当前 epoch 和 journal 保留号段，不改变身份规则。

### 3.2 计时边界

均使用单调时钟和非负整数纳秒。同进程的 Instant 差值可直接相减；跨进程不可直接比较 Rust Instant 与 Python monotonic_ns，外层由控制器按自己时钟记录指令到观察标记，内部段由各进程独立报告。管道需要校验读写、行缓冲和边界；控制器往返含协调开销，不视为 UDP RTT。

| 出站观察点 | 定义 |
| --- | --- |
| G0 | 合成有效点击/Enter 的 dispatch 起点，不含进程启动、授权或输入正文准备 |
| G1 | compose 调用实际 submit / 生成 Requesting 行 |
| W0/W1 | 发送线程进入 IPC send / 获得受理结果 |
| R1 | 常驻接收线程读取对应匹配 ACK 终态并投递 |
| M1 | 帧中 Outbox 并入匹配终态（早到 ACK 也必须正确关联） |
| G2 | egui FullOutput 出现正确会话行和 ACK matched 标签 |

W0 至 W1 含本地 IPC 建连、请求、Daemon 处理与回复；R1 含 UDP 发送/对端 ACK、Daemon 及订阅等待，与 W1 可能重叠，不强制按顺序或相加。G1 至 W0 是调度等待；M1 必须在有效回复与终态均就绪后，分别记录两个门槛及帧消耗差值。若首次仅实现 G0/G2 及外部 wire 标记，明确其余点未测，下一增量再加；不伪造或从全程时差反推 Daemon/UDP 内部耗时。探针限测试构建，避免为记录而添加睡眠、锁或改变授权。

入站由控制器记录对端发出指令前到对应会话输出标记；进程内单独记录 ReceiveNext 返回/邮箱投递至 Inbox::poll 应用及 FullOutput 生成。实际 UDP 数据报与本地 ACK 别行核验；注意发送本地 ACK 并不证明 GUI 已绘制。E1a 首先可用现有 10 ms headless 测试帧作为功能基线，再以与产品相同的 100 ms 空闲 cadence 为可重复对照（不是原生帧测量）；实际帧间隔另记录。不因采样改正式 GUI 的 repaint 策略。

### 3.3 报告与门禁

逐条保留批次、样本序号、各同钟区间、外层耗时和实际帧间隔；单独声明缺失阶段与预热。每组固定 30 对，最近秩 p50/p95/最大及样本数，禁止把百分位相加；测试统计核验顺序、非负数、缺样、多样、错会话、错匹配和倒退。记录 UTC 起止、实际耗时、退出码、构建 profile、提交及 PR/独立 main 运行号。报告固定标签而非日志正文。无固定毫秒阈值；任何不匹配、提前退出、超时、漏样、额外样本、排除流量或清理失败都失败。原 B/C/D、自动化及固定候选检查原样执行。预计 E1a 添加约 1～2 分钟专项（不含可能新增的 Release test 编译，真实耗时归档后修订）。

## 4. E1b 原生窗口

优先复用现有 Xvfb/native smoke 基础设施，保留实际 Desktop::update、LiveDevices、会话操作和渲染，使用私有显示服务并确保仍处于授权隔离命名空间。仅测试构建驱动合成动作，不向正式产品增加控制接口。若涉及 chroot 的显示/socket 或字体隔离，先验证资源和权限，不为可达性放宽隔离。分别记录事件注入、update 应用状态、绘制输出及原生窗口可观测时点；若只能证实形状生成或 frame callback 返回，不能称为已呈现在显示器，更不能称为真实用户感知延迟。无实际像素/呈现反馈时将显示时点标为未测，实机验证保留。

## 5. E2/E3 评估约束

E1 后先定位 Desktop 邮箱等待与 Daemon 固定休眠的相对贡献；优先评估后台结果触发有界 repaint（保留截止时间和空闲 fallback）与 Daemon 可移植的按需/有界就绪推进。若标准库跨平台唤醒无法覆盖 native IPC、UDP、stop 和截止时间，不强加复杂事件框架；可按数据评估有界活动期短间隔与闲时回归原版，但必须区分无法及时唤醒的首条操作。禁止忙等，不放宽每轮处理上限、授权、超时、重试或队列容量。

候选与 Linux 50 ms 正式原版、10 ms 固定短间隔、必要时 20 ms 对照，PR 和独立 main 改变执行顺序。原有双订阅、撤销计时、CPU/上下文切换工具复用，增加 Desktop 常驻客户端的进程指标并区分 Daemon / Desktop。多客户端验证单发送与并发发送、慢读/公平性、空闲首条、持续流量、活跃回退、乱序 ACK、超时与重试、撤销、最后订阅失联、IPC 客户端强退、Daemon 异常退出和显式恢复。不能因性能修改引入隐式授权、自动重试或降级。必要时使用既有 600 秒 soak 并单独记录真实时长；短 CPU 样本不足以论证长期耗电。

## 6. 保留项

不替换 P02 #249 或 P03 #535 / Desktop #224；P02、P03 仍开放。Windows D2c 正例、普通账户、真实断链、飞秋和真实跨设备、IME、字体、真实托盘/通知/剪贴板/多屏/DPI 等实机验收仍暂缓。ACK 匹配不证明身份、送达或已读。图片、文件、群聊、持久会话暂不开展。

## 7. E1a1 首个增量（自动化通过）

先实施 100 ms headless cadence 的会话输出基线，不改产品。Desktop Release test 与正式 Release Daemon 共用已隔离的 native IPC；将 chroot 内的私有 IPC 目录 bind 到同一私有 tmpfs 中的固定端点，保留 Desktop 原隔离检查，三批均撤销后解挂载再停止 Daemon。不会挂载宿主 IPC。控制器复用 D 的 sample-discover/in/out 报文验证及 journal 编号，逐批显式激活。使用真实 Draft/Inbox/Outbox 和 egui 点击，验证最新会话正文、对应终态与 FullOutput 文本，不声称屏幕呈现。

每批 11 对（索引 0 预热，1～10 统计）；每对起点间隔至少 600 ms。收到 ARMED 后，控制器记录至真实 wire 校验及客户端输出标记均通过的时间；出站子进程内部记录点击 dispatch 至 ACK 状态输出，入站为 arm 至收件输出，另记最终等待帧的实际起点间隔。两种时钟及边界不相减；输入准备、进程启动和授权不计入内部出站。空闲等待控制指令时测试进程不模拟原生连续重绘。W0/W1、R1、M1 尚未分别打点，10 ms cadence 对照与原生窗口留后续。仅合成数据，报告记录逐条纳秒、最近秩统计、UTC 和耗时。测试目标 Release 编译，不作为分发二进制。

双平台常规 Rust 格式、Clippy、单元测试与统计测试保持；Ubuntu 另验证 Release 测试直接执行拒绝和有界隔离控制器。

## 8. E1a1 实测与复核（2026-12-28）

[PR #201](https://github.com/valuetodays/lanlink/pull/201) 前两次 Desktop 运行均未开始 E1a 采样。[#237](https://github.com/valuetodays/lanlink/actions/runs/52201310629) 在 rustfmt 检查失败，按差异修正两处换行。[#238](https://github.com/valuetodays/lanlink/actions/runs/52201420263/job/161423858498) Ubuntu 在 Release 测试程序路径断言失败。改为检查本次 Cargo 唯一测试目标、优化等级 3、关闭调试断言及与分发程序不同的路径。两次失败提交均列入[脱敏明细](acceptance/p03-05e1a1-desktop-latency.json)的 excluded。

- PR head `07db7e2235365ece391ddd18a84c0a6662fcdf3c`，合成签出 `6e5f2aba25263cc6a57e66ec4387620ef658a708`。[产品 #560](https://github.com/valuetodays/lanlink/actions/runs/52203448027) 与 [Desktop #239](https://github.com/valuetodays/lanlink/actions/runs/52203448125) 双平台成功。
- 独立 main `a864565536eae3f090722799abcad0a2c7d85aba`。[产品 #561](https://github.com/valuetodays/lanlink/actions/runs/52204534747) 与 [Desktop #240](https://github.com/valuetodays/lanlink/actions/runs/52204534809) 双平台成功。专项限 Ubuntu 22.04。复跑入口为 Desktop client 的 `python tools/desktop/verify_status.py`，需工作流前置构建与专用 CI 账户。

两轮各 3 批，每批去掉 1 对预热后保留 10 对。各轮 30/30 收、30/30 发，三次会话号 1、2、3 和首包号 1、4097、8193 均通过检查。每批均验证撤销、清空、关闭、端口回收和排除链路，日志脱敏检查通过。PR / main 专项循环分别耗时 25.450 / 25.463 秒。明细保留 UTC 起止、耗时、退出码及原始行。按批次与序号检查覆盖后，各列独立排序取第 15、29、30 项，复算与日志相符。下表单位为 ms。

| Ubuntu 日志 | 测量区间 | p50 | p95 | 最大 |
| --- | --- | ---: | ---: | ---: |
| [PR #239](https://github.com/valuetodays/lanlink/actions/runs/52203448125/job/161430339585) | 控制器收件 | 200.139 | 200.189 | 200.224 |
| [PR #239](https://github.com/valuetodays/lanlink/actions/runs/52203448125/job/161430339585) | 准备就绪至收件输出 | 200.108 | 200.173 | 200.173 |
| [PR #239](https://github.com/valuetodays/lanlink/actions/runs/52203448125/job/161430339585) | 收件末帧间隔 | 100.069 | 100.072 | 100.074 |
| [PR #239](https://github.com/valuetodays/lanlink/actions/runs/52203448125/job/161430339585) | 控制器发件 | 200.421 | 200.550 | 200.573 |
| [PR #239](https://github.com/valuetodays/lanlink/actions/runs/52203448125/job/161430339585) | 点击至 ACK 输出 | 200.371 | 200.498 | 200.515 |
| [PR #239](https://github.com/valuetodays/lanlink/actions/runs/52203448125/job/161430339585) | 发件末帧间隔 | 100.069 | 100.073 | 100.076 |
| [main #240](https://github.com/valuetodays/lanlink/actions/runs/52204534809/job/161433854529) | 控制器收件 | 200.198 | 200.317 | 200.335 |
| [main #240](https://github.com/valuetodays/lanlink/actions/runs/52204534809/job/161433854529) | 准备就绪至收件输出 | 200.166 | 200.280 | 200.298 |
| [main #240](https://github.com/valuetodays/lanlink/actions/runs/52204534809/job/161433854529) | 收件末帧间隔 | 100.093 | 100.119 | 100.122 |
| [main #240](https://github.com/valuetodays/lanlink/actions/runs/52204534809/job/161433854529) | 控制器发件 | 200.618 | 200.802 | 200.810 |
| [main #240](https://github.com/valuetodays/lanlink/actions/runs/52204534809/job/161433854529) | 点击至 ACK 输出 | 200.563 | 200.728 | 200.753 |
| [main #240](https://github.com/valuetodays/lanlink/actions/runs/52204534809/job/161433854529) | 发件末帧间隔 | 100.098 | 100.120 | 100.122 |

两轮每批第 1 个计入统计的收件约 100 ms，其余 9 个约 200 ms。出站均约 200 ms。入站命令在测试帧后发出，末帧间隔约 100 ms，固定采样节奏和滚动区域可见性都可能影响结果。这里测到 egui 输出中满足裁剪检查的文本，无法据此拆分 IPC、Daemon、UDP、邮箱与布局等待，也无法推断原生屏幕显示延迟。ACK 匹配不证明身份、送达或已读。

E1a1 自动化通过。下一步补测工作线程、终态投递、会话应用与不同帧间隔，再评估原生窗口。维持正式调度和 §6 的候选及实机边界。

## 9. E1a2 分段与帧间隔对照设计

沿用 §7 的真实收发、会话及隔离校验。每档重新创建隔离环境，PR 先 100 后 10 ms，main 反序，每档三批各预热一对再取十对。正式 Linux Daemon 固定 50 ms。仅 Linux 测试目标记录时间，专用进程串行处理单条，按 epoch、包号或受理序号核验。正式二进制无测量入口。

从准备收件或点击起算，记录提交前、发送线程进入和返回 IPC、接收线程准备投递消息或匹配终态、首次 poll 后模型满足、首次输出满足正文与裁剪检查的单调时间。投递前到模型包含投递和等待帧。ACK 与受理回复可交错，以较晚者计算两项都就绪后的等待。统计模型已经满足但输出尚未通过的帧数。每行校验时序，禁止跨时钟相减。比较同一档内的模型时间和输出时间，不能单凭差额认定某一布局函数是根因。保留 §6 所有边界。

## 10. E1a2 实测与结论

- [PR #203](https://github.com/valuetodays/lanlink/pull/203) head `53b2ca5ae8d65fea61f65d6ef55321b875036b2d`，合成签出 `2976e87a3d0b894c8cc3c8b59b2e671965ef8009`。[产品 #564](https://github.com/valuetodays/lanlink/actions/runs/52212840999)、[Desktop #241](https://github.com/valuetodays/lanlink/actions/runs/52212840934) 双平台通过。[Ubuntu 专项](https://github.com/valuetodays/lanlink/actions/runs/52212840934/job/161460512876) 先 100 后 10 ms。
- 独立 main `0273b2169113d53ba48215c89e157fb44c1ccfc7` 的 [Desktop #242](https://github.com/valuetodays/lanlink/actions/runs/52214124397) 双平台通过。[Ubuntu 专项](https://github.com/valuetodays/lanlink/actions/runs/52214124397/job/161464640906) 先 10 后 100 ms。[产品 #565 首次 Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52214124420/job/161464640876) 在 snapshot_tests::native_discovery_source_revocation 的 peer-view 查询超时（snapshot_tests.rs:481，发出 revoke 前，78 通过、1 失败、4 忽略）。Windows 成功。同一提交仅请求复跑失败作业，[第二次 Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52214124420/job/161466156930) 该用例及产品门禁通过。未调整超时或断言，首次超时根因未定。Desktop 采样没有重跑选优。
- [脱敏明细](acceptance/p03-05e1a2-frame-stages.json) 保留每档 UTC、耗时、各 30 对原始数据及统计。两轮共 120 对（排除 12 对预热），12 次会话均检查编号、撤销、关闭与资源回收。复核批次、索引、时序、额外帧计数，各列最近秩第 15、29、30 项与日志一致。复跑入口同 §8，双平台统计测试用 `python -m unittest discover -s tools/p03-05 -p 'test_*.py' -v`。

下表单位 ms。前四个耗时列均为 p50。投递前从准备收件或点击开始，到消息或匹配 ACK 即将进入邮箱。就绪至模型从投递前与 IPC 回复中较晚者起算，至首次满足条件的 poll 返回。模型至输出计至通过 §7 检查。末列统计模型满足后至少有一帧未通过可见性检查的样本。分位数不可相加。

| 运行 | 帧间隔 | 方向 | 投递前 | 就绪至模型 | 模型至输出 | 全程 | 全程 p95 | 额外等帧 |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| PR | 100 | 收件 | 25.789 | 73.823 | 100.264 | 200.160 | 200.223 | 27/30 |
| PR | 100 | 发送 | 129.690 | 70.415 | 0.204 | 200.449 | 200.558 | 0/30 |
| PR | 10 | 收件 | 26.730 | 4.508 | 10.164 | 40.247 | 60.409 | 27/30 |
| PR | 10 | 发送 | 135.624 | 3.828 | 0.106 | 141.159 | 151.042 | 0/30 |
| main | 10 | 收件 | 25.396 | 4.614 | 10.198 | 40.284 | 70.346 | 27/30 |
| main | 10 | 发送 | 89.490 | 4.974 | 0.132 | 91.226 | 141.462 | 0/30 |
| main | 100 | 收件 | 23.358 | 75.994 | 100.275 | 200.147 | 200.214 | 27/30 |
| main | 100 | 发送 | 126.815 | 64.724 | 0.217 | 200.478 | 200.718 | 4/30 |

两轮每档收件均为每批首条统计样本同帧通过，随后 9 条模型已更新，下一帧才满足输出检查。108/120 条的额外一帧发生在状态更新之后。固定节奏、历史行增长和裁剪检查影响观测，尚未单独证明滚动布局的因果作用。发件只有 main 100 ms 档的 4 条额外等一帧。

main 100 / 10 ms 两档提交至线程进入 IPC 的 p50 为 0.116 / 0.103 ms，IPC 调用为 25.404 / 35.535 ms。10 ms 档两轮 ACK 投递前 p50 相差约 46 ms，发送全程差约 50 ms。收发交替使发送相对 Daemon 轮询的起点也可能变化。不能将全程差额全部算作重绘收益，尚未单测 UDP 或 Daemon 内部。采样仅为 Ubuntu headless 输出，保留原生窗口 E1b、§6 实机边界及正式策略。下一步在原生窗口核对实际重绘请求与最新行可见性。

## 11. E1b 原生会话实施设计

Ubuntu Release 测试进程在原网络、挂载及用户隔离检查通过后运行 eframe/X11。每批在私有 tmpfs 下使用独立 HOME、运行目录和 Xvfb（禁 TCP、软件绘制），沿用 smoke 的无托盘、无单实例模式。仅 Linux dev 依赖复用锁内 winit，以便 libtest 工作线程启动事件循环。保留 Desktop::update、LiveDevices 查询、真实快照中的唯一目标、会话窗口和默认重绘请求。测试窗口放大以容纳输入区。用原合成按钮显式订阅，测试选择已发现目标，控制线程只传指令，UI 不阻塞等指令。收件准备就绪后由对端发包，发送以合成粘贴准备草稿，再注入聚焦的 Enter。无产品驱动接口。

沿用 E1a 两方向逐条校验、每批预热一对再测十对、三批独立进程、排除链路、撤销清空、日志与时间边界。区分控制器外层、窗口收件武装或发送 Enter 注入、工作线程、首次观察模型、正文（发送另需同一行 ACK 标签）与裁剪区相交的 update 返回。单调钟只在各自进程求差。计数为 update 回调，可能包含同一帧的多次布局。观察窗口布局与可见区域相交，未测 GPU、合成、物理显示或真实键盘，不能将其等同于 E1a 的 FullOutput。仅测正式调度，未对性能设硬阈值。保留原双档 headless 和全部失败门禁。

## 12. E1b 原生窗口证据（2026-12-28）

[PR #205](https://github.com/valuetodays/lanlink/pull/205) 最终头 `e54c8e204cc2c0d4b15cd093cd2b2f2a012d1b4a`，[产品 #570](https://github.com/valuetodays/lanlink/actions/runs/52221371357)、[Desktop #245](https://github.com/valuetodays/lanlink/actions/runs/52221371502) 双平台通过。合并 `dddbbdaacdd05633118ee5f6fc0debbc4aac842a` 后独立 main [产品 #571](https://github.com/valuetodays/lanlink/actions/runs/52222890310)、[Desktop #246](https://github.com/valuetodays/lanlink/actions/runs/52222890225) 双平台通过。性能仅 Ubuntu 22.04 Release 测试窗口，960×960，Xvfb 软件绘制，真实 Release Daemon 50 ms。[PR 原始记录](https://github.com/valuetodays/lanlink/actions/runs/52221371502/job/161487844280) 04:14:50.965～04:15:17.629 UTC，26.664 s；[main 原始记录](https://github.com/valuetodays/lanlink/actions/runs/52222890225/job/161492714243) 04:27:13.762～04:27:40.343 UTC，26.581 s。搜索 `[END] P03.05E1b`，每轮三批各 1 对预热 + 10 对有效，合计 60 对有效及 6 次撤销，批首包号 1/4097/8193。排除链路静默、日志检查、closed、进程退出和端口释放均通过。

| 单进程测量，ms，p50 / p95 | PR | main |
| --- | ---: | ---: |
| 收件武装至正文相交的 update 返回 | 168.642 / 169.045 | 168.468 / 168.849 |
| 收件武装至工作线程投递前 | 27.126 / 52.272 | 31.230 / 47.044 |
| 收件投递前至首次观察模型 | 54.817 / 72.253 | 52.712 / 71.018 |
| 收件模型至相交 | 84.171 / 84.342 | 84.069 / 84.268 |
| Enter 注入至正文及匹配 ACK 相交 | 168.806 / 169.284 | 168.623 / 170.976 |
| 注入至提交 | 0.341 / 0.420 | 0.293 / 0.385 |
| 提交至工作线程进入 IPC | 0.113 / 0.141 | 0.109 / 0.129 |
| IPC 调用 | 27.020 / 52.368 | 26.950 / 47.142 |
| 注入至 ACK 终态投递前 | 101.543 / 151.916 | 96.052 / 149.183 |
| IPC 返回与终态投递前两者较晚者至模型 | 22.286 / 70.696 | 20.122 / 72.595 |
| 发送模型至相交 | 0 / 84.226 | 0 / 84.120 |

模型与相交均在 Desktop::update 返回处记时，0 代表同一回调。两轮各 27/30 条收件（均为各批有效第 2～10 条）、发送分别 8/30 和 10/30 多一次回调，无更多次。main 收/发最后两次 update 起点间隔 p50 为 84.117 / 84.136 ms。合成聚焦粘贴发生在发送计时前，控制命令等待不含在内。收件按回调武装，包含对端控制开销，有相位偏差。分位数不能相加。未测真实呈现，不能将这些结果外推到真实用户、Windows 或 CLI。

[Desktop #243](https://github.com/valuetodays/lanlink/actions/runs/52218630472) 和 [#244](https://github.com/valuetodays/lanlink/actions/runs/52219999793) 均在首批撤销检查失败，#244 退出 101，未记录 reset，均剔除。早期断言要求 UI 保留 Disconnected，实际 LiveDevices 失效可清空错误。改在工作线程结束处直接核实 Disconnected，另验 worker 消失、session 和历史清空、无其他 UI 错误、Daemon Closed、唯一清空标记和 libtest 成功。成功两轮共六次 UI error 均为空，符合失效路径；早期日志不足以回溯具体 panic 行。未改产品撤销逻辑。

## 13. E2a 首个单变量对照

先检验新行追加时请求一次额外重绘，能否消除滚动区最新行的额外等待。仅 Linux 测试构建，在原生窗口中比较原版和按历史长度增长触发一次 ctx.request_repaint()，不循环追逐不可见行，不改变焦点、滚动位置、定时回退、工作线程和 Daemon。仅限本实验未发生淘汰的 22 行，不能直接作为正式实现。PR 原版在前，main 反序，均沿用 §11 样本和每条断言。分别看模型至相交、从起点到相交、最后回调间隔及额外回调次数。若额外回调仍存在但耗时明显降低，区分布局次数和等待成本。发送 ACK 及 IPC 相位可能随收件完成时间变化，不能作为独立因果结论。此后再评估工作线程唤醒、Daemon 对照及 §5 资源和稳定性，不决定上线。

## 14. E2a 原版和追加重绘实测（2026-12-28）

[PR #207](https://github.com/valuetodays/lanlink/pull/207) 头 `ae4dc022439e0ff48e92b214c057605c206c1fe1`，双平台 [产品 #574](https://github.com/valuetodays/lanlink/actions/runs/52225667918)、[Desktop #247](https://github.com/valuetodays/lanlink/actions/runs/52225667951) 通过。独立 main `5b89ce414b93fb9f7744d80a4588634a284235a3` 双平台 [产品 #575](https://github.com/valuetodays/lanlink/actions/runs/52227032417)、[Desktop #248](https://github.com/valuetodays/lanlink/actions/runs/52227032337) 通过。仅 Ubuntu Xvfb 计时，使用 §11～12 边界，每格每方向 30 条，剔除每批一对预热，合计 120 对有效收发、12 批撤销清空及退出检查。原版每批额外请求 0 次，追加版每批 22 次（含预热），无失败批次。每个方向均由同一测试窗口按顺序交替执行。

- [PR 明细](https://github.com/valuetodays/lanlink/actions/runs/52225667951/job/161501584459) 原版 04:47:58.191～04:48:24.765 UTC（26.574 s），追加 04:48:25.490～04:48:52.095（26.604 s）。
- [main 明细](https://github.com/valuetodays/lanlink/actions/runs/52227032337/job/161505940748) 追加 05:00:29.828～05:00:56.314 UTC（26.486 s），原版 05:00:57.016～05:01:23.490（26.474 s）。日志分别检索 `[END] P03.05E2a` 和 `[END] P03.05E1b`。

| ms，p50 / p95 | PR 原版 | PR 追加 | main 原版 | main 追加 |
| --- | ---: | ---: | ---: | ---: |
| 收件武装至相交 | 168.251 / 168.455 | 91.289 / 91.378 | 168.605 / 168.927 | 93.291 / 93.749 |
| 收件武装至模型 | 84.248 / 84.389 | 84.265 / 84.378 | 84.485 / 84.685 | 84.549 / 84.700 |
| 收件模型至相交 | 83.980 / 84.073 | 6.946 / 7.182 | 84.105 / 84.249 | 8.796 / 9.119 |
| Enter 至正文与匹配 ACK 相交 | 168.431 / 171.559 | 181.906 / 182.154 | 168.773 / 215.217 | 186.166 / 187.848 |
| 发送 IPC | 26.262 / 46.497 | 31.231 / 54.819 | 27.089 / 51.916 | 28.277 / 50.316 |
| Enter 至终态投递前 | 130.726 / 148.137 | 131.436 / 156.620 | 129.394 / 148.648 | 130.965 / 152.685 |
| 发送就绪至模型 | 35.409 / 58.386 | 37.576 / 72.390 | 41.884 / 72.517 | 53.488 / 78.055 |

两轮两档均为 27/30 条收件多一次 update，均出现在各批有效第 2～10 条。main 收件中位耗时下降 44.67%，主要变化在模型更新后，模型前约 84 ms 基本不变。发送多一次回调分别为 1、0、0、0 条（按表格顺序）。main 发送中位耗时上升 10.31%，PR 同方向，两轮发送 p95 变化方向相反。测试只改变追加时的重绘请求，但收发交替、IPC 及 ACK 与重绘节奏相互影响，尚不能断言发送延迟增加来自哪一段。无物理呈现、长期功耗和 Windows 正例结论。

**判断** 保留单次重绘作为实验对照，暂不应用到正式产品。下一批 E2b 优先单独测收件投递后唤醒及终态唤醒，保留空闲回退和每轮处理上限，分别核对 IPC 回包与 ACK 先后、撤销和窗口销毁。随后按 §5 评估 Daemon 及资源对照。固定候选、未验收范围及正式策略不变。

## 15. P03.05E2b 工作线程唤醒设计（2026-12-28，实施前）

起点 `cded9ba0708d0b437a6849a87b06fa4711d58b29`。§14 的收件前半段包含对端、Daemon 和 UI 等待，不能把约 84 ms 全算作邮箱积压。假设投递完成时请求重绘能提前消费结果，但布局仍可能多一次 update。发送的两个输入彼此独立，提前显示一项未必能提前显示终态。

### 15.1 代码路径和边界

- `inbox/receive.rs::post` 先记 posting 时间，再 try_send。仅成功的 Message 或匹配实验的 AckMatched 事件可发出对应提示。Accepted、非终态、队满、断开均不提示。保留独立结束通道和结束优先级。
- `inbox/outbox.rs::submit` 的 desktop-text-send 在线程中执行 IPC，成功将返回值送入容量 1 的通道后才提示。IPC 函数返回时刻仍由 compose 闭包记录。提示不代表 IPC 成功或已送达。
- Inbox::poll 先 poll outbox，再处理订阅。IPC 先到时按完整 MessageId 等待匹配，ACK 先到时使用已有有界 early 缓存，不能提前显示成功。比较现有 IPC 返回、终态投递前两个单调钟标记，分别计数先后及相等；这是工作线程观察顺序，不等于网络到达或 UI 消费顺序。保留两种顺序、过期、迟到、拒绝、重复和 reset 的回归测试，未观测到的顺序不得算作原生实测。
- 唤醒代码仅在 Linux test 编译，且仅 exact 原生测量进程安装。使用窗口持有的 egui Context，后台只调用 request_repaint，不替换 eframe 回调。窗口退出释放注册，不持有 Desktop、正文或 IPC 句柄。每个成功投递至多提示一次，同次 update 前合并重复提示，消费前解除合并标记。无新增轮询、睡眠、等待线程或 UI 阻塞 IPC。保留 main.rs 的 100/50 ms 回退、所有原有截止时间、队列容量、撤销和授权限制。

### 15.2 小批次和判据

1. B1 在 timing 邻近模块实现窗口期注册和提示，覆盖重复提示、重新武装、关闭、失败投递与异常释放。复核 inbox 取消、断开清空和 outbox 双序测试。只修改测试路径，不改变正式调度。
2. B2 在 native.rs、tools/desktop/verify_status.py、tools/p02-04/verify-linux-isolation.py 接入 **native、append、receive、reply、ack** 五个互斥档，PR 正序、main 反序。后面三档分别仅启用一个来源，不叠加 E2a。每档按 §11～12 三个新进程，每批 1 对预热和 10 对有效样本。核对每批追加请求 0 或 22、单源投递提示 11（含预热）、顺序总数、撤销断开、历史清空、退出和超时。保留原 headless、隔离、无正文检查及逐条失败门禁。
3. B1、B2 可在同一实验 PR 分提交，双平台产品及 Desktop 全绿后合并，独立 main 再验。按 §14 报告各方向 p50/p95、模型前后、额外回调、发送就绪后等待及先后分布。区分请求次数和实际 update，不将布局相交当物理呈现。仅 Ubuntu Xvfb 做时延实验。测试异常先定位并记录，不筛掉慢样本。
4. B3 根据单源数据决定是否另测组合及 E2a 叠加。若有收益，再按 §5 对照 Daemon、资源、公平性与失联恢复。窗口释放和管道断开测试不能替代真实进程强退、真实 LAN 或长期资源测试。固定候选和 §6 保留项不变。

## 16. E2b B1/B2 单源唤醒实测（2026-12-28）

[PR #209](https://github.com/valuetodays/lanlink/pull/209) 头 `d7e5972ed59314d6eebaff6acfa4afbe0158da07`，双平台 [产品 #578](https://github.com/valuetodays/lanlink/actions/runs/52232558684)、[Desktop #249](https://github.com/valuetodays/lanlink/actions/runs/52232558589/job/161523476307) 通过。独立 main `a9d3c46b6a43c0f282fb08f1f2c9cdfb5ba3ef99` 双平台 [产品 #579](https://github.com/valuetodays/lanlink/actions/runs/52234213324)、[Desktop #250](https://github.com/valuetodays/lanlink/actions/runs/52234213223/job/161528695785) 通过。Desktop 链接直达 Ubuntu 日志。按 §15 通过 Desktop workflow 的 `python tools/desktop/verify_status.py` 执行，原生 Release 测试、Xvfb、真实隔离通信。检索 `[END] P03.05E` 查看逐条数据和 UTC 起止。

各行按执行顺序，时间分位为 ms p50 / p95，最后一列为该档三批总耗时。每行 30 对有效收发，合计 300 对、30 批撤销清空及退出。含预热每批 append 追加请求 22 次，三个单源档各发 11 次工作线程请求，其他来源 0。工作线程请求数是应用调用计数，不代表底层实际帧数。

| 轮次 / 档 | 收件至相交 | 收件投递前至模型 | 收件模型至相交 | 发送至相交 | 发送就绪至模型 | 多一次或以上 update 收/发 | 秒 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| PR native | 168.240 / 168.473 | 50.530 / 75.966 | 83.979 / 84.060 | 168.425 / 215.573 | 40.476 / 65.803 | 27 / 0 | 26.476 |
| PR append | 91.284 / 91.419 | 47.733 / 65.879 | 6.984 / 7.166 | 182.016 / 182.431 | 35.411 / 70.391 | 27 / 0 | 26.536 |
| PR receive | 18.553 / 54.164 | 0.540 / 0.636 | 6.778 / 7.013 | 168.404 / 171.804 | 40.545 / 44.445 | 27 / 0 | 26.492 |
| PR reply | 168.252 / 168.402 | 40.565 / 75.826 | 83.983 / 84.052 | 185.832 / 187.102 | 72.895 / 76.130 | 27 / 0 | 26.638 |
| PR ack | 168.282 / 168.452 | 58.323 / 75.679 | 83.997 / 84.051 | 131.628 / 146.843 | 0.613 / 0.676 | 27 / 1 | 26.590 |
| Main ack | 168.565 / 168.822 | 62.877 / 78.170 | 84.094 / 84.269 | 127.287 / 147.456 | 0.808 / 1.132 | 27 / 0 | 26.520 |
| Main reply | 168.674 / 168.990 | 42.535 / 75.861 | 84.163 / 84.342 | 186.538 / 229.971 | 76.196 / 80.343 | 27 / 0 | 26.912 |
| Main receive | 18.638 / 49.651 | 0.816 / 4.957 | 8.584 / 8.923 | 168.757 / 174.388 | 44.840 / 60.699 | 27 / 0 | 26.537 |
| Main append | 93.248 / 94.075 | 55.329 / 75.432 | 8.816 / 9.524 | 186.047 / 186.894 | 57.319 / 77.672 | 27 / 0 | 26.475 |
| Main native | 168.616 / 168.996 | 52.654 / 73.724 | 84.102 / 84.322 | 168.842 / 220.532 | 42.665 / 67.662 | 27 / 0 | 26.480 |

- 两轮各 150 条有效发送均为 IPC 返回标记先于 ACK 投递前标记，反序与相等均 0。早到终态、迟到回包、断开清空、队满、弱引用释放、并发合并及模拟 unwind 由单测覆盖。没有验证真实系统强杀或 ACK 先到的原生时延。
- 收件唤醒使投递前到模型及后续布局等待同时缩短，多一次 update 的行数未降。即使没有追加请求也观察到短间隔，不能据此断言框架具体合并机制。ACK 唤醒使发送就绪至模型 p50 下降至 1 ms 内。单独 reply 的发送 p50 两轮上升，p95 方向不同。时间包含相位和调度影响，不能把投递前时间戳当作入队完成时间。

### 16.1 B3 组合验证计划

保留五档和正反序，增加第六档 `receive-ack`，只允许 Message 和 AckMatched 共用一个窗口提示门。每批交替样本应有 22 次工作线程请求，追加请求 0。单测验证两个来源在同一次 update 前共用上限且不接受 IPC 回包。沿用 §15 独立门禁。比较两方向及就绪至模型，若收件仍接近 receive、发送仍接近 ack，则无需为这组数据叠加 E2a 或 IPC 回包。交替操作不能证明并发吞吐、空闲功耗或真实屏幕表现。
