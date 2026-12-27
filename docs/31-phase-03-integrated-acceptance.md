# 31 · P03.05A 综合自动化验收

按 [研发顺序 §1](27-desktop-06a-conversation.md) 第七项推进。起点为 `e5edeb7fb884fd4b48160307780c4eb6f164cf7e`（[main #529](https://github.com/valuetodays/lanlink/actions/runs/52113788399)）。最近产品提交 `0e8cbf3195602cdb3ae7b3535dde02f40b543b4b` 的 [产品 #527](https://github.com/valuetodays/lanlink/actions/runs/52112413371) 和 [Desktop #218](https://github.com/valuetodays/lanlink/actions/runs/52112413409) 已通过，计数与专项耗时见 [04B6 §8.2](30-desktop-04b-settings.md)。以下先定义验收条件，分批补实际证据。

## 1. 按现有代码划分覆盖范围

| 已有验证入口 | 已覆盖 | 本轮处理 |
| --- | --- | --- |
| [P01.05B](21-phase-01-integration-verification.md) 的 tools/p01-05/verify-integrated-ipc.py | 下载的 Release 混合 IPC、容量、其他账号拒绝、CLI 断流与进程强退恢复 | 保留。普通事件权限不等于跨账户文本正例，不复制账号管理脚本 |
| tools/desktop/verify_status.py 的 cycle、watch_cycle | 两平台 Release Desktop 读状态、设备和订阅，CLI 正常停机，Desktop 观察 absent → connected → lost → reconnected | A1 增补异常退出时同一个 Desktop 进程的观察与 CLI 文本拒绝，保留正常路径 |
| [P03.02～03](26-phase-03-implementation-plan.md) 的 Core、D2a/b、E3 及 packet_state | 重复、错源、迟到、超时、有限重试、撤销、隔离进程强退及原编号文件 4097 恢复 | 复用既有时钟和真实 UDP 故障用例。补同时在途的客户端断流，避免为每个入口重复整套协议测试 |
| apps/daemon/src/text_delivery.rs、B2c2/3 | 快慢订阅隔离、最后一个退出、部分写、撤销、连接丢失拒绝旧 epoch | A2 检查一个客户端结束时其他订阅继续有效。A3 检查 Daemon 异常结束时清空和停止 |
| Desktop private_receive、CLI C2c、前台 D | Desktop 真实 egui 交互和乱序 ACK、CLI 临时订阅与精确键、Linux 正式 Release 配对及 journal，分别运行 | 同一个 Daemon 下的两个入口尚缺联合证据。检查同一入站、同一目标交叉 ACK、单端退出与日志 |
| [P02.06/07](24-phase-02-target-acceptance.md)、[构建追溯 §6～7](14-build-provenance.md) | 双程序 schema 2、下载校验、设备预检与异常恢复脚本，Desktop 单独核对版本 | 复用现有下载与预检。Desktop 当前未进入双程序归档，另做可追溯的三程序 P03 候选 |

GUI 是主入口，CLI 供调试、自动化和无桌面环境使用。只由 Daemon 持有产品 UDP。测试对端仅在隔离网络发合成包。ACK 只表示匹配，不能证明身份、已读或送达。任何失败先判明产品或测试缺陷，修复后保留回归与失败记录，不增加隐式授权、自动重发、静默降级或旧身份迁移。

## 2. 执行顺序与判定

### A1 双平台默认关闭与异常恢复

沿用专用 runner 的 Release watch_cycle，保留原有两轮正常断开。新一轮先确认不存在其他 Daemon，独立临时目录和进程句柄。Desktop 确认连接且 CLI 可查状态后，校验 textstatus 无会话，显式接收和合成 stdin 发送仍被拒，拒绝后再查。只强退本次启动的子进程，要求非零退出、Desktop 丢失连接。显式启动新 Daemon 后同一 Desktop 重新连接，重复关闭检查，正常停止并核查日志。设备观察可恢复，文本不会自动订阅。禁止把这里的普通 IPC 重连算作文本重连。

### A2 Ubuntu 共用 Daemon

复用 tools/p02-04/verify-linux-isolation.py 的私有 user/net/mount namespace、tmpfs、两条 veth、无默认路由、对端脚本和有界回收。保留 Desktop 单独激活及 CLI 单独激活测试。组合路径使用实际 Desktop 测试进程、Daemon 测试进程的正式 v1 IPC、Release CLI 和真实 UDP。区分测试进程与正式窗口、全 Release 配对。

1. 等待发现完成和 Pending。先显式启动 CLI 订阅，以 Active 为同步点。Desktop 读取 Active 后仍要点击 Start receiving，确认会话一致再注入正文。禁止靠 sleep 猜订阅已就绪。
2. 比对同一入站包号、正文、Desktop 渲染和 CLI 机器输出，检查仅一份网络 ACK，排除链路保持安静。单次 CLI 收件结束后 Desktop 仍能发送。
3. 同目标先 Desktop 提交，再从 CLI stdin 提交，按线包号反序确认。先检查 CLI 的 session、sequence、终态，再用后续入站事件作顺序屏障，确认 Desktop 仍在等待自己的 ACK，最后才确认 Desktop。断言没有多出的发送记录。不得以排队成功代替终态。
4. 对端退出后检查 Desktop 清空、会话关闭、原端口可绑定、原 journal 继续分配。合成正文、目标和原始输出不进入默认日志或报告。直接运行隔离专项须在 IPC 前失败。

### A3 在途断流与安全回归

沿用 A2 的受控启动，观察已受理和出站后扣住 ACK，只终止自有 Daemon。验证 CLI 不报告成功、Desktop 清空并提醒未决结果、资源可释放，无自动重发。编号恢复保留 E3 原 journal 强退重开及 D 的正式前台证据，禁止在新空目录伪造恢复。复核现有权限、重复、超时和撤销专项，按实际缺口补负例。若已有证据可覆盖某项，记录对应断言和限制。

### A4 独立候选与可复核构建

保留原双程序 schema 2 和 P02 消费者。先核对 CI 下载器及双锁文件，另行归档 Desktop Release，同一 main push SHA、版本、target、profile 和 tag 才能配对。记录两个 workflow 的 run、attempt、artifact ID、外层 digest、内部文件清单及 SHA-256。下载后先验完整性，再逐个执行构建信息，拒绝缺失、多余、重复、路径越界、混用平台或提交。PR 只验流程。锁定版本、源码、依赖及构建命令可复核，未做独立重建比对前不宣称逐字节可复现。候选选择须等独立 main 双工作流通过。

### A5 集中验收工具与稳定性

复用 tools/p02-07 和 P01 验收工具能独立复用的部分，分离离线包检查、默认关闭预检、授权后人工步骤。合成负例验证报告字段白名单与失败退出。报告记录平台、版本、提交、场景、通过/失败/阻塞/未执行、UTC 开始结束、单调耗时和汇总，不写正文、路径、账户、地址或原始命令。网络步骤先重新枚举并人工确认接口、身份和对端，不能沿用上次参数。届时提供 Git Bash 单行命令和预计耗时。

先利用现有有界压力、循环和每轮资源重获，分开计控制器耗时、业务延时与 CI 构建耗时。短轮次观察成功数、失败数和资源释放，样本足够再报告分位数。长稳、真实 LAN 性能和桌面资源另记，不用 CI 时间承诺吞吐量或扩大到性能监控功能。

## 3. 门禁与保留项

每批按精确 PR head 检查 Windows / Ubuntu 产品与 Desktop 两套 workflow，全部成功才合并，再检查独立 main push、关键日志和 ignored 专项，补入本文。仅文档受 Desktop 路径过滤时单列最近实际代码证据。新增验证入口必须触发对应工作流。失败和未执行项分开列示。

[P02 固定 #249](https://github.com/valuetodays/lanlink/actions/runs/51605936870) 保留 `e1ccdec2707f083abcad0da9c7c93197f1a58e8f`，P03 不得替换。B3、普通账户、物理断链、飞秋、Windows D2c 私网正例与多网卡授权、中文输入法/字体/候选窗、跨机双入口、托盘通知、剪贴板、多屏和 DPI 暂缓。Windows 正式文本启动继续拒绝。P02、P03 保持开放，不扩到图片、文件、群聊或持久历史。

## 4. A1 实际证据

[PR #188](https://github.com/valuetodays/lanlink/pull/188) head `5e64fe077156cb23d67e15135922cf9ba36a88cb`，产品 [#530](https://github.com/valuetodays/lanlink/actions/runs/52115292872)、Desktop [#219](https://github.com/valuetodays/lanlink/actions/runs/52115292819)。独立 main `48ef3e8e353cee2d02055b2d4848c8287eca5ba1`，产品 [#531](https://github.com/valuetodays/lanlink/actions/runs/52116041657)、Desktop [#220](https://github.com/valuetodays/lanlink/actions/runs/52116041707)。两轮 Windows 和 Ubuntu 均成功。

- [Windows](https://github.com/valuetodays/lanlink/actions/runs/52116041707/job/161149749799) 和 [Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52116041707/job/161149749627) 的 Release 进程脚本分别为 14.547 秒、47.855 秒。含既有专项，不能当作重连延迟。两端均记录 A1 通过，正常退出路径仍在。
- 在专用 CI 账户启动默认 Daemon，同一 Desktop live probe 观察 ABSENT、CONNECTED、LOST、RECONNECTED。自有进程强退前和新进程就绪后各查两次 textstatus，均 disabled 且 session 为空。receivetext 和 sendtext 均退出 4，stdout 为空，stderr 为 ACCESS_DENIED。CLI 日志存在且未发现测试正文、目标地址和指定名称编码。
- 常规 Rust 计数与 [04B6 §8.2](30-desktop-04b-settings.md) 一致。两平台均保留两轮 31 槽位和 512 条有序最大键事件压力回归。仅普通设备观察重连，不开启文本。P02 #249、实机与 Windows D2c 保留。

## 5. A2/A3 实际证据

[PR #189](https://github.com/valuetodays/lanlink/pull/189) head `74891783af143cb494cac4bb0987ea4613f83364`，产品 [#532](https://github.com/valuetodays/lanlink/actions/runs/52116080056)、Desktop [#221](https://github.com/valuetodays/lanlink/actions/runs/52116080058)。独立 main `a5a9c20e2873ac22719e800d64beb71354214cb7`，产品 [#533](https://github.com/valuetodays/lanlink/actions/runs/52116853496)、Desktop [#222](https://github.com/valuetodays/lanlink/actions/runs/52116853497)。两轮 Windows 和 Ubuntu 均成功。

[Ubuntu Desktop 日志](https://github.com/valuetodays/lanlink/actions/runs/52116853497/job/161152353816) 记录了两项新测试绕开控制器均先拒绝，随后在各自隔离环境运行。使用同一进程内的真实 Daemon 服务、不同进程的 Desktop egui 测试客户端和 Release CLI，通过正式 IPC 与隔离 UDP 对端交互。两端 GUI 常规为 Windows 129、Ubuntu 130，Ubuntu 另有 5 项 ignored，托盘、发现、独立文本与两项新增专项均另跑。

| Ubuntu 控制器 | PR #189 | 独立 main #222 | 判定 |
| --- | ---: | ---: | --- |
| A2 同会话双入口 | 3.071 s | 3.071 s | 双方收到 201、单次收件端退出、两条发送独立确认、撤销后恢复 4097 |
| A3 在途强退 | 4.728 s | 4.723 s | 原号重试、断流、结果未知、清空与端口释放 |

- A2 的会话为 1。Desktop 序列 1、CLI 序列 2 分别对应包号 4、5。先确认 5，CLI 单条 JSON 返回 ack_matched，退出 0。后续入站 203 收到包号 6 的 ACK，Desktop 仍等待 4，只有确认 4 后自己的发送记录才终结。随后收到对端 EXIT，关闭、清空并验证同 journal 后续编号。CLI 日志检查未发现合成正文、目标地址和名称编码。
- A3 不发这两个 ACK。对端观测两条原字节重试后仅 SIGKILL 自有 Daemon。CLI 退出 12，stderr 为 DISCONNECTED，stdout 保留已受理 ID 和 outcome_unknown。Desktop 清空会话和记录，标记发送中断并请求清理草稿。端口可重新绑定，两条链路观察期安静。此用例没有在空目录重建身份。
- [产品 #533 Ubuntu 日志](https://github.com/valuetodays/lanlink/actions/runs/52116853496/job/161152353412) 保留 D2b 队列溢出、迟到 ACK 与撤销，E3c2b2 原 journal 强退后新授权与线号 4097～4100。原有 C1b2/C2c/D 正式前台路径仍各自运行。客户端断线清理与普通事件重连分开验收。此处没有真实窗口跨机体验或 Windows 文本正例。

## 6. A4 实际构建与独立 P03 候选

[PR #190](https://github.com/valuetodays/lanlink/pull/190) head `efba103b90f55a9a9d041d7e78624097d0303c5d`，产品 [#534](https://github.com/valuetodays/lanlink/actions/runs/52116910864)、Desktop [#223](https://github.com/valuetodays/lanlink/actions/runs/52116910847)。独立 main `c2137ac7ddfc38d650c863189b18857a2f91a764`，产品 [#535](https://github.com/valuetodays/lanlink/actions/runs/52117552382)、Desktop [#224](https://github.com/valuetodays/lanlink/actions/runs/52117552414)。两轮 Windows 和 Ubuntu 均成功。

固定上述 main push 为 P03 首个综合验收候选，版本 0.1.0-dev、标签 none、两次运行均 attempt 1。产品保留 [schema 2，Desktop 另有配套归档](14-build-provenance.md#8-p0305a4-独立-desktop-配套归档)。表中链接为 GitHub 原始 ZIP，须有下载权限。完整 SHA-256 和运行标识见 [固定清单](../tools/p03-05/candidate.json)。

| 平台 | 产品 #535 | Desktop #224 |
| --- | --- | --- |
| Windows x64 | [17978579301](https://github.com/valuetodays/lanlink/actions/runs/52117552382/artifacts/17978579301) | [17979846607](https://github.com/valuetodays/lanlink/actions/runs/52117552414/artifacts/17979846607) |
| Ubuntu x64 | [17979148940](https://github.com/valuetodays/lanlink/actions/runs/52117552382/artifacts/17979148940) | [17980040644](https://github.com/valuetodays/lanlink/actions/runs/52117552414/artifacts/17980040644) |

GitHub 返回四包到期日均为 2027-01-26 UTC。已核对两个 workflow 的提交、分支、ID、摘要、各自下载验证和离线构建身份。两平台分别运行四项 Desktop 归档测试，覆盖校验和、缺失、重复、越界和身份混用。独立候选只用于验收，未签名或发布，未做字节级独立重建。配套复验和脱敏报告按 [A5 操作说明](../tools/p03-05/README.md) 执行。P02 #249 固定值不变。

## 7. A5 配套验证与自动化结论

[PR #191](https://github.com/valuetodays/lanlink/pull/191) head `26b1330383a03576c64db788e73976bd9edbd1ec`，产品 [#536](https://github.com/valuetodays/lanlink/actions/runs/52118189911)、Desktop [#225](https://github.com/valuetodays/lanlink/actions/runs/52118189929)。独立 main `1298517a441b35f7972a57791684d4f70f1fd173`，产品 [#537](https://github.com/valuetodays/lanlink/actions/runs/52118934512)、Desktop [#226](https://github.com/valuetodays/lanlink/actions/runs/52118934422)。两轮 Windows 和 Ubuntu 均成功。

本次工具和 CI 的提交为 1298517，复验对象仍是 §6 固定的 c2137ac。两轮均按固定 ID 下载四份原始 ZIP，每端分别核对外层摘要、产品 11 文件和 Desktop 5 文件、内部清单、事件、提交、平台、版本、run 和 attempt。产品 Debug/Release 的 CLI 与 Daemon、Desktop Release 均实际运行构建查询。每端另有 4 项归档和 6 项预检工具单测。原始结果按允许字段整理为[四份脱敏报告](acceptance/p03-05a-preflight.json)。

| 工作流与日志 | 平台 | 各轮本机检查（秒） | 校验及三轮总计（秒） |
| --- | --- | --- | ---: |
| [PR #225](https://github.com/valuetodays/lanlink/actions/runs/52118189929/job/161156629416) | Windows | 0.500 / 0.468 / 0.500 | 1.813 |
| [PR #225](https://github.com/valuetodays/lanlink/actions/runs/52118189929/job/161156629732) | Ubuntu | 0.509 / 0.508 / 0.509 | 1.955 |
| [main #226](https://github.com/valuetodays/lanlink/actions/runs/52118934422/job/161159036497) | Ubuntu | 0.510 / 0.510 / 0.510 | 1.870 |
| [main #226](https://github.com/valuetodays/lanlink/actions/runs/52118934422/job/161159036706) | Windows | 0.454 / 0.437 / 0.438 | 1.610 |

每轮先确认本机服务不存在，只启动自有默认 Daemon，查询 CLI 运行状态、空设备快照、Desktop 运行状态和关闭的发现、无会话的文本状态，验证显式收件被拒，正常停止并确认服务消失。四次执行的 pair 和 disabled_ipc 均为 pass，exit 为 0，network 为 not_run。总计包含本地归档校验和构建信息查询，不含下载。此处共 12 轮本机预检，不计作真实收发样本。

### 7.1 独立 main 常规与专项

| 模块 | Windows 通过（ignored） | Ubuntu 通过（ignored） |
| --- | ---: | ---: |
| CLI | 23 | 23 |
| Core | 187 | 188 |
| Daemon | 70（3） | 79（4） |
| IPC client | 36 | 32 |
| Network | 79（2） | 73（2） |
| Desktop | 129 | 130（5） |

- [产品 Windows](https://github.com/valuetodays/lanlink/actions/runs/52118934512/job/161159036707) 与 [产品 Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52118934512/job/161159037051) 分别验证其他非管理员 SID 和不同 UID 的正式 IPC 拒绝。两端各保留 31 槽位两轮容量回收、512 条最大键事件有序接收。Ubuntu D2a/b 验证真实 UDP 重试、重复、释放、溢出、迟到 ACK 和撤销，E3 恢复原编号文件。Windows 私有正例仍受阻。
- Desktop #226 双平台 A1 均通过。Ubuntu 单独执行托盘、发现、独立文本与两项共享用例。六个网络隔离控制器依次为发现 3.924 秒、独立 Desktop 3.020 秒、独立 CLI 4.023 秒、A2 共用 3.020 秒、A3 强退 4.774 秒、前台 Release 配对 6.329 秒。以上均为控制器耗时。常规 ignored 不计入通过数。
- 保留原有测试预算与安全要求。短轮次证明本次条件下可重复启停、回收和重新占用。未测长时资源增长、真实 LAN 性能、送达率、端到端分位数或独立重建字节一致性。

### 7.2 后续边界

A1～A5 计划内自动化通过。后续集中实机先按[操作说明](../tools/p03-05/README.md)核对原包和账户，再重新枚举网络并确认授权。脚本只做离线校验与本机关闭态预检。保留 §3 全部实机项目和 P02 固定候选。P02、P03 仍开放，Windows 禁止将默认拒绝算作 D2c 正例。
