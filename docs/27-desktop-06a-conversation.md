# 27 · Desktop 06A～06C 会话消息与后续研发顺序

2026-12-27 维护者确认。基线为 [PR #166](https://github.com/valuetodays/lanlink/pull/166) 合并提交 `c2601482d809e7aaa1cf4ff68943b4f9f0002515`，产品 Main #473，最近实际 Desktop #183。本文先确定计划，门禁结果另行记录。沿用 [Desktop 功能表](25-parallel-development-and-desktop-plan.md) §0 和 [P03 交接](26-phase-03-implementation-plan.md) §68。

## 1. 实机暂缓期间的顺序

| 顺序 | 批次 | 交付和边界 |
| --- | --- | --- |
| 1 | Desktop 06A | 按设备查看内存收发记录、左右消息气泡、时间、每条发送状态、滚动跟随。保留单次在途限制。 |
| 2 | Desktop 06B | 允许连续提交，限制并发和总量，独立关联乱序结果，增加本地未读计数与角标。 |
| 3 | Desktop 06C | 会话切换与独立草稿、选择和复制、手动重发。结果未知时提示重复风险，禁止自动重发。新消息通知与开关配套。 |
| 4 | Desktop 02D | 托盘、托盘菜单、关闭与恢复、窗口记忆、单实例及高 DPI 回归。无可用托盘时避免隐藏后无法恢复。 |
| 5 | Desktop 04A | 本地配置模型、默认值、权限、错误恢复和原子保存。不得保存聊天正文。 |
| 6 | Desktop 04B | 设置导航、昵称及设备别名、网卡选择与明确授权、主题、字号、通知、日志与关于。读取配置不能自动授权。 |
| 7 | P03.05A | GUI/CLI 共用 Daemon 的综合自动化、故障和资源释放、独立候选追溯、验收脚本及脱敏报告。 |
| 待定 | 集中实机验收 | 重新枚举 IP 和接口、确认授权。按环境给 Git Bash 单行命令、预计耗时、开始结束与耗时记录。 |

上述为执行顺序，后续批次另行细化。保留 P02 #249（51605936870，`e1ccdec2707f083abcad0da9c7c93197f1a58e8f`）及 B3、普通账户、真实断链、飞秋、Windows D2c 私网正例、两平台输入法/字体/候选窗口、真实 GUI/CLI 跨机验收。Windows 前台文本继续拒绝，Linux 保持显式授权。P02、P03 不关闭。不提前做图片、文件、群聊、持久聊天历史或性能监控。

## 2. 06A 用户场景

在同一次显式订阅中打开设备 A，逐条发送三条消息，每次等待前一条结束，再收到两条回复。窗口应显示五条记录，发件靠右、收件靠左。切换到 B 时只显示 B 的记录，再回到 A 仍能看到这五条。关闭聊天窗口不会停止订阅。Stop and clear、连接终止、授权撤销导致的断流或协议错误应清空收发记录。重新订阅不回放。切换设备仍清除未发送草稿，独立草稿留至 06C。

## 3. 记录、时间与资源

- 只改 Desktop。沿用现有 Inbox、Outbox、Draft 和真实 typed IPC。由 UI 线程统一追加收发记录，按本机观察次序显示。收件在处理入站更新时追加，发件在显式提交时追加。ACK、超时或拒绝只改变原记录状态，不插入新消息、不改变顺序。系统时钟回拨不重排，截止时间仍使用 Instant。
- 仅当前订阅有效，沿用 epoch 校验。分会话按完整 PeerKey 比对接口、IPv4、端口、发送者名及主机名。设备列表 received 数量只统计保留的收件，06A 不将此数字标为未读。
- 所有设备共享一个有界序列，保留最多 64 条收件及 64 条发件。各方向独立淘汰最早记录并提示，入站突发不能挤掉在途发件。沿用 8192 字节上限、32 项工作邮箱与早到终态缓存。正文仅存在于本次会话内存中，不进日志、配置或数据库，不承诺无损历史。
- 消息使用本机接收或提交时间，按当时系统时区转换并显示日期和时分秒。复用桌面锁文件已有的 time 0.3.55，开启 local-offset，避免自行维护平台时间 API。转换不可用时明确标注 UTC。仅显示时间使用墙钟。
- 消息正文可选择、保留多行并换行。每个完整键独立滚动，位于底部时跟随新消息，上翻阅读时避免强制跳转。沿用 egui/eframe，暂缓装饰性美化。

## 4. 发送与异常

保留当前单在途与单工作槽。只在同一 Active 订阅、在线精确目标和有效草稿下响应按钮或快捷键。启动失败保留草稿。区分请求中、Daemon 受理、ACK 匹配、拒绝、明确未提交、结果未知。ACK 不证明身份、送达或已读。仅匹配 session 与 sequence 的终态更新对应记录，早到、重复、错误会话、迟到事件沿用现有保护。停止后清空展示，旧工作槽排空前不复用，失联时保留无正文的结果未知提示，不重发。

## 5. 06A 自动化验收

1. 合成三发两收，核对顺序、每条状态、相同正文、切换设备及完整键隔离，覆盖两方向超限、清空、迟到终态与时间转换。
2. 无窗口 egui 检查收发文本与左右布局、状态和多行显示，保留原输入法、快捷键、拒绝、超时和溢出回归。
3. Ubuntu 既有私有环境继续核对真实订阅、入站 201、按钮发送 4、输入法及 Enter 发送 5、两条分别 ACK 匹配、撤销清空、端口释放和编号恢复。旧 ACK 不得令新提交的检查通过。
4. GitHub 上按精确提交核查 Windows/Ubuntu 产品与 Desktop 工作流，包括 locked fmt、Clippy、单测、Release 构建与进程测试。PR 通过后合并，再核查独立 Main。文档提交按实际路径过滤记录，不把 CI 当作实机验收。

## 6. 设计基线及实现检查

[设计 PR #167](https://github.com/valuetodays/lanlink/pull/167) 的 [产品 #474](https://github.com/valuetodays/lanlink/actions/runs/52066832795) 和合并提交 `e73dec316be58a2c8ff7f24d3c9f8a17a62f689b` 的 [Main 产品 #475](https://github.com/valuetodays/lanlink/actions/runs/52067282108) 均在 Windows/Ubuntu 通过。文档路径未触发 Desktop。Main 日志 Windows / Ubuntu 的 CLI 各 23/23，Core 186/186、187/187，普通启动的文本订阅拒绝回归通过。

06A 实现位于 apps/desktop/src/inbox 及 inbox.rs。UI 线程为每次提交新建独立状态，发送线程仅传递 typed IPC 结果。入站记录和出站记录按追加顺序共用有界队列。日期转换复用锁定的 time 0.3.55，启用 local-offset 后桌面锁文件新增 num_threads 0.1.8。产品 workspace 的依赖和授权路径不变。新增合成会话与布局测试，隔离专项检查第二条受理前后的 ACK 显示数量。待实现 PR 和独立 Main 取证。

## 7. Desktop 06A 实际门禁（2026-12-27）

[PR #168](https://github.com/valuetodays/lanlink/pull/168) 首轮 [Desktop #184](https://github.com/valuetodays/lanlink/actions/runs/52067762237) 在设备切换测试的 rustfmt 检查失败。修正排版后精确头 `13310067cc702be3be098bce1ed5c2cda1ffb702` 的 [PR 产品 #477](https://github.com/valuetodays/lanlink/actions/runs/52067852930)、[Desktop #185](https://github.com/valuetodays/lanlink/actions/runs/52067852970) 均通过。合并提交 `83623637eefd22ad272cfede50e17adaf350087d` 的 [Main 产品 #478](https://github.com/valuetodays/lanlink/actions/runs/52068357160)、[Desktop #186](https://github.com/valuetodays/lanlink/actions/runs/52068357147) 均通过。

| 实际 Main 结果 | Windows Server 2022 | Ubuntu 22.04 |
| --- | --- | --- |
| Desktop 常规 | 74/74 | 74 passed / 1 ignored |
| 06A 新增，已计入常规 | 4/4 | 4/4 |
| CLI / Core / IPC client | 23 / 186 / 36 通过 | 23 / 187 / 32 通过 |
| Daemon 常规 | 68 passed / 3 ignored | 77 passed / 4 ignored |
| Network 常规 | 76 passed / 2 ignored | 70 passed / 2 ignored |

新增合成测试核对三发两收、相同正文不同结果、时间回拨、完整设备键、左右布局、多行显示、两方向容量和本地时间跨日/UTC 回退。Ubuntu Desktop 的 ignored 专项已独立执行通过，控制器 2.571 秒。私有 IPC 与 UDP 实测收件、报文 4 和 5 两条发送、各自 ACK 展示与撤销清空。CLI 隔离及正式 Release 双进程回归分别 4.023、6.180 秒。实机继续暂缓。

## 8. Desktop 06B 连续发送和本地未读设计

- 沿用一条 IPC 提交工作槽。受理后释放提交槽，允许下次显式发送，无须等待 ACK。跨会话合计最多 8 条在途，含提交中的一条。提交中或满额时保留草稿，不排队、不重放。每条独立以 session/sequence 和单调截止时间关联。较早消息的终态可在新请求等待受理期间到达。迟到、重复、错号不得覆盖另一个结果。清空后旧请求结果仍须丢弃。
- 64 条发件上限内优先淘汰最早已结束的记录，保留全部在途。收件独立上限不变。设备列表标明当前保留的本地未读收件数，完整设备键隔离。仅应用有焦点、对应可交互会话显示到底部时清除该会话角标。上翻、隐藏、其他设备、发件与 ACK 均不得误清。淘汰、断线、清空后不保留孤立计数，不发已读通知。
- 增加连续提交、逆序终态、超时、容量、关闭和未读回归，沿用双平台 PR 与独立 Main 产品、Desktop 门禁。多草稿和手动重发仍留 06C。

## 9. Desktop 06B 自动化证据

[PR #169](https://github.com/valuetodays/lanlink/pull/169) 提交 `43cebb0a12eee89a72f36739ae442ebeee61ff75` 的 [产品 #479](https://github.com/valuetodays/lanlink/actions/runs/52069272401) 与 [Desktop #187](https://github.com/valuetodays/lanlink/actions/runs/52069272308) 均通过。合并提交 `4d7a3d2eeea5bf0346ffdcc1224c2d61c333e9ce` 独立运行的 [Main 产品 #480](https://github.com/valuetodays/lanlink/actions/runs/52069747314) 与 [Desktop #188](https://github.com/valuetodays/lanlink/actions/runs/52069747337) 均通过。

| Main 常规测试 | Windows Server 2022 | Ubuntu 22.04 |
| --- | --- | --- |
| Desktop | 78 passed / 0 ignored | 78 passed / 1 ignored |
| 06B 新增，已计入 Desktop | 4/4 | 4/4 |
| CLI / Core / IPC client | 23 / 186 / 36 通过 | 23 / 187 / 32 通过 |
| Daemon | 68 passed / 3 ignored | 77 passed / 4 ignored |
| Network | 76 passed / 2 ignored | 70 passed / 2 ignored |

- 新增测试覆盖 8 条在途上限及释放、拒绝复用编号、逆序与重复终态、下一次提交期间的早到事件和独立超时、在途发件保留、按完整设备键隔离未读数、失焦和禁用时保留角标、收件淘汰与清空。
- [Ubuntu Desktop 日志](https://github.com/valuetodays/lanlink/actions/runs/52069747337/job/161001601957) 中，常规测试忽略的隔离专项已单独执行通过，控制器用时 2.770 秒。在既有按钮和组合输入发送之后，连续通过 egui 发送 6、7，两个请求均受理后才由隔离 UDP 对端确认 7。此时 6 仍等待，确认 6 后四条发件均匹配。撤销后清空记录，退出时端口释放，持久编号恢复至 4097。CLI 隔离和正式 Release 双进程回归分别用时 3.923、6.128 秒。
- 此处逆序确认验证本地关联，不证明身份、送达或已读。仅有显式订阅期间的内存记录。06B 取代 §2、§4 的单条在途限制，切换设备仍清空草稿。下一批为 06C。实机继续暂缓，§1 的授权和验收边界不变。

## 10. Desktop 06C 设计与验证范围

06C 延续单窗口切换，替代 §2、§9 中切换即清空草稿的行为。只改 Desktop，复用 egui、Toast、现有输入法处理与受理流程。无新 IPC、网络、持久化或日志字段。

1. **独立草稿**。按完整 PeerKey 暂存最多 16 份非空草稿，每份仍受 8192 字节和 UTF-8 校验限制。满额时新设备只读，提示先清理已有草稿，不静默淘汰。设备列表标出草稿，关闭窗口只清当前草稿。切换清除预编辑、焦点和撤销历史，保留已提交的编辑内容及拒绝提示。刷新时只保留仍有精确键的草稿，失联、停止接收、撤销或协议错误清空全部。准备本地草稿不会启动通信。
2. **选择与复制**。保留正文选择，明确点击 Copy 才请求复制该条完整正文，不附加时间、端点和状态。系统剪贴板可能独立保留内容，不读取剪贴板，不宣称 OS 已写入。
3. **失败重发**。仅对本机失败、拒绝、未启动、未提交或结果未知的发件显示 Retry。只能放入同设备的空草稿，不能覆盖编辑或输入法合成。保留原记录，提示可能重复，须另行点击 Send again，Enter 不确认。沿用在线状态、同一有效订阅、权限、在途上限及独立编号，不自动重放。
4. **新消息通知**。本次应用运行内显式开关，默认关闭。合并尚未查看的新入站事件，使用不含正文和身份的窗口提示。后台额外请求系统提示窗口需要关注。不开启声音、不抢焦点，不回放旧未读，不以 ACK 触发。系统实际呈现及剪贴板留待实机，设置持久化留待 04A/B。
5. **门禁**。双平台 egui 合成输入、完整键和容量边界、异常清理、复制请求、重发保护与通知正反例。保留 Ubuntu 私有 IPC/UDP 的按钮、输入法、多条在途和逆序 ACK 回归。按精确 PR、独立 Main 的产品和 Desktop 工作流分别归档。继续暂缓实机，不推进 02D 或后续阶段。

## 11. Desktop 06C 自动化证据

[PR #171](https://github.com/valuetodays/lanlink/pull/171) 首轮 [Desktop #189](https://github.com/valuetodays/lanlink/actions/runs/52072046636) 在 Windows 和 Ubuntu 均报 E0603。合成点击辅助函数的可见范围未覆盖同级测试模块，调整为测试模块内的 pub(super) 后重新执行完整门禁，未跳过检查。

修复提交 `7d8e6632582e8aa57e90e59ad1c16d4424a01cd0` 的 [PR 产品 #485](https://github.com/valuetodays/lanlink/actions/runs/52072204270)、[Desktop #190](https://github.com/valuetodays/lanlink/actions/runs/52072204319) 均通过。合并提交 `92395e236f98ad952b6b6ac9ada8c5c3ed9c2a64` 的 [Main 产品 #486](https://github.com/valuetodays/lanlink/actions/runs/52072728417)、[Desktop #191](https://github.com/valuetodays/lanlink/actions/runs/52072728405) 独立通过。

| Main 常规测试 | Windows Server 2022 | Ubuntu 22.04 |
| --- | --- | --- |
| Desktop | 87 passed / 0 ignored | 87 passed / 1 ignored |
| 06C 新增，计入 Desktop | 9/9 | 9/9 |
| CLI / Core / IPC client | 23 / 186 / 36 通过 | 23 / 187 / 32 通过 |
| Daemon | 68 passed / 3 ignored | 77 passed / 4 ignored |
| Network | 76 passed / 2 ignored | 70 passed / 2 ignored |

- 桌面测试检查完整键、草稿容量及释放、校验拒绝、断流清理信号、保留已有草稿、重发资格及 Enter 防误发、复制正文、通知开关、合并提示与窗口关注请求。只验证 egui 命令，尚未验证真实系统剪贴板与窗口提示。通知采用应用内 Toast 和无焦点时的系统窗口关注请求，不含原生通知中心推送。
- [Ubuntu Desktop 日志](https://github.com/valuetodays/lanlink/actions/runs/52072728405/job/161011019454) 中的 ignored 隔离专项已独立执行通过，控制器耗时 3.019 秒。延续按钮、输入法、6/7 逆序 ACK，在测试内插入一条合成的结果未知记录，点击 Retry 后发件数未增加，再点击 Send again。真实 IPC、Daemon 和隔离 UDP 对端核对编号 8 和完整 UTF-8 报文。新记录匹配 ACK，旧记录保持未知。此步骤没有模拟或声称发生真实断链。会话撤销、端口释放和持久编号恢复至 4097 通过。
- CLI 隔离及正式 Release 双进程回归分别耗时 4.071、6.176 秒。实机继续暂缓，§1 中列出的 P02、P03 遗留与固定候选保持不变。下一批为 Desktop 02D，先核对双平台托盘可用性和窗口恢复路径。

## 12. Desktop 06D 空草稿被拒后的手动恢复设计

基线 c4fbe15。空草稿粘贴超过字节上限的内容时，编辑回滚到空串并留下提示。此时 text_for 拒绝读取，Retry 无法放入草稿，而 Clear draft 仅在有正文时出现。用户只能通过额外编辑或切换会话等操作恢复。

仅修改 Desktop 的 draft.rs。空草稿存在拒绝提示时提供 Dismiss，点击只清除本次提示，不填入正文、不提交、不改变输入法状态。非空草稿继续保留原文与原有保护，不提供直接解除校验的入口。沿用手动 Retry 和单独 Send again 确认、精确设备键、草稿容量和授权约束。

双平台 egui 合成粘贴及点击验证拒绝、解除、再次暂存和防误发。保留非空选区回滚及现有 Linux 隔离收发专项。按 PR 和独立 Main 的产品及 Desktop 工作流归档。实机范围和固定候选不变。

## 13. Desktop 06D 自动化证据

[PR #240](https://github.com/valuetodays/lanlink/pull/240) 先提交设计 a8de217。首版的 [Desktop #288](https://github.com/valuetodays/lanlink/actions/runs/52500236929) 由于指针事件测试的 rustfmt 换行失败。修正后分支 bac0533，PR 测试提交 da2d9d8 的[产品 #648](https://github.com/valuetodays/lanlink/actions/runs/52500402414) 和 [Desktop #289](https://github.com/valuetodays/lanlink/actions/runs/52500402503) 通过。独立 Main `232a62e672eed2d11cb6917b869bdaa4d2dba209` 的[产品 #649](https://github.com/valuetodays/lanlink/actions/runs/52503153274) 与 [Desktop #290](https://github.com/valuetodays/lanlink/actions/runs/52503153298) 八个作业全部通过。

- 两轮 Desktop 常规测试均为 [Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52503153298/job/162429916566) 130 通过、[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52503153298/job/162429916071) 134 通过、另 8 项在常规运行中忽略。新增 draft::tests::dismiss_empty_rejection_before_staging_a_manual_retry 使用 egui 粘贴 8193 字节，确认回滚为空且 Retry 被阻止。按下并释放 Dismiss 后按钮消失，草稿可读且为空，再次暂存进入重发确认态。各帧均未请求发送。
- 既有非空选区原子回滚、重发时 Enter 保护通过。Ubuntu 独立隔离流程另行记录 C1d 输入法确认及多行发送、06C 合成未知结果手动重发与独立 ACK 通过。新增点击回归本身不发包。没有修改 IPC、Daemon、授权、自动重试或持久化策略。真实输入法与剪贴板仍待实机。

## 14. Desktop 06E 会话底部可见性与本地未读设计

基线 1185e20。§8 要求有焦点、可交互且显示到底部。history.rs 只判断滚动状态到底和整个滚动区与父级裁剪区相交，顶部露出一条时也可能清除未读。滚动区域更新后的偏移量还可能与本帧排版时的位置不同。

在 inbox/history.rs 保留原滚动状态、焦点、交互和完整 PeerKey 条件，另检查本帧最后一行的底边是否落在可见范围。仍按会话清除本地角标，不逐条跟踪阅读，不发网络通知。不处理其他原生窗口遮挡检测。

在 inbox/history/tests.rs 用同一 egui 上下文和合成收件，先仅显示顶部，再解除裁剪。验证未读及通知资格，保留跨设备、失焦、禁用、清空和淘汰回归。按双平台 PR 与独立 Main 产品及 Desktop 门禁核查。无协议、日志、持久化及候选变动。

## 15. Desktop 06E 自动化证据

[PR #242](https://github.com/valuetodays/lanlink/pull/242) 先记录设计 45dbe43，再实现 ec6f789。PR 测试提交 335fec4 的[产品 #652](https://github.com/valuetodays/lanlink/actions/runs/52520975417) 与 [Desktop #291](https://github.com/valuetodays/lanlink/actions/runs/52520975396) 通过。合并提交 `61ac9cd79b5803317f4465853a1dd48278f640f8` 的独立 [Main 产品 #653](https://github.com/valuetodays/lanlink/actions/runs/52524250870) 和 [Desktop #292](https://github.com/valuetodays/lanlink/actions/runs/52524250858) 共八个作业全部通过。

- 两轮 Desktop 常规测试均为 [Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52524250858/job/162501164642) 131 通过、[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52524250858/job/162501164713) 135 通过，Ubuntu 常规运行另 8 项忽略。两轮双平台日志都确认新增 clipped_conversation_keeps_unread_and_alert_until_bottom_is_visible 与原有 unread_is_local_to_retained_messages_and_the_focused_conversation 通过。
- 合成会话只显示顶部 8 个逻辑像素，首次检查保留 1 条未读并产生 New，继续裁剪时为 Keep，恢复显示后未读为 0 且为 Clear。原有失焦、禁用和不同接口设备隔离仍通过。验证范围限于 egui 布局和本地状态，未验证系统遮挡或真实用户阅读。P02 #249、P03 #535/#224 不变，实机仍暂缓。

## 16. Desktop 06F 设备查询资源受限时保护草稿

基线 79b7dae。Desktop 和 CLI 同时查询设备可能触发单快照忙拒绝。devices.rs 对所有非快照结果清空草稿，导致一次 RESOURCE_LIMIT 丢弃当前和其他设备尚未发送的编辑。该错误不能证明设备已消失，也不能据此认定一定发生了快照竞争。

1. 仅在当前有效查询返回 ErrorCode::ResourceLimit 时，复用 draft.rs 切换设备的暂存逻辑。将当前非空草稿移入原有按完整 PeerKey 索引的内存表，保留警告和重发确认状态。总数仍最多 16，每份最多 8192 字节。清除编辑绑定、预编辑、焦点及撤销历史，不保存到磁盘。
2. 设备列表、详情、会话和菜单仍失效，不展示旧观察，不允许使用旧目标发送。提示用户点击 Refresh devices。沿用原有刷新调度，不新增重查、自动打开或自动发送。只有新完整快照仍含相同键，用户重新打开对应会话后才能恢复。新快照缺失的草稿立即移除。
3. 保持失联、订阅停止、撤销、发现关闭、协议错误、超时及其他错误清理。双平台测试向设备面板投递合成查询结果，覆盖连续资源拒绝、多份草稿、同端点换键、确认状态及清理。核查 PR 与独立 Main 的产品和 Desktop 门禁。沿用原生 IPC 竞争专项，不改 Daemon、轮询、权限或期限。

## 17. Desktop 06F 自动化证据

[PR #244](https://github.com/valuetodays/lanlink/pull/244) 先提交设计 d4e9cc2，再实现 36044b6。PR 测试提交 f45d657 的[产品 #656](https://github.com/valuetodays/lanlink/actions/runs/52531762418) 和 [Desktop #293](https://github.com/valuetodays/lanlink/actions/runs/52531762394) 通过。独立 Main `462018d54326e3fa0e1733ffad7c7b35f4bea88a` 的[产品 #657](https://github.com/valuetodays/lanlink/actions/runs/52534432033) 和 [Desktop #294](https://github.com/valuetodays/lanlink/actions/runs/52534432131) 八个作业全部通过。

- 两轮 Desktop 常规测试均为 [Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52534432131/job/162535926625) 133 通过、[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52534432131/job/162535926599) 137 通过，Ubuntu 常规运行另 8 项忽略。容量测试确认 16 份草稿全部暂存后仍受原上限约束。
- 设备面板合成两份待确认重发草稿，连续两次 RESOURCE_LIMIT 后列表与会话均不可操作，两份草稿仍在内存。新快照中同端点换主机名的旧稿被移除，新键没有继承。另一完整键重新绑定后恢复正文并保留重发确认。另验发现关闭、无效帧、访问被拒、超时及连接失效均清除两份草稿。
- [Linux 原生 IPC 独立专项](https://github.com/valuetodays/lanlink/actions/runs/52534432131/job/162535925858) 记录 E3c7 的 18 组服务端与客户端判定一致、E4a 的 10 组通过。专项没有在同一进程中复现带草稿的竞争场景。实机暂缓，P02 #249、P03 #535/#224 不变。

## 18. Desktop 06G 草稿保护与真实 IPC（2026-12-30，实施前）

基线 f0fc6774。06F 直接投递合成 Reading，E4b 有两客户端却没有草稿。Daemon session 按实例独占快照，写完即释放，单纯保持连接不能证明竞争。正式 users 只返回完整结果，因此测试中的另一客户端用首个未完成页作屏障。保持 Linux 每轮两页、Windows 一页、首帧 5 秒、总计 20 秒与立即忙拒绝。无产品开关或新增默认日志。

1. G1 在现有 snapshots 作业、first_send 正式 multi2、fairness 私有双链路与 multipage 256 行夹具中追加独立断言，不改变原八轮采样。沿用实际 Release Daemon、CLI、Desktop 测试进程与受限 IPC 目录。测试代码限定 Linux。完整查询后，按两把同端点不同名称的键建立可区分的重发草稿，保留详情、菜单与当前会话。
2. G2 另一原生 users 客户端读到首页后立即调用 DevicesPanel.refresh 和 poll。要求两次连续真实 RESOURCE_LIMIT，分别以新的占用查询同步并读至完整结束。核对列表、详情、菜单、会话、编辑绑定失效及两稿仍在。禁止用等待固定时长推断占用，错过竞争直接失败。恢复后先验无自动打开，再逐个显式打开并核对原文、重发确认和聚焦 Enter。正式 CLI 复查完整快照与序号，检查对端静默、订阅关闭、控制停止、日志脱敏与子进程退出。独立完成标记缺失即失败。
3. G3 复核 PR、独立 Main 双平台产品与 Desktop 作业并归档。双平台保留 §17 换主机名、异常结果与失效清稿，结合 LiveDevices 断连、Inbox 停订、Daemon 撤销、[E4e](37-phase-03-recovery.md) 强退和端口重绑。分层证据不能宣称真实强退时同一窗口已验证。竞争占用者是原生客户端，CLI 并发另由同一作业 E4b 覆盖。保留真实桌面、跨机、Windows 私网等实机项及固定候选。

## 19. Desktop 06G 自动化证据

[PR #246](https://github.com/valuetodays/lanlink/pull/246) 先提交 §18 设计 abcef6b8，随后将建稿提前至首份完整快照，原八轮采样之前。分支 bddae549，PR 合成 a38f50fe。独立 Main `eb9c8411ace971c2e71bd6c6e8679171fa497bb8`。两轮各 8 个作业全部成功。

| 运行 | 产品 | Desktop | Ubuntu 私网 multi2（含原八轮、06G 和清理） | snapshots 套件 |
| --- | --- | --- | --- | --- |
| PR | [#661](https://github.com/valuetodays/lanlink/actions/runs/52649865522) | [#296](https://github.com/valuetodays/lanlink/actions/runs/52649865505) | [13.532 秒](https://github.com/valuetodays/lanlink/actions/runs/52649865505/job/162932222507) | 338.092 秒 |
| Main 反序 | [#662](https://github.com/valuetodays/lanlink/actions/runs/52652661071) | [#297](https://github.com/valuetodays/lanlink/actions/runs/52652661095) | [13.534 秒](https://github.com/valuetodays/lanlink/actions/runs/52652661095/job/162941445678) | 339.150 秒 |

- 两轮首组 users 均为正式 CLI 成功、Desktop 明确忙拒绝，耗时分别为 Desktop 50,785 / 50,793 微秒。后续三组 users 均双成功。四组 CLI send 中各一次明确被拒、三次按预期匹配合成报文及 ACK。先前建立的两份不同正文、同端点不同键的草稿在八轮后逐份核对，未重新填入。时序取决于调度，不要求每次首组都由 CLI 获胜。
- 同一进程再以原生首页同步，两轮均记录 `busy=2 restored=2 enter=2 cli=1`。两次拒绝均无旧行、菜单、详情、会话或编辑绑定，完整快照后手动恢复两稿，重发确认保留，聚焦 Enter 不触发提交。CLI 再获下一份完整 256 行快照。三位监听者、会话关闭、控制停止、UDP 重绑、对端静默与日志检查通过。静默指未出现额外报文。测试使用 egui 草稿控件及真实面板查询，未模拟物理键盘或点击最终发送。
- 两轮常规 Desktop 均为 [Windows 133](https://github.com/valuetodays/lanlink/actions/runs/52652661095/job/162941445274)、[Ubuntu 137](https://github.com/valuetodays/lanlink/actions/runs/52652661095/job/162941445718) 通过，Ubuntu 常规另忽略 8 项。清理、换键和强退证据按 §18 分层，固定候选及实机范围不变。

## 20. Desktop 01B4a 设备刷新期间连续搜索（实施前）

复核 [01B4](25-parallel-development-and-desktop-plan.md) 时发现 devices.rs 只有完整快照才绘制搜索框，刷新清空投影时会连带移除输入控件。已有测试只核对查询字符串跨快照保留，无法捕捉刷新帧中丢失的输入。

沿用当前窗口的本地条件，给搜索框稳定 ID，Checking 和仅 RESOURCE_LIMIT 时仍绘制搜索、状态筛选和排序。无完整快照时投影保持为空，旧行、详情与菜单不可操作。编辑不发 IPC、不恢复旧设备、不自动重试。断联、发现关闭和其他错误维持原行为。双平台 egui 测试用可控通道延迟结果，跨多帧输入、忙拒绝、重新获取快照并复核筛选、排序和焦点。保持 256 字符限制，不记录查询词。按 PR 与独立 Main 复核。

## 21. Desktop 01B4a 双平台回归与 06G 复查

[PR #247](https://github.com/valuetodays/lanlink/pull/247) 先归档 06G 和 §20 设计 251f1c69，再提交 0b2653cd。PR 合成 5c3ffce6 的[产品 #663](https://github.com/valuetodays/lanlink/actions/runs/52655541361) 和 [Desktop #298](https://github.com/valuetodays/lanlink/actions/runs/52655541384) 通过。独立 Main `cbfad8f610a1fac1729a27e235f87265d949c4c1` 的[产品 #664](https://github.com/valuetodays/lanlink/actions/runs/52657866554) 和 [Desktop #299](https://github.com/valuetodays/lanlink/actions/runs/52657866466) 八个作业全部成功。

- 常规测试两轮均为 [Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52657866466/job/162958587934) 134 项通过、[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52657866466/job/162958587683) 138 项通过、Ubuntu 另 8 项常规忽略。新增 search_keeps_focus_and_edits_across_refresh_and_busy_refusal 两平台均通过。
- egui 合成输入依次跨完整快照、等待中的两帧、资源受限帧。延迟工作线程由有界通道控制。等待和拒绝时投影为空，编辑未发起查询。新快照按最终条件只显示第二行，焦点、Online 和 Endpoint 保留。此项使用合成结果，未覆盖真实中文输入法。
- [PR 私网](https://github.com/valuetodays/lanlink/actions/runs/52655541384/job/162950953496) 和 [Main 私网](https://github.com/valuetodays/lanlink/actions/runs/52657866466/job/162958587921) 均再次记录 Desktop 06G busy=2 restored=2 enter=2 cli=1。设备快照策略和正式日志不变。后续优先复核会话切换与未读提示。P02 #249、P03 #535/#224 不变，实机继续暂缓，两个阶段保持开放。

## 22. Desktop 06H 切换会话时保护横向裁剪的未读提示（实施前）

基线 37a02939。§14 按最后一行底边判断纵向可见，横向只检查滚动区与父级有交集。当仅露出气泡左侧边距时，收件正文完全不可见，仍可能清空角标并消费通知。若末行是发件，不能用发件替代收件判断。

1. 在 inbox/history/tests.rs 复用同一 egui 上下文，准备同端点、仅主机名不同的 A/B、两份不同的待确认重发草稿及两条未读。A 仅露出左侧 4 个逻辑像素时两侧均应未读，切到完整 B 只清 B。再回到 A，验证草稿、重发确认、通知以及末行是发件时的裁剪保护，解除裁剪后才清 A。
2. 在 inbox/history.rs 复用正文控件实际布局矩形，按当前完整键的最新未读收件判断横向交集。维持原有焦点、交互、底部可见和会话级清除原则。无新持久状态、IPC、日志或已读回执。不推断其他窗口遮挡或用户确实阅读。
3. 以双平台 egui 回归、既有垂直裁剪及 Linux 私网 06G 为门禁。核对 PR、独立 Main 产品和 Desktop 作业，固定候选及实机边界不变。

## 23. Desktop 06H 双平台复现与自动化证据

[PR #249](https://github.com/valuetodays/lanlink/pull/249) 先提交 §22 设计 8a9ab6b9 和回归测试 7d103024。原实现在 [Windows](https://github.com/valuetodays/lanlink/actions/runs/52664639044/job/162981127829) 和 [Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52664639044/job/162981127337) 均仅新增用例失败。A 只露出 4 个逻辑像素的边距时，两侧未读实际为 (0, 1)，预期为 (1, 1)。该次红灯未合并。

8690e30c 只修改 inbox/history.rs，沿用同一测试。按本次布局中最新未读收件正文的矩形检查横向交集，保留末行底边与焦点等已有条件。切换至完整 B 时 (1, 1) 变为 (1, 0)，再切回 A 且末行为发件时，左边距仍不足以清除 A。解除裁剪后 A 才归零。两份待确认重发稿分别恢复，本地提示依次为 New、Keep、Keep、Clear。

- PR 合成 b04ba8e5 的[产品 #668](https://github.com/valuetodays/lanlink/actions/runs/52664957245) 和 [Desktop #301](https://github.com/valuetodays/lanlink/actions/runs/52664957186) 全部通过。独立 Main `b8c135dd9f7af4d4b49e441fe2b0278249450c44` 的[产品 #669](https://github.com/valuetodays/lanlink/actions/runs/52667525329) 和 [Desktop #302](https://github.com/valuetodays/lanlink/actions/runs/52667525313) 八个作业全部成功。
- 两轮常规测试均为 [Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52667525313/job/162990562096) 135 项通过，[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52667525313/job/162990562102) 139 项通过、另 8 项常规忽略。[PR](https://github.com/valuetodays/lanlink/actions/runs/52664957186/job/162982182022) 与 [Main](https://github.com/valuetodays/lanlink/actions/runs/52667525313/job/162990562125) 私网专项均记录 06G busy=2 restored=2 enter=2 cli=1。
- 06H 使用合成收件与 egui 布局，不判断逐字可读性或原生窗口遮挡，不发已读通知。未调整调度、授权、默认日志和固定候选。P02、P03 继续开放，实机暂缓。

## 24. Desktop 06I 断开时保留结果未知警告并区分资源拒绝（实施前）

基线 92da2d79。Inbox.poll 先处理发送回复和本地截止时间，再处理订阅结束。如果请求已转为 Unknown，requesting 或 waiting 已被移除。此时 reset 清空历史，原有 interrupted 只看仍在途的请求，用户可能连一帧未知提示也没看到。Daemon 已报告 OutcomeUnknown 后同样可能丢失该提醒。另外 RESOURCE_LIMIT 与 ACCESS_DENIED 共享权限拒绝文案，无法据此选择下一步。

1. 先在 inbox/outbox/tests.rs 用有界通道同时准备超时回复和断开信号，单次 poll 检查无正文警告、历史与草稿清理。另验受理后本地到期、Daemon 未知终态、明确失败和 ACK，包含未知后另一条成功。补充资源拒绝的可重试性及文案区分。
2. 在 inbox.rs 清空前检查 history.rs 有界记录中是否仍有结果未知的发件。复用原警告位，重置不抹除警告，沿用下一次提交时清除的规则。仅提示可能重复，不保留正文、设备键或序号。不为已淘汰记录扩展历史。outbox.rs 分开资源与权限文案，保留 Retry 暂存、明确 Send again 和 Enter 保护。
3. 使用双平台 PR 和独立 Main 产品及 Desktop 作业，复核原 Linux 私网手动重发、断开与 06G。无主动重发、自动订阅、调度、授权、日志或协议改动。实机与固定候选不变。

## 25. Desktop 06I 复现与自动化证据

[PR #251](https://github.com/valuetodays/lanlink/pull/251) 先记录设计 bb6d8c63，随后只增加四项测试 0e287153。[Windows](https://github.com/valuetodays/lanlink/actions/runs/52674727484/job/163014176859) 和 [Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52674727484/job/163014176880) 均在四项新增断言失败，其余常规测试分别通过 135 和 139 项。原实现对超时回复与断开同帧、受理后本地到期、Daemon 未知后另一条 ACK 均未保留警告，资源拒绝与权限拒绝显示相同文案。未合并失败版本。

修复 77810057 在清空历史之前检查仍保留的未知发件。只保留原警告位，清空正文和目标，提示重发可能重复。明确提交失败、过期未提交、取消未提交、无 ACK 本地提交和 ACK 匹配均不单独触发未知警告。资源拒绝提示稍后再试，仍需手动确认。已淘汰的记录不参与判断。

- PR 合成 43e5fef3 的[产品 #673](https://github.com/valuetodays/lanlink/actions/runs/52675050757) 与 [Desktop #304](https://github.com/valuetodays/lanlink/actions/runs/52675050768) 通过。独立 Main `2f8cc0f84d8c652c0d6a590fae7578676e1c7520` 的[产品 #674](https://github.com/valuetodays/lanlink/actions/runs/52677650539) 和 [Desktop #305](https://github.com/valuetodays/lanlink/actions/runs/52677650469) 八个作业全部通过。
- 两轮原样复跑四项新增用例，常规测试均为 [Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52677650469/job/163023788437) 139 项通过、[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52677650469/job/163023788140) 143 项通过，Ubuntu 另 8 项常规忽略。两轮 Ubuntu 隔离检查均通过 06C 合成未知记录的真实 IPC 手动重发和独立 ACK、共享服务异常退出清理及 [06G](https://github.com/valuetodays/lanlink/actions/runs/52677650469/job/163023788537) 双稿恢复。
- 同帧时序使用已就绪的有界通道验证，未在物理断网中复现。ACK 不证明身份、送达或已读。未修改默认日志、重试、调度和授权，固定候选不变，P02、P03 实机仍暂缓。

## 26. Desktop 06J 断线清理与跨帧重连反馈（实施前）

基线 d0176a4c。沿用 [01B3](25-parallel-development-and-desktop-plan.md) 的单写者 Watch 和合并通知。当前 transition 在文件日志完成后才发布断线，慢日志会延长旧会话可见时间。若两次取值之间断开后已重连，resync 仍触发失效，但首尾均 Connected，原提示函数静默，用户看不到草稿消失的原因。

1. 在 watch.rs 抽出可控制的日志回调，先复现旧顺序。模拟 UI 在日志尚未返回时取值，检查已连接转失败必须立即提供断开、清除旧 peer_changed、只消费一次 resync。回调在锁外执行，完成后只补日志结果，不能重复清理或丢弃未消费的变化。初次连接、重复失败去重、2 秒重连间隔和原日志字段不变。
2. 在 live_devices.rs 与 toast.rs 区分连续连接和 Connected → 断开 → Connected 的合并更新。只在 resync 确认重连时提示设备更新已恢复、聊天记录和草稿已清空。沿用原单条临时提示，不自动恢复文本订阅、发送、授权或打开会话。保持原查询槽和全量刷新条件。
3. 双平台单测和 PR、独立 Main 产品及 Desktop 工作流。复核既有真实本机 Daemon 生命周期、迟到结果失效、草稿清理和 Ubuntu 隔离文本回归。回调顺序测试不声称实测磁盘阻塞时长，真实断链与原生通知仍待验收。固定候选不变。

## 27. Desktop 06J 双平台复现与重连证据

[PR #255](https://github.com/valuetodays/lanlink/pull/255) 先记录设计 6bcc5840，再以 6937044e 提取日志回调并保留原顺序。[Windows](https://github.com/valuetodays/lanlink/actions/runs/52696650772/job/163085954141) 和 [Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52696650772/job/163085953779) 均复现两处失败。回调内取值仍为 Connected，预期为 Failed(Disconnected)。两帧之间断开后恢复的合并更新没有提示。失败版本未合并。

修复 6f127582 使已连接转断开时先发布失效信号，再于锁外写日志，返回后只更新日志故障位。界面在日志中或日志后取值均只消费一次 resync。首尾均连接且 resync 为真时，窗口提示设备更新已重连、聊天与草稿已清空。单纯设备变化不触发该提示。重连仍由同一工作线程执行，日志慢仍可能推迟下一次连接尝试。

- PR 合成 36fe2f4f 的[产品 #683](https://github.com/valuetodays/lanlink/actions/runs/52696983244) 和 [Desktop #310](https://github.com/valuetodays/lanlink/actions/runs/52696983276) 通过。独立 Main `dec2f128165b9a9188aca5a097dcd6a2d7169ee6` 的[产品 #684](https://github.com/valuetodays/lanlink/actions/runs/52699215147) 与 [Desktop #311](https://github.com/valuetodays/lanlink/actions/runs/52699215101) 八个作业全部通过。
- 两轮常规测试均为 [Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52699215101/job/163094287586) 146 项通过、[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52699215101/job/163094287208) 150 项通过，Ubuntu 常规另忽略 8 项。包括两项修复回归及新增日志先完成、未消费断开信号仍在的测试。
- 两平台 watch-probe 和 live-probe 均验证 Daemon 缺席、连接、退出和重连。P03.05A1 强退测试自有 Daemon，重启后 Desktop 重新连接，重启前后 CLI 文本均被拒绝。Ubuntu 共享服务异常退出清理及 [06G](https://github.com/valuetodays/lanlink/actions/runs/52699215101/job/163094287282) 两稿恢复通过。
- 回调测试验证先后顺序，未测量真实磁盘阻塞。未在真实桌面验证提示可见时间或物理断链。无授权、日志字段、轮询和重试间隔变更。P02 #249、P03 #535/#224 不变，实机暂缓。

## 28. Desktop 06K 单窗口会话列表（实施前）

以 d2dd7f74 为基线，采用 B 方案。设备列表仍负责打开聊天窗口。窗口内左侧切换会话，右侧保留身份警告、设备详情、消息与编辑器。窄窗口改为上下排列。暂不拆分原生窗口。

1. 06K1 在 devices 下组合当前键、本次窗口最近打开的最多 16 个键（含空会话）、Draft 暂存键及 Inbox 有界收发记录键。后两者仅暴露借用的键。按完整 PeerKey 排序去重，在已接受快照逐键二分确认。独立于设备搜索和排序。左栏显示未读数、草稿标记、名称及端点，悬停可查主机和接口。无正文预览，无额外消息副本。
2. 06K2 点击时核对完整键，取消待决设备点击并关闭详情，先切换草稿绑定再绘制右栏。复用手动重发确认、可见性清未读及关闭时丢弃当前稿规则。刷新期间隐藏列表与编辑器，成功时裁去消失的键，关闭窗口清空最近打开记录。资源拒绝沿用 06F，手动刷新后仍须主动打开会话。断开沿用原清理。无自动发送、刷新、持久化、诊断或协议变化。
3. 双平台以合成快照、真实 egui 点击验证空会话回切、多稿、手动重发、完整键替换和失效，覆盖收发历史来源与最近打开上限。PR 和独立 main 执行产品与 Desktop CI，复用 Linux 06G 原生竞争和 06H 可见性门禁。记录证据后再评估下一步。真实桌面、跨设备及多窗口体验仍待验收，固定候选不变。

## 29. Desktop 06K 自动化证据与边界

[PR #259](https://github.com/valuetodays/lanlink/pull/259) 依次提交设计 b675e094、会话列表 77e6c228、测试 4339bcc5。[Desktop #314](https://github.com/valuetodays/lanlink/actions/runs/52725230258) 因最近键过滤的 rustfmt 换行检查失败，86467fa7 修正后重跑。未跳过门禁。

- PR 合成 7e2a28e4 的[产品 #692](https://github.com/valuetodays/lanlink/actions/runs/52725403791) 和 [Desktop #315](https://github.com/valuetodays/lanlink/actions/runs/52725403953) 全部通过。独立 main `c695650598d82abf9f953dc4f498ac4e8f8ad911` 的[产品 #693](https://github.com/valuetodays/lanlink/actions/runs/52728713142) 和 [Desktop #316](https://github.com/valuetodays/lanlink/actions/runs/52728713280) 八个作业全部通过。
- 两轮均经格式、严格 Clippy 和 `cargo test --manifest-path apps/desktop/Cargo.toml --locked`。[Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52728713280/job/163192482838) 常规 152 项通过，[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52728713280/job/163192482861) 156 项通过、常规忽略 8 项。sidebar_click_restores_parked_retry_despite_device_filter 在两次合成资源拒绝后手动恢复快照，设备过滤无匹配，向左栏注入 egui 按下和释放事件，验证切换及两份待确认稿保护。sidebar_bounds_empty_chats_and_rejects_replaced_keys 验证 17 个空会话保留 16 个、刷新中不可用、同端点换主机键及失效清理。既有三发与回信测试增加收发键计数断言，裁剪未读回归通过。
- [Ubuntu 06G 原生竞争](https://github.com/valuetodays/lanlink/actions/runs/52728713280/job/163192482678) 两轮均为 `busy=2 restored=2 enter=2 cli=1`。两平台自有 Daemon 强退重连、重启前后 CLI 文本拒绝及 IPC 稳定性作业通过。06G 使用既有会话入口，未在私网专项中加入左栏点击。合成面板点击不能证明实机窗口布局、窄屏或 DPI 体验。
- 沿用关闭窗口丢弃当前稿规则。无原生多窗、自动发送或日志字段变更。C01、C08 仍部分覆盖。P02 #249、P03 #535/#224 保留，实机暂缓。

## 30. Desktop 06L 定位其他未读会话（实施前）

以 a3059ec2 为基线。06K 的未读标记可能在左栏可视范围之外。消息区已有按完整设备键隔离的滚动状态，沿用现有位置和清未读条件。

1. 在 Chats 标题旁提供 Next unread。按左栏完整 PeerKey 顺序选择当前键之后第一个有本地未读的其他会话，末尾回绕。没有目标时禁用。只查已接受快照确认的会话，独立于设备筛选。按钮身份绑定目标完整键，避免按下至释放之间目标变化时选错人。
2. 仅显式点击才切换并将目标行滚入左栏视野。复用 06K 的点击取消、详情关闭、草稿绑定及重发确认。导航不清角标、不强制消息区滚到底、不触发授权、发送或刷新。沿用现有日志及通知设置。
3. 在 devices 和 inbox 测试中使用合成收件与 egui 指针事件，验证回绕、仅当前未读、同端点异键、刷新失效、按下后目标变化、草稿和角标保护。PR 与独立 main 运行双平台产品、Desktop 及既有 06G。实机滚动、DPI 与跨设备体验暂缓。

## 31. Desktop 06L 双平台自动化证据

[PR #261](https://github.com/valuetodays/lanlink/pull/261) 在设计 88a2bf6e 后提交实现和回归 0eeb361b。PR 合成 7a4125e2 的[产品 #696](https://github.com/valuetodays/lanlink/actions/runs/52747795035) 和 [Desktop #317](https://github.com/valuetodays/lanlink/actions/runs/52747794933) 通过。独立 main `e0ff20b1768e547489f87bd35fbcddc7f607e9bb` 的[产品 #697](https://github.com/valuetodays/lanlink/actions/runs/52750731982) 和 [Desktop #318](https://github.com/valuetodays/lanlink/actions/runs/52750732023) 八个作业均通过。

- 两轮均运行格式、严格 Clippy 和 `cargo test --manifest-path apps/desktop/Cargo.toml --locked`。[Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52750732023/job/163266737242) 常规 155 项通过，[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52750732023/job/163266737189) 159 项通过、常规忽略 8 项。
- 三项 next_unread 测试通过。完整键排序覆盖同端点不同主机、末尾回绕、仅当前未读、缺失键和刷新失效。左栏 egui 点击覆盖设备过滤无匹配、资源拒绝后手动恢复的两份草稿及重试确认，绘制消息区前仍保留角标。按下和释放之间注入排序更靠前的新收件，原会话保持不变，再次定位才使用新目标。
- 两轮 [Ubuntu 06G](https://github.com/valuetodays/lanlink/actions/runs/52750732023/job/163266737289) 均为 `busy=2 restored=2 enter=2 cli=1`。双平台 IPC 稳定性、自有 Daemon 强退重连和重启前后 CLI 文本拒绝通过。06G 沿用原入口，未在私网中点击新按钮。
- 左栏请求滚动到目标，右侧保留完整键隔离的原滚动逻辑。未测量最终像素位置、真实窗口缩放或跨设备体验。未改变通知、授权、日志与调度。固定候选 P02 #249、P03 #535/#224 不变，两阶段实机验收暂缓。

## 32. Desktop 06M 阅读位置与返回最新消息（实施前）

基线 68768d7a。聊天区已经通过完整 PeerKey 隔离 egui 滚动状态，使用 stick_to_bottom 跟随底部。06L 只定位其他会话。本批为有消息的当前会话提供 Latest 入口。

1. 在 inbox/history.rs 的消息区上方增加绑定完整键的 Latest，显示当前本地未读数量。点击时仅向本会话内层滚动区请求定位末尾，不直接清未读，不改变编辑器、草稿、订阅、通知、授权和发送状态。没有消息时沿用原提示。保留原焦点、启用、底部和实际可见性检查。
2. 在 inbox/history/tests.rs 使用合成收件、egui 滚轮及指针点击。验证滚离底部后追加收件保持位置、同端点不同键独立、切回时恢复、点击返回后可见才清角标、随后跟随新消息。使用有界绘制帧，无固定等待。保留 06E、06H 裁剪及 06K、06L 切换回归。
3. PR 和独立 main 执行双平台产品与 Desktop CI，复用 Linux 06G。只验证同一窗口布局、记录仍保留时的阅读位置，不承诺消息淘汰、窗口重排或跨会话重连后保持相同像素位置。实机暂缓，候选不变。

## 33. Desktop 06M 双平台自动化证据

[PR #263](https://github.com/valuetodays/lanlink/pull/263) 先提交设计 9c6e6176，再提交实现与回归 948b2c6f。[Desktop #319](https://github.com/valuetodays/lanlink/actions/runs/52765683534) 双平台新增测试在首次读取偏移量时失败。测试自行推算的存储 ID 没有取到状态，尚未执行位置断言。9e8ed021 改为仅在测试构建中从 ScrollArea 输出读取实际偏移量，保留原有位置和未读断言。

- PR 合成 48dea807 的[产品 #701](https://github.com/valuetodays/lanlink/actions/runs/52766072925) 与 [Desktop #320](https://github.com/valuetodays/lanlink/actions/runs/52766072636) 通过。独立 main `eb29f64622c749ae8b0715074edba541aabeb3f3` 的[产品 #702](https://github.com/valuetodays/lanlink/actions/runs/52769747867) 与 [Desktop #321](https://github.com/valuetodays/lanlink/actions/runs/52769747724) 八个作业全部成功。
- 两轮均执行格式、严格 Clippy 与 `cargo test --manifest-path apps/desktop/Cargo.toml --locked`。[Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52769747724/job/163331190745) 常规 156 项通过，[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52769747724/job/163331190776) 常规 160 项通过、8 项忽略。
- latest_restores_following_after_reading_and_switching_peers 使用同端点不同主机键各 16 条合成收件。滚轮上翻后追加收件、切到另一会话再切回，两次偏移与上翻稳定位置的差值均小于 1 个 egui 逻辑点。点击 Latest 后本帧仍有未读，失焦绘制到底仍保留，聚焦可见后清除。再追加一条验证底部位置继续增加且未读清零。
- 两轮 [Linux 06G](https://github.com/valuetodays/lanlink/actions/runs/52769747724/job/163331190812) 均为 `busy=2 restored=2 enter=2 cli=1`，双平台 IPC 稳定性和自有 Daemon 强退重连通过。Latest 使用合成 egui 输入验证，未在真实私网或物理桌面操作该按钮。布局变化、历史淘汰和实机 DPI 不在位置断言范围内。固定候选 P02 #249、P03 #535/#224 不变，实机暂缓。

## 34. Desktop 06N 手动重发删空后的确认保护（实施前）

基线 54621541。Retry 将可重试记录放入精确设备的空草稿。draft.rs 的 finish_edit 在正文变空时取消重发标记，但普通删除不会重置编辑器的撤销历史。需核查同一编辑器中恢复正文后，Enter 是否会被当作普通发送。

1. 先在 draft/input/tests.rs 注入真实 egui 全选、删除、撤销或重新粘贴和 Enter。核对恢复的正文与编辑器返回的发送意图，不连接 Daemon，不发网络报文。先记录双平台复现，失败版本不合并。
2. 若复现，重发确认应跟随本次编辑，普通删除不解除。空稿提供明确退出重发入口，重置撤销历史并允许普通新稿使用 Enter。保留非空稿 Clear draft、提交和切换时的原有清理规则，空稿不跨设备保存。拒绝提示、输入法、资源上限、断开清理、在线授权与 Send again 显式确认保持不变。
3. 原样复跑复现用例，补充主动退出与普通草稿正例。PR 和独立 main 双平台产品与 Desktop CI，复用 06C 手动重发、06G 竞争和 06I 断开回归。未开展实机验收，候选、调度和日志不改。

## 35. Desktop 06N 双平台复现与修复证据

[PR #265](https://github.com/valuetodays/lanlink/pull/265) 先提交设计 2a78e01a，再仅提交复现测试 59e0e820。[Windows](https://github.com/valuetodays/lanlink/actions/runs/52784655102/job/163382151711) 与 [Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52784655102/job/163382151703) 各有两项新增断言失败。Retry 后全选并按退格，分两例按 Ctrl+Z 或重新粘贴。两例均已恢复原文，普通 Enter 使编辑器返回发送意图。测试未调用 IPC，未观测实际重复报文。其余常规测试分别通过 156 和 160 项。失败版本未合并。

修复 e219bd46 保留同一重发编辑过程中暂时删空的确认标记。空重发稿点击 Cancel retry，非空稿点击 Clear draft，均清空正文、提示及撤销历史。普通空稿的 Dismiss 不变。切换时仍只暂存非空稿，不跨设备保留撤销栈。

- PR 合成 17bf8d48 的[产品 #706](https://github.com/valuetodays/lanlink/actions/runs/52785189685) 与 [Desktop #323](https://github.com/valuetodays/lanlink/actions/runs/52785189676) 通过。独立 main `44697ae3532b85bc6bb547b0a6f7e5b4477aacef` 的[产品 #707](https://github.com/valuetodays/lanlink/actions/runs/52788222831) 和 [Desktop #324](https://github.com/valuetodays/lanlink/actions/runs/52788222992) 八个作业全部通过。
- 两轮运行格式、严格 Clippy 和 `cargo test --manifest-path apps/desktop/Cargo.toml --locked`。[Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52788222992/job/163394372454) 常规 159 项通过，[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52788222992/job/163394373073) 163 项通过、常规忽略 8 项。两项复现原样转绿。新增点击取消后 Ctrl+Z 不恢复旧文、新稿 Enter 可提交的正例。
- 两轮 Ubuntu 06C 均由合成未知记录显式重发，经真实 IPC 获得独立 ACK。[06G](https://github.com/valuetodays/lanlink/actions/runs/52788222992/job/163394373115) 均为 `busy=2 restored=2 enter=2 cli=1`。双平台 IPC 稳定性及自有 Daemon 强退重连通过。隔离专项未注入本次删空与撤销序列。无自动重发、授权、日志、协议和调度变更。实机暂缓，固定候选 P02 #249、P03 #535/#224 不变。

## 36. Desktop 06O 设备状态与会话恢复（2026-12-31，实施前）

基线 981fcdfd，沿用 [01B3～01B7](25-parallel-development-and-desktop-plan.md)、[P02 设备表](23-phase-02-implementation-plan.md) 和 [P03 文本授权](26-phase-03-implementation-plan.md)。核查入口为 main 的 poll/draw 顺序、watch、live_devices、devices 与 conversations、device_list、draft、inbox 与 outbox、IPC users、Daemon session/text_delivery 和 Core peer_table/text_policy。设置恢复只影响本机偏好，见 [04B7](30-desktop-04b-settings.md)。发现和文本授权各自独立。

| 观察或操作 | 会话与草稿 | 发送与恢复 |
| --- | --- | --- |
| 完整快照同键 Online → Offline（收到退出）或 Stale（观察超时） | 仅状态变化时仍可阅读和编辑，保留普通稿与重发标记。筛选可隐藏设备行，不切换会话 | 两者均不提供提交，Enter 不排队。分别说明退出和观察过期，等待重新发现并检查授权 |
| 同键重新 Online | 只有仍保留的会话与草稿可继续。撤销或清稿后不复活 | 不能据此推定授权。要求本地订阅与 Active 会话一致、未停止，仍由 Daemon 复核权限。无自动发送或重发 |
| 新完整快照已无该键，含同端点换名、主机或接口 | 关对应详情和当前聊天，清该键草稿，旧菜单、待决点击失效。提示聊天关闭原因，其他仍存在的键按原规则保留 | 收件与未读仍属有界订阅，缺失键不出现在导航，不借给新键。同键再出现须主动打开，不恢复已清草稿 |
| 用户刷新或收到设备变化 | 立即隐藏旧行、菜单、详情内容和编辑器。保留搜索、状态和排序条件，结果按完整键核对 | 等待有效快照期间禁用旧目标。事件只要求重查，不从中推断状态或填充设备 |
| 查询资源受限 | 沿用 06F/G，最多 16 份非空暂存稿，各 8192 字节，关闭聊天 | Refresh devices 成功后主动打开匹配会话。区别于单次发送被拒 |
| 发现关闭、查询拒绝或其他查询故障 | 沿用查询失败清稿和关窗规则，给出相应状态。不能仅据此判定远端退出 | 检查发现配置或访问条件，无隐式启动或授权 |
| Watch 失联或跨帧重连 | 06J/D08 使设备、在途结果、订阅及旧内容失效，保留结果未知警告 | 恢复后等完整快照，单独检查文本状态并按需显式订阅 |
| 停止文本订阅、订阅结束或授权撤销 | Inbox 清历史、未读和草稿。Core 对 Stale、Offline、Forgotten、Reappeared 撤销已有 grant，Daemon 的 revoke_peer 结束整个文本 epoch，可能同时影响其他会话 | 不从断流猜测原因。区分未订阅、状态待查、文本关闭及拒绝。重新发现不能恢复旧 grant，须另行显式授权 |

分批实施与验收：

1. O1 先用可控时钟和合成完整快照重现两个窗口。Watch 已报告变化但查询被 250 ms 间隔挡住，或旧查询完成时下一次刷新还在排队。检查旧 Online 行能否继续被解析。另查手动刷新从点击到下一帧的间隙。先记录双平台失败，再将隐藏旧观察提前到刷新排队时，并在接收旧结果后、绘制前复核。沿用单槽、合并事件、完整结果对草稿的原有清理与断线丢弃；不丢弃错误或绕过撤销。
2. O2 在聊天内分别说明 Stale、Offline、文本状态和恢复动作，明确设备重新出现不授予发送权限。在设备区解释当前键消失的关窗。复用当前控件与有界状态，无消息副本或身份日志。合成快照组合搜索、状态排序、同键返回、同端点换键、未读及草稿，使用 egui 编辑和 Enter 检查离线与恢复，不提交真实文本。
3. O3 核对原样回归、双平台 PR 产品与 Desktop 工作流、合并后独立 main，复查 Linux 隔离 06C、06G 与进程重连，归档证据。设备变化可能连续发生，只有被 UI 消费的通知能触发失效，不承诺 IPC 原子同步。无网络调度、协议、日志、持久化、消息生命周期和授权规则变更。固定 P02 #249、P03 #535/#224，实机继续暂缓，两阶段保持开放。

## 37. Desktop 06O 双平台复现与恢复验证

[PR #267](https://github.com/valuetodays/lanlink/pull/267) 先记录 §36 设计 a28a9fab，再单独提交三项复现测试 16156c5a。[Windows](https://github.com/valuetodays/lanlink/actions/runs/52881763611/job/163711952062) 与 [Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52881763611/job/163711952009) 都在三项新增断言失败，其他常规测试分别通过 159 和 163 项。设备变化等待下一次查询、排队期间在途结果返回、手动点击 Refresh devices 当帧，三者均预期 Checking，实际仍为含 Online 行的 Snapshot。失败版本未合并。该证据只表明旧观察仍可供界面使用，未测到错误网络发送。

4fb54954 将隐藏观察、清空投影、作废菜单和取消待决点击集中到 begin_refresh。LiveDevices.poll 在处理查询结果后检查队列，仍有变化等待重查时，在绘制前隐藏刚返回的快照。点击刷新也在当帧隐藏。仍处理完整查询结果所要求的清稿、裁剪和拒绝，不延长旧键寿命。未修改 250 ms 间隔、单查询槽、Daemon 或协议。持续变化时可能连续显示刷新中，未承诺事件与快照原子同步。

de30ca6a 增加失联、退出、缺失键关窗与文本状态提示。f7950d9f 补充四项测试。PR 合成 caa0a458 与独立 main `ff79397de0488856478929a04eb260311daa7935` 各八个作业成功。两轮均执行格式、严格 Clippy、locked 常规测试和原有隔离专项。

| 运行 | 产品 | Desktop | Windows 2022 | Ubuntu 22.04 | Linux IPC 竞争 |
| --- | --- | --- | --- | --- | --- |
| PR | [#711](https://github.com/valuetodays/lanlink/actions/runs/52882347674) | [#326](https://github.com/valuetodays/lanlink/actions/runs/52882347804) | [166 通过](https://github.com/valuetodays/lanlink/actions/runs/52882347804/job/163713894819) | [170 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52882347804/job/163713894850) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52882347804/job/163713894805) |
| Main | [#712](https://github.com/valuetodays/lanlink/actions/runs/52884805228) | [#327](https://github.com/valuetodays/lanlink/actions/runs/52884805203) | [166 通过](https://github.com/valuetodays/lanlink/actions/runs/52884805203/job/163722151416) | [170 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52884805203/job/163722151549) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52884805203/job/163722151453) |

- 三项原样转绿。合成快照按 Online → Stale → Online → Offline → Online 切换，核对搜索、状态排序、Online 筛选、详情和会话绑定、重发稿、菜单和待决点击。同端点替换主机键不会继承草稿或未读。订阅未结束时，原键未读仍属原键，重新出现不会自动开窗或恢复已清草稿。
- egui 编辑测试以模拟活跃订阅分别准备普通稿和重发稿，离线帧不显示提交按钮，聚焦 Enter 后恢复在线不产生发件或在途提交。另一测试区分状态不可用、文本禁用、会话关闭和未订阅。状态变更与输入在不同层验证，没有把模拟活跃订阅当成真实授权在离线后仍然有效的证据。
- 双平台产品日志覆盖静默失联后遗忘、退出与重现、同轮退出重现仍撤权、过期后授权不恢复和 Daemon 撤权取消文本帧。双平台进程回归验证自有 Daemon 强退重连及重启前后 CLI 文本拒绝。两轮 Ubuntu 均通过 06C 显式重发与独立 ACK、共享服务异常退出清理、E4e 旧 ACK 及重启，06G 均为 `busy=2 restored=2 enter=2 cli=1`。
- 保留 [实机边界](31-phase-03-integrated-acceptance.md)，未在真实 LAN、桌面输入法或物理断链中执行上述组合。P02 #249、P03 #535/#224 不替换。两阶段继续开放。

## 38. Desktop 06P 设置打开期间的新消息提醒（2026-12-31，实施前）

基线 1b73d573。按 [桌面清单 §12](25-parallel-development-and-desktop-plan.md) 核查 D05 与 E08。main.rs 在编辑设置期间仍调用 LiveDevices.poll，但不绘制设备面板。History.receive 按收件时的运行开关记录一次性提示，DevicesPanel.draw 在会话绘制后才调用 take_alert 和 Toast.message。待验证设置打开时是否推迟了窗口关注命令或复位，及关闭设置后是否把旧收件当成新消息。

1. P1 抽出主窗绘制偏好和设备的原有分支，先不改变分支行为。用现有临时偏好目录、无 Watch 的 LiveDevices、合成收件和 egui 帧验证。对照普通后台收件、设置打开后失焦收件、持续失焦重复收件、重新聚焦、订阅清空。记录 RequestUserAttention 的 Informational 和 Reset，拒绝主动 Focus。单独检查设置内前台收件后取消设置再失焦是否迟发。先看双平台日志，不合并红灯。
2. P2 若复现，设置遮住设备时仍按当前运行开关处理一次提示和关注状态。保持正常路径在会话绘制后处理以尊重当帧可见性清未读。隐藏时不绘制会话和设备、不改变未读、不在设置上覆盖 Toast。沿用单条三秒期限和合并规则，关窗只能显示尚未过期的剩余提示，禁止重新计时或补发旧关注。不预览正文，不抢焦点。
3. P3 复跑原测试，补充设置草稿与成功保存、取消及停订的联动。遵守 [04B 设置](30-desktop-04b-settings.md)，编辑不改变运行开关，显式保存成功后生效。关闭时收到的消息不得因随后开启而追补。检查 PR、独立 main 的双平台产品和 Desktop 作业及 Ubuntu 隔离回归，归档失败与通过证据。
4. 不增加系统通知中心、后台线程、定时器或 IPC。保留授权、日志、草稿和消息生命周期、固定候选及实机边界。本批验证 egui 输出命令，不据此宣称真实窗口闪烁、最小化或系统提示体验通过。

## 39. Desktop 06P 双平台复现与自动化证据

[PR #271](https://github.com/valuetodays/lanlink/pull/271) 先提交 §38 设计 73a227bd，再以 7c897120 抽出主窗原有设置与设备绘制分支并增加三项测试。[Windows](https://github.com/valuetodays/lanlink/actions/runs/52923990268/job/163850589205) 和 [Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52923990268/job/163850589327) 都只有这三项新增测试失败，原常规测试分别通过 170 和 174 项。该提交未单独合并。

| 设置与焦点变化 | 修复前 | 修复后 |
| --- | --- | --- |
| 已开启提醒，打开设置后在后台收到消息 | 没有窗口关注命令 | 当帧发出 Informational，连续后台收件不重复请求，重新聚焦后可再次提醒 |
| 正常后台收件已请求关注，回到前台时设置仍打开 | 未发出 Reset | 只复位一次，未读保留 |
| 设置内前台收件，点击 Cancel，随后应用失焦 | 没有新收件仍发出关注请求 | 不补发，原消息仍未读 |

修复 f6779678 在主窗处理完偏好和可见的聊天后统一执行 update_alerts。设置隐藏设备面板时照常消费一次性提醒，无需绘制会话。保留会话当帧可见性判断和三秒单条提示，不把设置页草稿当作运行开关。没有新增计时任务、网络操作、授权、日志或原生通知中心。

PR 合成 b157f9bf 和独立 main `03665927d101b3ac46f9542fc79cc9f441002d2d` 各八个作业成功。两轮均执行格式、严格 Clippy 和 `cargo test --manifest-path apps/desktop/Cargo.toml --locked`。

| 运行 | 产品 | Desktop | Windows 2022 常规 | Ubuntu 22.04 常规 | Linux 竞争 |
| --- | --- | --- | --- | --- | --- |
| PR | [#720](https://github.com/valuetodays/lanlink/actions/runs/52924509560) | [#331](https://github.com/valuetodays/lanlink/actions/runs/52924509568) | [176 通过](https://github.com/valuetodays/lanlink/actions/runs/52924509568/job/163852278060) | [180 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52924509568/job/163852277855) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52924509568/job/163852277805) |
| Main | [#721](https://github.com/valuetodays/lanlink/actions/runs/52927437295) | [#332](https://github.com/valuetodays/lanlink/actions/runs/52927437336) | [176 通过](https://github.com/valuetodays/lanlink/actions/runs/52927437336/job/163861835079) | [180 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52927437336/job/163861835145) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52927437336/job/163861834753) |

- [六项测试](../apps/desktop/src/preferences/tests/alerts.rs) 中，前三项原样转绿。另三项验证订阅重置只复位一次、从关闭到显式保存开启后只提醒新收件、未保存的关闭选项不影响运行开关。使用临时偏好目录、实际后台保存、合成收件与 egui 点击。测试检查窗口命令、未读和设置遮挡期间没有通用提示或正文预览，同时断言没有主动 Focus 命令。
- 两轮均通过双平台 IPC 稳定性和自有 Daemon 强退重连。Ubuntu 06C 显式重发与独立 ACK、共享会话异常退出、E4e 恢复通过，06G 均为 `busy=2 restored=2 enter=2 cli=1`。上述隔离专项未执行设置窗口交互。
- 尚未验证真实操作系统关注效果、最小化、托盘或跨设备收件。D05 仍部分覆盖，P02 #249、P03 #535/#224 保持原样，实机暂缓，两阶段继续开放。

## 40. Desktop 06Q 退出确认与聊天窗口隔离设计

基线 `77bf5f55be95da691aba0509191c63710b1037e6`，承接 [设备与桌面计划 §13](25-parallel-development-and-desktop-plan.md#13-desktop-06p-设置与提醒联动)。只核查 Desktop 的退出确认、最小化与恢复。以下为验证计划。

### 40.1 调用路径和不变量

- main.rs 先轮询，再拦截关闭请求和处理托盘动作。退出待决时关闭弹出菜单并禁用中央面板，draw_workspace 先画设备，最后 ExitDialog 才画 Modal。devices.rs 的详情与会话通过 Context 单独创建 Window。inbox/history.rs 按所在 UI 的可见性、裁剪、底部与焦点清未读，draft/input.rs 在编辑器绘制前处理 Enter。需要验证父面板的禁用能否阻止这些行为，特别是首次关闭请求与键盘同帧。
- 退出选择生效前，受遮挡会话不能清未读、编辑、提交、切换或消费重发确认。保留原会话键、草稿、撤销边界及重发标志。取消后仅在会话重新可见且满足原门禁时才可清未读。恢复不主动聚焦或重放输入，用户能重新聚焦继续编辑。
- 最小化只请求最小化。验证明确报告最小化且焦点尚未更新时的未读保护、失焦收件及恢复。无最小化信息时保留原焦点判断。沿用 06P 提醒消费与复位，保持后台收件、撤销、断线及订阅结束处理，不因遮挡保留应清理的数据。确认退出仅关闭 Desktop。

### 40.2 小批次与证据边界

1. 06Q1 在 devices/tests 下用完整快照、合成收件、真实 egui 帧和关闭事件建立正常阅读、正常 Enter 对照。分别检查打开当帧、持续待决与最小化。只在测试构建观察编辑器提交意图，不建立发送工作线程，不向真实 IPC 提交。先在 Windows、Ubuntu 运行，区分断言失败与构建失败。
2. 06Q2 依复现范围在桌面绘制入口隔离交互，原样复跑。补充实际点击 Cancel、Minimize、手动重发稿、重新聚焦编辑、提醒和失效清理。保持退出确认按钮、设置编辑优先级及托盘恢复路径。无新增协议、定时器、网络参数、授权或日志。
3. 06Q3 产品及 Desktop PR 门禁全绿才合并，独立核对 main 两套工作流，并在本文件和 docs/25 归档。合成输入不证明操作系统投递、真实输入法、跨设备误发或托盘行为。实机继续暂缓，固定候选和阶段状态不变。

## 41. Desktop 06Q 退出确认与最小化复现及自动化证据

[PR #273](https://github.com/valuetodays/lanlink/pull/273) 依次提交 [设计](https://github.com/valuetodays/lanlink/commit/27c545929ef1f0df6c5840efd53081043d66d2e9)、[回归测试](https://github.com/valuetodays/lanlink/commit/dd5be0a2ae2804e735d0df046e342b0b781232db)、[修复与恢复测试](https://github.com/valuetodays/lanlink/commit/0213428ad642600a893dec3ffecaa12652eac94d)。

### 41.1 修复前

PR 合成 `bda434d3e1c594a7599bec444ab750ff1a3aa4bd` 的 [产品 #724](https://github.com/valuetodays/lanlink/actions/runs/52933552107) 通过。[Desktop #333](https://github.com/valuetodays/lanlink/actions/runs/52933552108) 在 [Windows](https://github.com/valuetodays/lanlink/actions/runs/52933552108/job/163882004830) 和 [Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52933552108/job/163882005071) 分别通过原有 176、180 项常规测试，均仅下列三项新断言失败。未在红灯时合并。

| 合成 egui 帧 | 双平台修复前 | 原测试修复后 |
| --- | --- | --- |
| 正常可见会话先读一条，关闭请求当帧及下一帧各收到一条 | 两帧未读均为 0 | 先 1 后 2 |
| 聚焦编辑器，已有普通草稿，关闭请求与 Enter 同帧 | 产生一次提交意图，与正常 Enter 对照相同 | 关闭当帧 0 次，正常对照 1 次 |
| 视口已报告最小化，焦点标志仍为真 | 当帧未读被清为 0 | 最小化和恢复后仍失焦时保持 1，重新聚焦且可见后为 0 |

测试在 Draft.draw 返回后、会话权限与工作线程检查前计数。未创建发送工作线程，不接触真实用户 IPC。证据只到编辑器提交意图，不能据此推断有消息发出、送达或被阅读。

### 41.2 修复与恢复边界

- 中央面板的禁用没有传递到通过 Context 创建的聊天窗口。设备面板现在先处理订阅结束清稿，再检查父 UI 是否禁用或视口是否明确报告最小化。命中时关闭设备菜单，取消待决的设备行点击，停止绘制设备列表、详情及聊天。释放草稿焦点和临时预编辑状态，普通遮挡不丢弃正文、撤销记录或重发标志。
- [六项回归](../apps/desktop/src/devices/tests/exit.rs) 保留前三项断言。新增测试点击确认框的 Cancel 和 Minimize。取消后同一会话保留原稿，确认期间的粘贴无效，输入框重新取得焦点后能继续编辑并用 Enter 产生新意图。最小化再恢复时重发稿仍需显式确认。订阅在确认期间结束时，未读与草稿立即清理，取消后不复活。
- 已启用提醒时，明确最小化按后台处理，即使焦点标志滞后。连续两条新收件只请求一次 Informational，恢复聚焦只发一次 Reset，不请求 Focus。未报告最小化时保留原焦点判断。复用 06P 提醒消费路径与原有轮询，不新增 IPC、依赖、日志或网络调度。

### 41.3 合并门禁

PR 合成 `42af5f966effcbe1504c01550b1bbc655cf1ec09` 与独立 main `129601a9e8c009cf0ee6a7fda390cef808d98822` 各八个作业成功。两轮包含格式、严格 Clippy 和 `cargo test --manifest-path apps/desktop/Cargo.toml --locked`。下表常规计数不重复累加进程或隔离专项。

| 运行 | 产品 | Desktop | Windows 2022 常规 | Ubuntu 22.04 常规 | Linux 竞争 |
| --- | --- | --- | --- | --- | --- |
| PR | [#725](https://github.com/valuetodays/lanlink/actions/runs/52934283109) | [#334](https://github.com/valuetodays/lanlink/actions/runs/52934283237) | [182 通过](https://github.com/valuetodays/lanlink/actions/runs/52934283237/job/163884450042) | [186 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52934283237/job/163884449950) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52934283237/job/163884449939) |
| Main | [#726](https://github.com/valuetodays/lanlink/actions/runs/52936909808) | [#335](https://github.com/valuetodays/lanlink/actions/runs/52936909795) | [182 通过](https://github.com/valuetodays/lanlink/actions/runs/52936909795/job/163893221055) | [186 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52936909795/job/163893221060) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52936909795/job/163893221208) |

两轮均通过双平台 IPC 稳定性和自有 Daemon 强退重连。Ubuntu 无托盘 Xvfb 恢复、06C 手动重发与独立 ACK、GUI 和 CLI 共享会话异常退出及 E4e 恢复通过，06G 两轮均为 `busy=2 restored=2 enter=2 cli=1`。这些专项沿用原流程，未在真实系统窗口操作确认框。真实最小化、输入法、托盘、系统提醒和跨设备收发继续暂缓。保留 P02 #249 和 P03 #535/#224，两阶段仍开放。

## 42. Desktop 06R 状态详情与会话隔离设计

基线 `eae7880e61af2e578158a37e042aaf26f64c5eb4`，承接 [桌面计划 §14](25-parallel-development-and-desktop-plan.md#14-desktop-06q-退出确认与最小化)。本节记录待验证设计。

### 42.1 状态与约束

- main.rs 在绘制中央面板前根据退出确认和设置编辑状态禁用面板。Status details 按钮随后才调用 StatusDialog.open，工作区绘制后再由 dialogs.rs 显示 Modal。状态框已经抑制 Toast，但会话窗口通过 Context 创建。06Q 设备面板只有在父 UI 禁用或明确最小化时才暂停。需分别核查按钮释放当帧与后续帧，不能仅依据 Modal 的名称推断行为。
- 从状态框打开当帧直到 OK 或 Escape 关闭当帧，保持后台收件、提醒消费与复位，遮挡期间不清未读、不修改草稿、不处理聊天提交。返回后仍须满足原可见性与焦点门禁，重发稿继续要求显式确认。订阅终止、撤销及断线仍按现有规则清理。退出确认优先，取消退出后不复活已关闭的状态框。
- 状态详情仍只读，不新增刷新、IPC、网络、权限、日志、通知或自动聚焦行为。保持 06P、06Q 既有设置与退出路径，保留固定候选及实机验收边界。

### 42.2 实施与验证顺序

1. 06R1 提取主窗现有绘制步骤供无原生窗口的 egui 测试直接调用，不改变绘制顺序或门禁。使用测试快照、合成收件、无发送工作线程的会话。正常可见阅读作对照，实际点击 Status details，在释放当帧和持续显示期间收件。另行构造编辑器仍有焦点时的打开状态，检查 Enter 意图和粘贴，区分指针点击与焦点边界，不推断真实网络发送。
2. 06R2 先核对 Windows、Ubuntu 失败位置和对照结果，再据实复用 06Q 暂停路径，原样复跑。补充实际点击 OK、Escape、失焦收件和恢复、订阅结束与退出确认接管测试，检查普通草稿及重发标记。避免在状态框另写未读、发送或草稿逻辑。
3. 06R3 产品与 Desktop 两套 PR 工作流通过才合并。复核独立 main 两套工作流及日志，在本文件与 docs/25 记录实际断言及边界。合成窗口事件不代替真实窗口管理器、输入法、托盘或跨设备验收。

## 43. Desktop 06R 状态详情双平台复现与恢复证据

[PR #275](https://github.com/valuetodays/lanlink/pull/275) 先提交[设计](https://github.com/valuetodays/lanlink/commit/e773cc48d58df39d5cbb9ba41aaed9b0c01fafbd)，随后[提取原主窗绘制步骤并新增三项回归](https://github.com/valuetodays/lanlink/commit/bc5bbc52c48da162768253419ce8d4526a2f4f64)。测试调用 Desktop.draw，沿用正式按钮、工作区与弹框的顺序。使用无托盘和实例锁的测试窗口、完整观察快照和合成收件，不创建发送工作线程。

### 43.1 修复前

PR 合成 `f1904986bbaf6c1ab67f47d8335620b70bd9dad1` 的[产品 #729](https://github.com/valuetodays/lanlink/actions/runs/52948578598) 通过，[Desktop #336](https://github.com/valuetodays/lanlink/actions/runs/52948578632) 失败。[Windows](https://github.com/valuetodays/lanlink/actions/runs/52948578632/job/163932249738) 与 [Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52948578632/job/163932249815) 分别通过原有常规测试 182 和 186 项，只有下列三项新增断言失败。未在此版本合并。

| 场景 | 两平台修复前 | 原样复跑 |
| --- | --- | --- |
| 用 egui 实际点击 Status details，按钮释放当帧和下一帧各收一条 | 未读依次为 0、0 | 依次为 1、2，正常可见对照为 0 |
| 普通草稿仍有焦点，直接调用 StatusDialog.open 并传入 Enter | 编辑器产生 1 次提交意图 | 遮挡时 0 次，正常对照 1 次 |
| 相同焦点边界下传入粘贴事件 | 合成草稿从 6 字节增至 13 字节 | 原文不变 |

后两项主动保留焦点以测试边界，没有证明每次指针点击都能留下输入焦点。提交意图计数在发送权限检查前，不能由此推断真实 IPC 已提交或消息已发出。

### 43.2 修复和恢复

[修复提交](https://github.com/valuetodays/lanlink/commit/a9fa1620c7b45648ffe5aca1069114ebc40324eb) 在中央面板开始绘制时检查已打开的状态框，并在 Status details 按钮触发时立即禁用后续工作区。这样能覆盖按钮释放当帧，沿用 06Q 的清理、挂起与焦点处理。关闭弹框的帧仍受保护，随后才重新走正常可见性判断。保留后台轮询、状态读取、06P 提醒消费与退出优先级，未修改网络调度、授权、日志或消息生命周期。

[八项测试](../apps/desktop/src/devices/tests/status_details.rs) 中，前三项原样复跑，另五项覆盖以下路径。

- 点击 OK 保留普通稿与完整设备键。返回后失焦时仍保留未读，重新聚焦且可见后才清零，编辑器未获焦时 Enter 不产生提交意图。
- Escape 关闭后保留重发标志，编辑器重新聚焦后 Enter 仍不能确认重发。启用提醒后，遮挡期间失焦连续收件只发一次 Informational，聚焦只发一次 Reset，不抢焦点，关闭后不重放。
- 订阅结束时立即清理未读和有效草稿，关闭弹框后不恢复旧稿。
- 退出确认接管状态弹框。取消退出后状态弹框不重新出现，交接时保留未读。
- 点击弹框背景关闭时不提前清未读，重新显示有效聊天后恢复阅读。

### 43.3 合并门禁

PR 合成 `df1040e1dbe8d3c9e9498343c585bbc362bbbefe` 与独立 main `85936a92ceaa04316f4a27a8c04c29404dd865d4` 各八个作业成功。两轮均执行格式检查、严格 Clippy 和 `cargo test --manifest-path apps/desktop/Cargo.toml --locked`。下表常规计数不累加进程与隔离专项。

| 运行 | 产品 | Desktop | Windows 2022 常规 | Ubuntu 22.04 常规 | Linux 竞争 |
| --- | --- | --- | --- | --- | --- |
| PR | [#730](https://github.com/valuetodays/lanlink/actions/runs/52948944674) | [#337](https://github.com/valuetodays/lanlink/actions/runs/52948944807) | [190 通过](https://github.com/valuetodays/lanlink/actions/runs/52948944807/job/163933449629) | [194 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52948944807/job/163933449277) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52948944807/job/163933449593) |
| Main | [#731](https://github.com/valuetodays/lanlink/actions/runs/52951386529) | [#338](https://github.com/valuetodays/lanlink/actions/runs/52951386471) | [190 通过](https://github.com/valuetodays/lanlink/actions/runs/52951386471/job/163941640138) | [194 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/52951386471/job/163941640514) | [06G](https://github.com/valuetodays/lanlink/actions/runs/52951386471/job/163941640513) |

两轮均通过双平台 IPC 稳定性、自有 Daemon 强退重连，Ubuntu 06C 显式重发及独立 ACK、共享会话异常退出、E4e 恢复通过，06G 均为 `busy=2 restored=2 enter=2 cli=1`。上述专项没有在真实系统中操作状态详情。实机、输入法、托盘与跨设备验收继续暂缓，P02 #249 及 P03 #535/#224 保留，两阶段仍开放。

## 44. Desktop 06S 从发现到收发的状态与操作设计（2027-01-01，实施前）

基线 `870c2b164adafb7a9aa00ddffd5b63227d674c7a`，承接 [桌面计划 §21.3](25-parallel-development-and-desktop-plan.md)。先核对三个独立条件。设备快照给出观测状态，Check messaging 查询 Daemon 的消息状态，Start receiving 是 Desktop 本地的显式订阅。CLI 也能持有同一会话的订阅。Active 不能证明本窗口已订阅，设备 Online 不能证明有发送权限。

### 44.1 操作路径和待验证风险

| 路径 | 界面与操作要求 |
| --- | --- |
| 普通启动或仅发现 | 设备可见时仍可编辑草稿。消息 Disabled 不给启动订阅或发送按钮。查询中、不可用、超时、拒绝和关闭应有各自的状态说明 |
| Pending 或 CLI 已激活 | 在主窗明确 Desktop 尚未订阅。保留明文及授权范围提示。只允许针对当前观测主动开始。握手尚未完成、会话不一致或本地停止中都不能发送 |
| 正常收发 | 只在 Online、订阅线程有效且本地会话与 Active 一致时提供发送。Daemon 仍复核权限。Stale、Offline 不发送，重发仍要明确确认 |
| Stop and clear | 明确停止与清空的是本地订阅。CLI 仍持有订阅时，Desktop 不自动重入。最后一个订阅释放后的实际状态以重新查询为准 |
| 拒绝、撤销或断开 | 清稿及清除历史按既有规则。保留结果未知警告，禁止自动重发。连接恢复后等新快照与消息状态，仍需主动订阅 |

- inbox.rs 的 Start receiving 目前使用按钮位置生成的 ID。待测按下到释放之间从 Pending 变为 Active、Active 会话换号，以及读数失效后原值返回时，旧点击能否启动未确认的订阅。用无副作用的动作返回值观测，测试不触达本机 IPC。
- inbox/outbox.rs 的 reset 会清除 requesting，保留 pending 等待旧线程结束。compose 只检查 pending 时可能把旧操作误报为正在提交。需验证旧工作槽确实阻止重复提交，迟到回复不能恢复旧状态。
- live_devices.rs、text_status.rs、inbox.rs 共同绘制主窗。核对 Disabled、Closed、检查失败、CLI 已激活但本地未接收、会话不一致及正常订阅时实际显示的提示和按钮，避免仅从聊天窗口推断全局状态。

### 44.2 分批实施和验收

1. 提取现有订阅按钮的界面动作，保留原逻辑。用 egui 按下和释放、受控通道和合成完整键，在 Windows 与 Ubuntu 运行回归。分开记录旧行为、缺少的提示和测试本身的错误。
2. 只修复已确认的风险并补充指引。沿用单次显式订阅、只读状态查询、会话匹配、单个发送工作槽和原清理顺序。不得记录正文或会话编号，不改授权、IPC、网络调度、超时、重试和候选。
3. 扩展现有 Linux 隔离 shared_clients 用例。在 CLI 单次接收仍等待首包时，Desktop 主动停止并等工作线程退出，核对 Daemon 仍为 Active，再显式订阅。保留随后双端收件、CLI 退出、反序 ACK、撤销、强退与日志检查。不放宽原有隔离和时间限制。
4. 双平台产品及 Desktop PR 门禁通过后合并，独立核对 main 日志并归档。保留 P02 #249、P03 #535/#224 和所有实机项，两个阶段继续开放。

## 45. Desktop 06S 双平台复现与共享会话验证

[PR #282](https://github.com/valuetodays/lanlink/pull/282) 先记录[设计](https://github.com/valuetodays/lanlink/commit/ffe2e3f1a4d0cb58dede52e809a9861fcb5566e0)，再将接收按钮的动作交给可观察的回调。正式入口仍调用原先的订阅实现。常规测试只收集界面动作，避免在测试错误点击时订阅本机服务。

### 45.1 修复前的证据

- [Desktop #352](https://github.com/valuetodays/lanlink/actions/runs/53093085440) 两平台停在测试辅助函数的 rustfmt 换行检查，未执行功能断言。
- [格式修正后的测试提交](https://github.com/valuetodays/lanlink/commit/53a30963faf85ae6ca80b9dced58f8fde40ff87f) 的 PR 合成 `6c0eabfb47240ece04c00dc01ca8d5b8da4e9346` 通过[产品 #752](https://github.com/valuetodays/lanlink/actions/runs/53093477910)。Desktop #353 的 [Windows](https://github.com/valuetodays/lanlink/actions/runs/53093477916/job/164410127571) 为 210 通过、6 失败，[Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/53093477916/job/164410127781) 为 214 通过、6 失败，另 8 项常规忽略。7 项新增中，在线设备无消息授权状态时不显示接收或发送按钮的对照已通过。
- 两项失败复现旧点击产生订阅意图。按下时为 Active 的会话，释放前读数换号，或读数暂时失效再恢复原值，旧按钮都可能把释放交给当前目标。此测试没有联网，不能据此推断实际建立了订阅或绕过了 Daemon 的权限检查。
- 一项失败复现订阅重置后旧工作槽仍显示正在提交。另三项分别缺少本地未订阅、停止后仍未订阅、会话不匹配的明确提示。原有会话号不一致时的发送限制已经生效，未观察到自动重订阅。

### 45.2 修复和复跑

[界面修复](https://github.com/valuetodays/lanlink/commit/46a9c3a7d400f213572c54ec9a787f96f9fc6a9b) 在消息状态读数发生变化时更新按钮使用的本地序号。清除读数后再次出现同一值也需要重新操作。序号只用于界面交互，不作为身份或授权。保留原会话核对及只读复查。发送请求被清理后，旧线程退出前仍占用工作槽，界面说明正在等待旧线程结束。迟到回复不恢复记录或撤销结果未知警告。

原样复跑 [6 项操作测试](../apps/desktop/src/inbox/tests/workflow.rs) 和 [1 项旧发送反馈测试](../apps/desktop/src/inbox/outbox/tests.rs)。另增 [1 项消息状态与接收按钮测试](../apps/desktop/src/text_status.rs)，检查不可用、关闭、未启用、超时、查询拒绝、Pending 及 Active。新点击、状态恢复、停止、重新确认同一会话均有覆盖。

PR 合成 `bf8c90d73fdaf0a38c864fc73e6e9e00ceeb502e` 和独立 main `249536301d1e4f113a775c9636797fb46d581070` 各通过产品 2 个、Desktop 6 个作业。两轮分别执行格式检查、严格 Clippy、`cargo test --manifest-path apps/desktop/Cargo.toml --locked`、实际进程和隔离专项。常规忽略项不计入通过数。

| 运行 | 产品 | Desktop | Windows 2022 | Ubuntu 22.04 | 快照专项 | 文本专项 |
| --- | --- | --- | --- | --- | --- | --- |
| PR | [#753](https://github.com/valuetodays/lanlink/actions/runs/53093951700) | [#354](https://github.com/valuetodays/lanlink/actions/runs/53093951693) | [217 通过](https://github.com/valuetodays/lanlink/actions/runs/53093951693/job/164411616331) | [221 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/53093951693/job/164411616357) | [快照与竞争](https://github.com/valuetodays/lanlink/actions/runs/53093951693/job/164411616364) | [首发与单向文本](https://github.com/valuetodays/lanlink/actions/runs/53093951693/job/164411616402) |
| Main | [#754](https://github.com/valuetodays/lanlink/actions/runs/53096069591) | [#355](https://github.com/valuetodays/lanlink/actions/runs/53096069673) | [217 通过](https://github.com/valuetodays/lanlink/actions/runs/53096069673/job/164418236142) | [221 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/53096069673/job/164418235866) | [快照与竞争](https://github.com/valuetodays/lanlink/actions/runs/53096069673/job/164418236094) | [首发与单向文本](https://github.com/valuetodays/lanlink/actions/runs/53096069673/job/164418236099) |

### 45.3 CLI 持有订阅时 Desktop 停止与重新接入

- [扩展的 shared_clients 用例](../apps/desktop/src/inbox/tests/private_receive.rs)由现有 tools/desktop/verify_status.py 和 Linux 私有网络控制器执行。使用 Release CLI、Desktop 与 Daemon 测试进程、真实本机 IPC 和隔离网络对端。沿用原命名空间检查、超时和收尾条件。
- 两轮 Ubuntu 的 Desktop 作业均打印 `[PASS] 06S Desktop stopped, CLI held Active, explicit Desktop rejoin`。CLI 显式启动单次接收后，Desktop 通过实际 egui 按钮接入同一会话。Desktop 点击 Stop and clear，等本地接收线程结束后核对清稿信号和无错误退出，重新查询仍为原 Active。只绘制界面没有新订阅，点击 Start receiving 后才重新握手。
- 随后两端收到同一入站包 201。单次 CLI 接收结束后，Desktop 和 CLI 的发送按反序 ACK 分别确认，包 203 作为顺序屏障。原撤销及异常退出用例保留。双平台自有 Daemon 强退重连、IPC 稳定性、Ubuntu 06C 手动重发、E4e 及 06G 均通过，06G 两轮为 `busy=2 restored=2 enter=2 cli=1`。ACK 匹配不证明身份、送达或已读。
- 单测中的跨读数点击和迟到回复为可控合成场景，未在真实设备上制造会话切换。实机、Windows D2c 正例和第三方兼容继续暂缓。未改授权、协议、网络调度、日志、持久化或固定候选。P02 #249 与 P03 #535/#224 保留，两阶段仍开放。

## 46. Desktop 06T 多设备收件人核对与跨会话操作保护（2027-01-02，实施前）

### 46.1 核查与目标

基线 `dfadb8b9487fc89274675a5a80d124eb90265955`。搜索结果、详情和聊天标题已有转义后的名称、主机、数值端点和接口范围。方向键选择后 Enter 仅开详情。最近会话按完整 PeerKey 去重，但常驻文字只列名称和端点，主机和接口需悬停核对。同名同端点时先解决选择前无法直接辨别的问题。保留聊天标题的未认证提示，所有字段均为观察数据。

检查普通发送、重发确认和清稿时按下与释放跨越会话切换的行为。编辑器换键已重置焦点和撤销状态，按钮还需单独检查。先用固定布局和受控切换隔离 egui 操作，测量发送意图，绝不为复现而提交 IPC。该场景不预设已发生真实误发。

### 46.2 小批次方案与门禁

1. T1 在 inbox/outbox.rs 分离现有绘制和提交边界，保留原条件，单测只取提交意图。使用合成订阅和两份独立草稿，按下后替换当前完整键，释放不能发送、重发或清理另一份草稿。新点击应仅作用于当前会话。设备测试构造同名、同端点、不同主机或接口的近期会话，核查窄栏、搜索无匹配、资源拒绝与手动恢复。先跑双平台，保留失败和通过的对照。
2. T2 对已证实的按钮问题用完整键区分控件，隔离重发与普通动作。保持 Enter、输入法、撤销、离线和订阅限制。devices/conversations.rs 仅对会话列表内共用端点的记录补充可直接阅读的主机和接口，复用安全转义，允许换行。不增加持久身份、正文副本、网络、日志或剪贴板操作。不改变列表排序、已读、清稿、授权和发送语义。
3. T3 原样复跑，检查 PR 双平台产品及 Desktop 全部作业，合并后复核独立 main 和隔离专项，再归档结果。真实输入设备、DPI、跨机通信继续暂缓。固定候选与正式调度保持不变。

## 47. Desktop 06T 收件人核对与跨会话操作验证

### 47.1 双平台复现

[PR #284](https://github.com/valuetodays/lanlink/pull/284) 先提交[设计](https://github.com/valuetodays/lanlink/commit/3685670e688d8150ee213a194000851e82aae775)，再在 [outbox](../apps/desktop/src/inbox/outbox.rs) 拆出提交前的界面判断。生产路径仍核对在线、同一活动订阅、编辑状态和工作槽。测试仅记录界面返回的提交意图及其目标，不进入 IPC。

- [Desktop #356](https://github.com/valuetodays/lanlink/actions/runs/53258512473) 的两个常规作业在 rustfmt 换行检查停止。只将测试的快照参数拆行后，[测试提交](https://github.com/valuetodays/lanlink/commit/e9909e920aa9d62bfe4f281a238a59448088fb5a)的合成版本 `789399c889ebdff34a20088ce5b30f7edf3de42c` 通过[产品 #758](https://github.com/valuetodays/lanlink/actions/runs/53258600863)。
- Desktop #357 的 [Windows](https://github.com/valuetodays/lanlink/actions/runs/53258600814/job/164932176586) 为 217 通过、6 失败，[Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/53258600814/job/164932176558) 为 221 通过、6 失败，另 8 项常规忽略。失败均为本批新增。
- [4 项编辑区回归](../apps/desktop/src/inbox/outbox/recipient.rs)在相同布局下分别只替换主机、端口、接口或名称。按下 Send 后换主机或端口、按下 Send again 后换接口，释放均产生对第二个收件人的提交意图。按下 Clear draft 后换名称，释放清空了第二份重发稿。测试直接在两帧之间切换收件人，未在原生窗口中复现这一切换过程，未观察真实误发。
- [2 项会话列表回归](../apps/desktop/src/devices/tests/recipients.rs)使用同名同端点的两份重发稿。资源拒绝后重新取得完整快照，即使搜索无匹配，会话列表仍能解析两份记录，但原常驻文字未提供区分主机或接口所需的信息。

### 47.2 修复与原样复跑

[操作保护](https://github.com/valuetodays/lanlink/commit/10f0c86858238d67ee9920faf5c7580d23f3b35d)为编辑区和提交按钮分别设定 egui 控件范围，包含完整 PeerKey、当前订阅会话及重发标志。提交按钮还区分 Send 与 Send again。编辑器仍用原显式 ID，换键时由 Draft::bind 清理焦点和撤销历史。旧释放不再提交或清空另一份草稿。重新点击仅作用于第二个目标，切回后第一份内容与重发标志仍在。

[会话列表](https://github.com/valuetodays/lanlink/commit/c53fc3b095119fff9c892521db727ee679d52711)只统计当前可解析的会话。共用 IPv4 和端口的条目补充接口范围和转义主机并允许换行。180 逻辑点宽的合成侧栏检查两条文字均未省略，点击第一条恢复对应重发稿，另一份仍保留。无共用端点时沿用原显示。搜索、详情与聊天标题已能核对四个字段，未改变方向键选择、Enter 开详情或未读条件。

PR 合成 `cecd5d179c44d34d19a2cc956fd7f2806a58f590`，独立 main `87eb530564226e0d7812fdf160e9065441a388ff`。Windows 2022 和 Ubuntu 22.04 均执行 rustfmt、严格 Clippy、`cargo test --manifest-path apps/desktop/Cargo.toml --locked`，上述 6 项测试原样通过。每轮产品 2 个作业与 Desktop 6 个作业均成功。

| 运行 | 产品 | Desktop | Windows | Ubuntu |
| --- | --- | --- | --- | --- |
| PR | [#759](https://github.com/valuetodays/lanlink/actions/runs/53259604882) | [#358](https://github.com/valuetodays/lanlink/actions/runs/53259604934) | [223 通过](https://github.com/valuetodays/lanlink/actions/runs/53259604934/job/164935347319) | [227 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/53259604934/job/164935347393) |
| Main | [#760](https://github.com/valuetodays/lanlink/actions/runs/53261701512) | [#359](https://github.com/valuetodays/lanlink/actions/runs/53261701454) | [223 通过](https://github.com/valuetodays/lanlink/actions/runs/53261701454/job/164941992489) | [227 通过，8 忽略](https://github.com/valuetodays/lanlink/actions/runs/53261701454/job/164941992220) |

隔离专项与常规计数分开。两轮 Ubuntu 的 06C 手动重发、06S 显式重新订阅、共享会话收发及异常退出均通过。06G 的 [PR](https://github.com/valuetodays/lanlink/actions/runs/53259604934/job/164935347458) 和 [Main](https://github.com/valuetodays/lanlink/actions/runs/53261701454/job/164941992429) 均记录 `busy=2 restored=2 enter=2 cli=1`。双平台强退重连与 IPC 稳定性通过。

未改协议、网络调度、授权、日志、持久化或实际提交路径的 IPC 参数。观察字段不能认证身份，ACK 匹配不保证送达或已读。跨设备实机、原生输入、DPI 和第三方兼容仍待验收。P02 #249 和 P03 #535/#224 固定候选保持不变，两阶段仍开放。
