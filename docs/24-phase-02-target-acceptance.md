# 24 · P02.07 真实 LAN 集中验收

状态：P02.06 已通过 main CI #243；P02.07A 工具与 Win11/Ubuntu 本机预检已通过；P02.07B1 Windows 路由修复已通过 main CI #249、当前候选 Win10/Ubuntu 及 Win11/Ubuntu 四方向 smoke 与各30样本阶段性通过（Windows 管理员环境；普通专用账户正式验收延期）；P02.07B2 Windows 宿主独立虚拟双链路隔离阶段性通过（管理员观察、§7.3）；P02.07B 强退及失联恢复、普通账户补验与 P02.07C 飞秋尚未验收。不是正式发行或产品安全验收。

## 1. 固定候选

当前固定 main push [CI #249](https://github.com/valuetodays/lanlink/actions/runs/51605936870)，commit `e1ccdec2707f083abcad0da9c7c93197f1a58e8f`（P02.07B1 Win10 定向广播路由修复）。两平台 artifact 未过期（API 显示 2027-01-23 UTC 到期）；替换此前 #243 实机候选，旧证据见 §3.1/§6。若过期，须正式同时更新 commit/run/两 digest/两 artifact ID。

| 平台 | Artifact | ZIP SHA256 |
| --- | --- | --- |
| Windows x64 | [17777080272](https://github.com/valuetodays/lanlink/actions/runs/51605936870/artifacts/17777080272) | `3d41ab4dbebcec3b00c76cf67c66cad911211e15c5c5de3a8a66c0e104af27e6` |
| Ubuntu x64 | [17776059042](https://github.com/valuetodays/lanlink/actions/runs/51605936870/artifacts/17776059042) | `298b28b0094b02dfca1049dc775f0f0b3ba48d016e79b9e46e35a9a6d8ca9757` |

## 2. 安全与环境前提

先只做本机预检。实际发现必须是维护者明确允许的隔离测试 LAN/私有虚拟交换网络（同一 IPv4 子网，两台机器；不使用办公共享网络、未知 Wi-Fi、VPN、互联网或未授权接口），普通专用账户且同账户没有其它 LanLink 操作。相同机器不能同时启动两个本用户 Daemon；飞秋可能占 UDP/2425，同一台机器只运行当前需要的客户端，不强杀、不修改防火墙/路由/系统账户。测试别名须合成 p02- 前缀且非秘密，旧协议明文且身份未认证。仅明确确认后填 `--authorized-lab --ack-plaintext`，不是自动授权。Windows 命令行可用 `Get-NetIPAddress -AddressFamily IPv4`、Ubuntu `ip -4 addr show` 与 `ip link` 在本地选择 index/IP/prefix；不要把真实完整输出上传。

## 3. A 本机预检

从已合并的 main checkout 运行，Python 3.8+ 标准库，无需 Rust/Cargo/pip。脚本依赖仓库已有 tools/p01-06/verify.py，不单独复制一个文件。下载固定 ZIP（原样保留，不解压），例如命名 artifact.zip 放仓库根。脚本校验可信 ZIP SHA256、严格 11 个文件、十个内层校验、四个 binary identity、commit/run/target；临时解压后仅本机默认关闭 Daemon、users disabled 与正常 stop/absence。不搜索/停止外部实例、不打印 peers、自动清理临时目录。

Windows（PowerShell/CMD 单行）：

```powershell
py -3 tools/p02-07/verify.py artifact.zip --isolated-account > p02-07-preflight-windows.txt
```

Ubuntu：

```bash
python3 tools/p02-07/verify.py artifact.zip --isolated-account > p02-07-preflight-linux.txt 2>&1; echo "exit=$?"; cat p02-07-preflight-linux.txt
```

预计每台数秒至 30 秒，非实测；先仅回传两份预检报告。若已有实例、端口或 digest 不符，保留失败，不重试强行通过。CI 自测只允许 hosted 的已下载产物 `--ci-extracted` 和 preflight（校验当次 manifest），正常用户必须用固定 ZIP。

### 3.1 P02.07A 最终验收（2026-12-24）

[PR #77](https://github.com/valuetodays/lanlink/pull/77) 精确 head `8f55fea072bfe7c73462e7180673b1cead8f3391`，[PR CI #244](https://github.com/valuetodays/lanlink/actions/runs/51586824572) 与 [main CI #245](https://github.com/valuetodays/lanlink/actions/runs/51587448867) 双平台 success。main commit `a825f08e645dc03cbb15a4689d59c5f90907dccd`；Windows job 159444268065、Ubuntu job 159444268347 实际日志工具 3 项单测、下载产物默认 disabled、owned stop/absence PASS。本节历史实机产品候选为 #243，不以工具 CI 产物替代（当前候选见 §1）。

维护者回传完整 stdout，两平台均确认固定 commit/run/target、可信 ZIP 摘要与严格 11 文件、10 内部 SHA256、4 binary identities、manifest、默认 disabled、owned stop/absence PASS。

| 目标机 | Python | 开始 UTC | 结束 UTC | 耗时 / exit |
| --- | --- | --- | --- | --- |
| Windows 11 x64 | 3.12.7 | 12:54:35.587970 | 12:54:37.345377 | 1.766s / 0 |
| Ubuntu x64（kernel 6.8.0-124-generic） | 3.12.3 | 13:01:43.132710 | 13:01:43.598510 | 0.466s / 0 |

以上仅本机预检用时，不是发现性能。双端网络、接口隔离、故障恢复、飞秋均未验证。P02.07A 当前范围通过；P02.07B 先确认隔离网络与各自授权网卡，再执行单次 smoke。保留 Win10 延期。

## 4. B 双端采样（预检通过、授权后执行）

先使用 1 次 smoke，再换角色各做 30 次（独立程序实例、唯一合成名称），A 端 hold，B 端 sample；两端保留 stdout。以下 IP/index 为占位说明，不是可以直接执行的命令，必须按自己明确授权的隔离网卡填写实际值。以下以 Ubuntu hold、Win11 sample 为例，均仓库根，完整文本记录不包含实际 IP、网卡、别名或原始 IPC。

```bash
python3 tools/p02-07/verify.py artifact.zip --role hold --isolated-account --authorized-lab --ack-plaintext --index <LINUX_INDEX> --address <LINUX_IP/PREFIX> --peer-ip <WIN_IP> --name p02-linux --peer-name p02-win --samples 1
```

等 Ubuntu 出现 [READY] hold，再在 Windows 运行（需替换占位）：

```powershell
py -3 tools/p02-07/verify.py artifact.zip --role sample --isolated-account --authorized-lab --ack-plaintext --index <WIN_INDEX> --address <WIN_IP/PREFIX> --peer-ip <LINUX_IP> --name p02-win --peer-name p02-linux --samples 1
```

两个方向单次通过后分别将两端 --samples 改为 30（重新启动 hold；换方向时 Win11 hold、Ubuntu sample，name/peer-name 互换对应）。预计每方向约 1–6 分钟，失败/IPC 超时可能更久；hold 默认最长 900 秒，可显式 --hold-seconds 10..1800。sample 单调时钟从创建自有 Daemon 前至本机 CLI users 首次匹配指定 index、peer IP:2425、合成 name/host 十六进制与 online 状态，10 秒观察预算（单次 users 操作有界，预算后观察不计成功），包括进程启动及查询开销，不是纯 UDP RTT。每次成功/失败都计入分母；成功样本 nearest-rank p50/p95、失败率，零成功输出 null。样本少于 30 不作正式性能验收。hold 独立观察 sample 端唯一后缀 01..30 的 online 与 offline，任一缺失记录失败，不把 stale 当明确退出；hold 的轮询可能漏瞬时变化，因此保留所有失败并定位，不偷偷延长门槛。异常 IPC/启动/撤销错误直接终止报告，不伪装成完整样本集。采样只匹配指定的合成观察键，不是身份认证。双方均显式 stop 自建进程；异常清理仅杀自己创建的进程，可能不发送 EXIT。

## 5. 实机剩余验收（下一步明确操作）

| 项目 | 证据要求 | 状态 |
| --- | --- | --- |
| 选中网卡双向发现 | smoke、双向各 30 样本、hold online/offline、p50/p95/失败率 | Win10/Ubuntu、Win11/Ubuntu 家庭环境管理员阶段性 PASS（120/120），普通账户待补验 |
| 真正排除接口 | 独立授权第二链路上的正刺激与无回包，不能以只看 users 空列表代替 | Windows 双虚拟链路阶段性 PASS（§7.3：正对照、8/8 单播与8/8 广播入站、0 候选协议回包）；Linux 双 NIC 与非管理员产品环境未推广 |
| 强退及失联恢复 | 对自有测试实例强退/断链，按现有 stale 60s/forget 300s、撤销与重启行为核对；不修改物理/生产链路 | 未执行 |
| Win11 / Ubuntu 各自与目标飞秋 | 先记录实际版本、可配置合成身份、真实 UDP 双向发现/退出/失联、原始报文编码差异；飞秋不在同机占用端口 | 未执行 |
| Win10 | 原延期，已补本机及双端阶段性证据（管理员账户） | 普通专用账户正式验收 deferred |

真实 LAN 原始抓包、主机映射、报文、完整路径留在本机；GitHub 仅脱敏结果。飞秋版本和可用拓扑当前未知，B/C 在维护者确认后进一步安排。C00/C02/C04/C10 仍未完全 verified，P02 整体不关闭。正式发布安全门槛不变。


## 6. P02.07B 初次 Win10 smoke 与定向广播路由修复（2026-12-24，待验证）

首次 smoke 使用原固定 #243 候选；家庭 VMware Workstation NAT，三平台同一测试 IPv4 子网（具体网络映射不公开），未来公司环境可能仅 Win11/Ubuntu，地址和 index 均为当次参数。NAT 本身不是隔离授权。普通专用账号、隔离拓扑、明文确认和第二链路要求不变。

维护者 Win10 x64 build 17763 / Python 3.12.7：P01.06 固定 #103 八项脚本 PASS、2.594s、exit=0；P02.07A 固定 #243 四项脚本 PASS、0.328s、exit=0；普通账户前提尚待确认，历史正式验收项不关闭。Ubuntu hold 14:12:01 UTC READY；Win10 sample 14:12:41 UTC 本机预检 PASS 后 `owned daemon exited before READY`，0.282s exit=1，未进入采样。独立排查未见 UDP/2425 占用，选中 IPv4 Preferred、SkipAsSource=false、网卡 Up/Connected；未绑定 Python UDP socket 6 项设置与 6 项读回均成功，无报文发送。

直接使用固定候选 ABI 的只读 IP Helper 探针：GetUnicastIpAddressEntry 与 GetBestRoute2 返回 0；选中地址 DAD=4、skip=0、前缀 /24、有效/首选寿命均正；定向广播匹配选中接口、LUID、首选源，下一跳为 IPv4 零值，路由 /32、两寿命均 u32::MAX、Loopback=1；PowerShell 路由 Protocol=Local。上述证据证明当前 Windows preflight 的无条件 !route.loopback 判据会拒绝此路由，但不能证明这是唯一阻塞点或实际 UDP 出站。微软 [MIB_IPFORWARD_ROW2](https://learn.microsoft.com/en-us/windows/win32/api/netioapi/ns-netioapi-mib_ipforward_row2) 定义 Loopback 为本机网关路由属性、MIB_IPPROTO_LOCAL=2，不据此把任意 local/loopback 视为安全 LAN 路由。

修复仅限 Windows preflight：对 ENTRY/EXIT、固定发现端口、精确所选合法子网定向广播、/32 主机路由、Local 协议允许该标志；原 destination/prefix 匹配、接口 index/LUID、源、本地下一跳、寿命、native 快照/授权及 scoped UDP 全部仍须通过。单播 ANSENTRY、ABSENCE、普通回环/自身地址、其他子网/广播/端口/协议仍拒绝。新增 Windows 合成回归正例和负例；不改变 Linux、默认关闭、CI 矩阵及网络授权。提交中无真实 IP/主机映射。当前本会话无 Rust 工具链，实际编译/测试以精确 PR head 双端 CI、合并后独立 main CI 为准。待通过后同时更新 §1 及工具固定候选两平台摘要/commit/run/ID，重新执行预检和 smoke。新候选验证前不能关闭 P02.07B/C 或 C00/C02/C04/C10，不能继续 30 样本。

### 6.1 CI 与复测候选更新（2026-12-24）

[PR #79](https://github.com/valuetodays/lanlink/pull/79) 精确 head `2e0f854a0d53636307fb69efa34e67b49077432f` [CI #248](https://github.com/valuetodays/lanlink/actions/runs/51603908945) 两端 success；squash main `e1ccdec2707f083abcad0da9c7c93197f1a58e8f` [CI #249](https://github.com/valuetodays/lanlink/actions/runs/51605936870) 两端 success。核对 Windows job 159505922825 实际日志，新增两项 route 正/负例均 ok；Windows 与 Ubuntu job 159505922288 归档校验、4096 快照、31 槽位、默认 disabled preflight 和 owned stop/absence PASS。仅证明自动化回归通过，真实 Win10 网络启动尚未复测。

本次工具/文档 PR 同步 §1 两个 artifact ID、两 ZIP SHA256、commit/run。工具现有三个纯单元测试在本会话实际通过（不发送报文）。待本 PR 双端 CI 通过后合并，再确认独立 main CI；维护者在授权环境内重新下载 #249 两份 ZIP，按 §3 执行本机预检，然后先 Win10 ↔ Ubuntu smoke（若 Win10 不可用，先 Win11 ↔ Ubuntu，保留 Win10 复测遗留）。不混用 #243/#249 ZIP，不根据旧环境 IP 硬编码，不把原先 preflight PASS 当作新候选验证。仅 smoke 双端 PASS 且换角色通过后进入正式样本；账号前提与隔离门槛不变。

### 6.2 固定候选实机复测与阶段性双向30样本（2026-12-24 UTC）

[PR #80](https://github.com/valuetodays/lanlink/pull/80) 精确 head `7703252eeff587cbc9573813c9fae6e6e126a1c6` [CI #250](https://github.com/valuetodays/lanlink/actions/runs/51607025149) 双端 success；squash main `34edc2ffb8ec0b146a615d703f4aa04b7e327f6b` [CI #251](https://github.com/valuetodays/lanlink/actions/runs/51608218811) success。固定实机产物仍为 §1 #249，不使用工具 PR/main 自测产物替代。

维护者明确当前 Win10 无普通用户，阶段性测试先使用管理员账号；保留普通专用账号正式验收遗留，非权限负例证明，不改变最终门槛。环境为家庭 VMware Workstation NAT、Win10 x64 build 17763 与 Ubuntu kernel 6.8.0-124-generic，同一当次授权子网，未提交实际网络映射。三端固定 #249 本机预检通过：Win11 Python 3.12.7 2.109s、Win10 Python 3.12.7 0.297s、Ubuntu Python 3.12.3 0.416s，全部 exit=0。两组 smoke：Win10 sample 281.0ms 与 Ubuntu hold online/offline 1/1；Ubuntu sample 117.8ms 与 Win10 hold online/offline 1/1，四份 exit=0。原 Win10 READY 前失败在修复后未复现。见 [首组](https://github.com/valuetodays/lanlink/pull/80#issuecomment-8037231771)、[反向](https://github.com/valuetodays/lanlink/pull/80#issuecomment-8037272308) 实测记录。

随后双方按 §4 使用同一固定候选、每次明确选中网卡、合成名称、独立启动与 owned stop，交换 Hold/Sample 角色各30次。四份报告的 ZIP、10 内校验、4 binary identity、默认 disabled 预检均 PASS，60 个原始样本全部 observed=true，双方分别看到30个唯一编号上线和离线。重复粘贴的 Win10 hold 原文仅按同一轮计算。

| Sample / Hold | Sample UTC 开始–结束（耗时 / exit） | Hold UTC 开始–结束（耗时 / exit） | observed / online / offline |
| --- | --- | --- | --- |
| Win10 / Ubuntu | 15:09:13.777903–15:09:55.571759（41.796s / 0） | 15:09:05.850881–15:09:56.839806（50.989s / 0） | 30/30、30/30、30/30 |
| Ubuntu / Win10 | 15:11:34.144992–15:12:14.445222（40.300s / 0） | 15:11:25.242888–15:12:13.201114（47.969s / 0） | 30/30、30/30、30/30 |

| Sample | 成功 / 失败 | 失败率 | min ms | mean ms | p50 ms | p95 ms | max ms |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Win10 | 30/0 | 0% | 62.0 | 154.7 | 79.0 | 297.0 | 297.0 |
| Ubuntu | 30/0 | 0% | 108.1 | 112.9 | 111.9 | 119.2 | 122.8 |

按编号原始耗时（ms），仅脱敏数值，复算 mean 与 nearest-rank p50/p95 与脚本报告一致（mean 为额外计算）：

- Win10：94, 93, 281, 282, 79, 78, 282, 78, 78, 94, 281, 281, 78, 78, 297, 78, 78, 78, 79, 297, 281, 62, 78, 281, 78, 78, 281, 78, 78, 281。
- Ubuntu：111.4, 110.3, 110.8, 112.6, 113.9, 112.7, 111.9, 114.6, 109.6, 111.4, 112, 109.5, 117.7, 112.2, 109.8, 122.8, 118.8, 119.2, 110.1, 114.4, 109.5, 116.8, 111.2, 108.1, 109.1, 116.9, 111.1, 115.9, 113, 108.9。

本次 60/60 发现、60/60 上线与 60/60 离线，P95 双向低于候选 3s；包括启动/IPC 查询，不是纯网络 RTT。短时重复启停不能外推长期稳定、普通账号、接口隔离、断链/强退、目标飞秋或其他物理网络。当前不宣布 P02 完成，不将 C00/C02/C04/C10 标 verified。下一步 Win11↔Ubuntu 在当次明确授权网络双向 smoke/采样；普通账号补验、独立排除链路、失联恢复、目标飞秋仍保留。阶段性 Win10 管理员测试不需要重新执行同一组，仅在满足普通账号条件时补验。保留未验证项。

### 6.3 Win11/Ubuntu 阶段性双向30样本与汇总（2026-12-24 UTC）

[PR #81](https://github.com/valuetodays/lanlink/pull/81) 精确 head `fbd2f3692e7936210d04f1923508112a1b22e449` [CI #252](https://github.com/valuetodays/lanlink/actions/runs/51612462871) 两端 success；squash main `f34d9783e8e95a754101c2396eede08455058fc7` [CI #253](https://github.com/valuetodays/lanlink/actions/runs/51613122021) success。仍使用 §1 #249 两平台固定产物。Win11 家庭宿主机多网卡，选中 VMware NAT 虚拟接口，与 Ubuntu guest 同一当次授权子网；排除接口实际刺激尚未实施。终端显示管理员账户，仅阶段性实机证据，普通专用账户最终补验不变。

两方向 smoke（见 [维护者输出记录](https://github.com/valuetodays/lanlink/pull/81#issuecomment-8037602116)）：Win11 sample 266.0ms、Ubuntu hold online/offline 1/1；Ubuntu sample 115.4ms、Win11 hold online/offline 1/1，四份 exit=0。随后交换角色各30样本，四份校验及本机预检均 PASS，以下按原报告 UTC 记录：

| Sample / Hold | Sample UTC 开始–结束（耗时 / exit） | Hold UTC 开始–结束（耗时 / exit） | observed / online / offline |
| --- | --- | --- | --- |
| Win11 / Ubuntu | 15:19:24.203210–15:20:08.412979（44.218s / 0） | 15:19:11.380584–15:20:09.637610（58.257s / 0） | 30/30、30/30、30/30 |
| Ubuntu / Win11 | 15:20:28.180012–15:21:08.415281（40.235s / 0） | 15:20:20.091217–15:21:07.155210（47.063s / 0） | 30/30、30/30、30/30 |

| Sample | 成功 / 失败 | 失败率 | min ms | mean ms | p50 ms | p95 ms | max ms |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Win11 | 30/0 | 0% | 78.0 | 168.2 | 110.0 | 328.0 | 328.0 |
| Ubuntu（对 Win11） | 30/0 | 0% | 107.6 | 112.2 | 110.9 | 119.2 | 120.4 |

按编号原始耗时（ms），仅脱敏数值，复算 nearest-rank p50/p95 与脚本一致，mean 为额外计算：

- Win11：78, 78, 110, 281, 281, 282, 110, 125, 93, 93, 297, 328, 94, 94, 93, 94, 94, 297, 281, 125, 328, 125, 109, 94, 125, 328, 93, 78, 141, 297。
- Ubuntu：114.3, 109.3, 116.2, 109.5, 113.5, 111, 117.8, 107.6, 118.1, 108.8, 114.4, 116.1, 119.2, 107.8, 120.4, 108, 110.3, 115.3, 108.5, 113.6, 113.8, 109.5, 108.6, 107.9, 110.3, 109, 112.6, 110.9, 115.7, 108.9。

合计 §6.2/§6.3 四组 120/120 observed、120/120 online、120/120 offline，八份30样本报告 exit=0；四方向分别统计 p95 均 <3s，所有发现样本最大 328ms。仅说明本次家庭虚拟网络同网段阶段性性能目标满足，30次样本的失败率不是普遍可靠性保证，指标包括进程启动/IPC 查询，不是纯 RTT。Windows 样本有波动，Ubuntu 样本较集中，不将系统差异直接归因于网络栈或调度机制。暂不重复正常采样或做发现延迟专项优化。下一步独立第二链路真实排除接口正/负刺激（先确认私有授权拓扑和测试工具），失联/强退/恢复，普通账户补验与飞秋兼容仍未执行；不声明物理 LAN、Win10/11 相互发现或完整 P02/C00/C02/C04/C10 verified。原网络默认关闭、安全门槛与固定候选不变。


## 7. P02.07B2 Windows 双链路隔离验收工具（待实机）

上一轮 [PR #82](https://github.com/valuetodays/lanlink/pull/82) 精确 head `998c5d03065e84522a6088bb1036e33b9bbb703f` [CI #254](https://github.com/valuetodays/lanlink/actions/runs/51614133252) Windows 与 Ubuntu 必需 jobs 均 success，squash main `8e1e146f208b261dced6d6cb7e1018605bd738ba`。继续使用 §1 固定 #249 ZIP。维护者确认家庭 VMware Workstation 的独立 VMnet1 无其他设备，可临时将 Win10 从 NAT VMnet8 切入 VMnet1。宿主 Win11 有 VMnet8/VMnet1 两个独立私有 IPv4 接口，Ubuntu 保持原 NAT；实际地址、前缀、index 以当次本地查询为准，不提交映射。确认两虚拟链路仅授权测试设备、无桥接/转发至其他链路（尤其 WLAN/VPN）；不改防火墙、路由或系统账户。管理员阶段性测试，不替代普通账户产品验收。

新工具 `tools/p02-07/verify_isolation.py` 仅 Windows x64，Python 标准库，使用已验证的 ZIP 和 P02/P01 本机校验、owned stop/absence。发包角色只用合成 ENTRY，固定端口 2425，8 轮每轮单播与定向广播各一次，TTL=1；RFC1918 规范主机/前缀、当前 Preferred index、本地直连路由及 Windows scoped socket 设置与读回均为前置门槛。普通 CI 不允许真实角色。宿主通过 [Winsock SIO_RCVALL](https://learn.microsoft.com/en-us/windows/win32/winsock/winsock-ioctls) RCVALL_IPLEVEL (3) 在明确的授权接口上观察 IPv4，要求管理员权限，不启用 NIC 混杂模式，观察 socket finally 关闭；仅内存解析合成标记及计数，不保存/输出原始包、IP、路径、身份。观察失效（未实际看到单播和广播刺激）不是通过。脚本无主动更改 Windows 网络设置，不启动未知实例，不杀其他进程。

### 7.1 两轮实验（先 control PASS 再 isolated）

参数均为占位，由维护者填写实际值。所有命令从仓库根运行；Windows 用管理员 Git Bash 执行，先停止本次以外的 LanLink/飞秋操作，脚本拒绝已有实例/端口冲突。两端日志需保留；每次 host 窗口从 READY 起 60 秒，probe 预计 10–30 秒，看到 READY 后立即执行对应 probe；宿主等待完整窗口至 stop，原始异常不得忽略。若网络迁移使 GitHub 不可访问，先把已通过 CI 的工具 checkout 与固定 ZIP 准备好，再切换 Win10 网卡。

第一轮正对照：Win11 选中 VMnet1，Win10 在 VMnet1：

```bash
py -3 tools/p02-07/verify_isolation.py p02-b1-windows.zip --role host-control --isolated-account --authorized-lab --ack-plaintext --index <HOST_VMNET1_INDEX> --address <HOST_VMNET1_IP/PREFIX> --peer-ip <WIN10_VMNET1_IP>
py -3 tools/p02-07/verify_isolation.py p02-b1-windows.zip --role probe-control --isolated-account --authorized-lab --ack-plaintext --index <WIN10_INDEX> --address <WIN10_VMNET1_IP/PREFIX> --peer-ip <HOST_VMNET1_IP>
```

分别执行，host READY 后运行 probe。宿主必须观察两类实际入站 ENTRY、ANSENTRY 出站与匹配的 online 快照；Win10 必须实际收到 ANSENTRY。两份 exit=0 才进入下一轮。

第二轮隔离：Ubuntu 先在 VMnet8 启动 hold，等待 READY；Win11 改为仅选中 VMnet8，同时观察被排除的 VMnet1；Win10 仍在 VMnet1，收到宿主 READY 后执行 probe-isolated：

```bash
python3 tools/p02-07/verify.py p02-b1-linux.zip --role hold --isolated-account --authorized-lab --ack-plaintext --index <LINUX_INDEX> --address <LINUX_IP/PREFIX> --peer-ip <HOST_VMNET8_IP> --name p02-iso-linux --peer-name p02-iso-host --samples 1 --hold-seconds 180
py -3 tools/p02-07/verify_isolation.py p02-b1-windows.zip --role host-isolated --isolated-account --authorized-lab --ack-plaintext --index <HOST_VMNET8_INDEX> --address <HOST_VMNET8_IP/PREFIX> --peer-ip <LINUX_IP> --excluded-index <HOST_VMNET1_INDEX> --excluded-address <HOST_VMNET1_IP/PREFIX> --excluded-peer <WIN10_VMNET1_IP>
py -3 tools/p02-07/verify_isolation.py p02-b1-windows.zip --role probe-isolated --isolated-account --authorized-lab --ack-plaintext --index <WIN10_INDEX> --address <WIN10_VMNET1_IP/PREFIX> --peer-ip <HOST_VMNET1_IP>
```

全部三份 exit=0：宿主实际观察 VMnet1 的单播和广播 ENTRY，两者均出现后仍实际观察 VMnet8 Ubuntu online，整个窗口无排除 peer、无候选合成身份 UDP 出站（包括 stop），Win10 无候选回包，Ubuntu hold online/offline 各一次。若仅空列表、无真实 ingress、只看到 probe sent 或只有正对照，均不得通过。当前测试限定 Windows 宿主两虚拟链路的实际观察，不推广到所有系统、所有网络或所有协议数据，不代替 Linux 双 NIC 或普通账号实际验收。失败先回传脱敏日志，不修改网络策略尝试通过。结束后恢复 Win10 NAT 并确认网络状态。

纯单元测试增加 private scope/不同网段、构造 IPv4 UDP marker/截断、缺刺激或漏回包时拒绝、正对照要求真实回包等谓词；不伪造实机原始抓包。实际网络结果及此 PR/main CI 证据待后续补记。


### 7.2 首次实机正对照通过、隔离探针提前退出（2026-12-24 UTC）

[PR #83](https://github.com/valuetodays/lanlink/pull/83) 精确 head `cb251d65dbbb0ab6dbb9a8b58c54d153c29b4b87` [PR CI #256](https://github.com/valuetodays/lanlink/actions/runs/51615738666) 与 squash main `b7d7a3d9ed2062400ffa9096f4a667c588a2e619` [main CI #257](https://github.com/valuetodays/lanlink/actions/runs/51616767282) 实际 Windows、Ubuntu jobs 及 P02.07A unit/preflight 均 success。维护者三台均 checkout `b7d7a3d`；仍使用产品固定 #249 ZIP，所有报告可信 ZIP、内部摘要、身份、本机默认 disabled、owned stop/absence 预检 PASS。

| 实机角色 | UTC 开始–结束 | 耗时 / exit | 观测 |
| --- | --- | --- | --- |
| Win11 host-control | 15:46:07.431269–15:47:11.822841 | 64.391s / 0 | 单播8、广播8、候选包14、ANSENTRY6；online snapshot PASS |
| Win10 probe-control | 15:46:22.026361–15:46:33.761494 | 11.734s / 0 | sent16、candidate_received6、candidate_answers6 |
| Ubuntu hold | 15:50:48.147619–15:51:57.914943 | 69.767s / 0 | online1、offline1、expected1 |
| Win11 host-isolated | 15:50:52.218574–15:51:57.438590 | 65.219s / 0 | 单播1、广播1、候选包0、ANSENTRY0；selected online、excluded absent（含 stop）PASS |
| Win10 probe-isolated | 15:50:59.152993–15:51:00.699075 | 1.546s / 1 | `ConnectionResetError (details omitted)`；未完成16次刺激 |

正向对照通过。第二轮宿主与 Ubuntu 通过、排除链路已实际观察到两类刺激且没有候选协议回包，但 Win10 探针提前退出，**整轮未通过**。不是设备表或产品功能失败已被证实，也不据此宣布隔离验收结束。微软 [recvfrom 文档](https://learn.microsoft.com/windows/win32/api/winsock/nf-winsock-recvfrom) 指出 UDP 上 WSAECONNRESET 可反映此前发送的 ICMP Port Unreachable；现有报告缺具体错误码及发生操作，属于待实机确认的推断，不宣称已经观察到 ICMP 或构成产品回包泄漏。

仅修验收工具：负向探针的 recvfrom 捕获 ConnectionResetError 且 Windows winerror 精确为 10054 时记录计数、继续既定有界接收窗口；不计为 UDP 数据或成功样本。正对照、未知错误码、无 winerror、sendto 错误及其他异常仍失败；不关闭系统 ICMP 或改产品、防火墙、路由、网络授权、16 次发送及实际入站/零回包/快照/owned stop 门槛。脱敏异常报告加入数值 winerror。新增纯单测覆盖该错误后实际 datagram 仍被交给原有检查、正对照与其他错误仍抛出。本地 Python 3.12 六项原测试加一项新增测试与 py_compile PASS，未在本地执行 Windows API/真实 LAN。待本 PR 及独立 main CI 通过后，同一固定产物与同一授权拓扑重新执行第二轮三端测试；不重复已通过的正对照（若拓扑/候选变化，则须重新正对照）。若仍失败保留错误码与原始报告，不继续降低门槛。普通账号、物理 LAN、其他平台双链路、故障恢复和飞秋兼容仍未完成。


### 7.3 修正探针后的独立双链路实机验收（2026-12-24 UTC；北京时间 2026-12-25）

[PR #84](https://github.com/valuetodays/lanlink/pull/84) 精确 head `f33a7dff046fb693f3d4d7d4d7b35c4b20d0e37e`，[PR CI #258](https://github.com/valuetodays/lanlink/actions/runs/51619220275) 与 squash main `028cfdc0c387bedeb56a5d605006900ffe2734e6` [main CI #259](https://github.com/valuetodays/lanlink/actions/runs/51619914695) 实际 Windows、Ubuntu jobs 及 P02.07A unit/preflight 均 success。产品固定 #249 两平台 ZIP 不变。Win10 在 Host-only 网络无法直接更新，维护者手工由 Win11 同步单一修改后的 `tools/p02-07/verify_isolation.py`；两端 `sha256sum` 输出均为 `f88c381d70021bc43824645f358473960b9fb8e15119123d925f12dd44f648b8`。此为维护者两端工作树文件摘要一致性记录，不将 Win10 工作树冒充完整新 main checkout；其他依赖来自此前已验收的 `b7d7a3d`（本 PR 不改这些依赖）。同一候选、同一私有 VMware 双链路，沿用 §7.2 已通过正对照，无需重复。三端重新执行 §7.1 隔离角色，原始报告时间 UTC，隐去实际私网映射。

| 实机角色 | UTC 开始–结束 | 耗时 / exit | 观测 |
| --- | --- | --- | --- |
| Ubuntu hold | 16:04:44.604917–16:05:54.718977 | 70.114s / 0 | online1、offline1、expected1 |
| Win11 host-isolated | 16:04:49.144790–16:05:54.366334 | 65.218s / 0 | 单播8、广播8、候选包0、ANSENTRY0；selected online、excluded absent（含 stop）PASS |
| Win10 probe-isolated | 16:04:55.377195–16:05:07.437824 | 12.062s / 0 | sent16、candidate_received0、candidate_answers0、icmp_port_unreachable_indications8 |

所有三端报告固定候选 ZIP、严格文件集、内部校验、四 binary identities、默认 disabled、owned stop/absence 预检均 PASS。Win10 负向探针实测收到 WSAECONNRESET=10054 提示8次并完成全部原定轮次；这是 Winsock 接收返回的端口不可达指示计数，不是独立 ICMP 原始抓包、不是 LANLINK UDP 回包、也不将这些提示归算成功样本。独立宿主观察确认所有16次合成刺激（8单播+8广播）实际入站，同时选中接口 Ubuntu 正向 online、未选中端设备从未进入快照，观测窗口直到 stop 未出现候选协议出站；Win10 独立接收零候选协议包，Ubuntu 看到明确 online/offline。§7.2 首次失败保留，修正后整组 exit=0，满足 §7.1 实机阶段性断言。无产品 binary 变更、无降低门槛。

结论：P02.07B2 **Windows 宿主授权双虚拟链路阶段性 PASS**；不是全网卡/所有协议/物理 LAN/安全发布证明，也不替代普通专用账户产品运行或 Linux 实机双 NIC 测试。允许维护者将 Win10 恢复原 NAT 配置（恢复结果待维护者确认）；下次实际地址与 index 重新查询，不保留映射。若 Win10 手工同步文件造成 Git 工作树修改，先备份并确认无用户改动，再只处理该验收脚本，禁止全局 reset/clean。下一阶段为固定候选故障注入：仅自有进程强退、stale/forget/重启等有界恢复观察（先设计工具及 CI，未经单独确认不改真实链路）；普通账户及 P02.07C 飞秋兼容仍未完成。不重复本轮网络测试。P02 整体不关闭，能力矩阵原完整 verified 门槛不变。


## 8. P02.07B3 自有 Daemon 强退、沉默失联与恢复（验收工具，待实机）

[PR #85](https://github.com/valuetodays/lanlink/pull/85) 精确 head `3fc6570da32af9dfb7b496438709474343d8fffa` [CI #260](https://github.com/valuetodays/lanlink/actions/runs/51621365611) Windows/Ubuntu jobs success，squash main `af2bf93d1091c637bc9a3f6bf0ecd1b678826998` [main CI #261](https://github.com/valuetodays/lanlink/actions/runs/51622735881) 双端 success。Win10 维护者已恢复 NAT 并正式 fast-forward 更新到 `028cfdc`（先 stash 单文件保留备份）；本阶段不依赖 Win10 可用性，初轮建议 Win11+Ubuntu 已授权同一虚拟私网、实际 IP/index 重新确认。固定 §1 #249 ZIP 仍不变。普通账户正式验收仍延期。

### 8.1 范围与判据

按 docs/23 §2/发现核心 PeerTable 实际代码，默认 stale=60s 与 forget=300s 均从最后接受的非退出观察起算；沉默非明确 EXIT，不能变成 Offline。Stale 可由新 ENTRY 恢复（含保守的低号重启策略）；完全遗忘后重新发现；正常 stop 向对端发送 EXIT 不保证送达，必须实际观察 Offline，不以成功 stop 代替。

本轮新增 `tools/p02-07/verify_recovery.py`，复用既有固定 ZIP 校验、默认关闭预检、CLI users 完整快照与合成身份 exact key。Windows/Linux x64、Python 标准库；显式隔离账号与私有 LAN 明文授权、RFC1918 同子网、显式 index/IP、Linux 非 root，普通 CI 拒绝任何实际角色。仅以 Popen handle 对本工具启动并 READY、已在对端观察的自身 Daemon 调用 kill，确认非零退出及本机 absent；不向未知实例发送 stop 或 kill，不发正常 EXIT 触发强退，不修改系统网卡/路由/防火墙。失败保留原始阶段结果，不自动重复或缩短阈值。

| 角色 / 阶段 | 动作 | observer 必须观察 |
| --- | --- | --- |
| Subject 起机 1 | 双端正向发现后保留 online 至少3s，再强退 | Online |
| 第一次沉默 | 从确认 kill 后等待80s，不起机 | Stale（非 Offline） |
| Subject 起机 2 | 相同合成观察键，确认双端仍可发现，至少3s，再强退 | Online（新 observation） |
| 第二次沉默 | 从确认 kill 后等待320s，不起机 | Stale，然后记录消失（Forgotten 语义） |
| Subject 起机 3 | 相同合成观察键重新出现，确认 observer online，至少3s | Online（新 observation） |
| 正常结束 | owned stop、退出0、本机 absent | Offline（接受 EXIT 后的新 observation） |

Observer 使用单调时钟、约0.4s 查询节奏，以完整快照中最近接受报文的 observed_secs/nanos 变化为参考；记录本地首次看到该时间戳至 Stale/Absent 的间隔（不是跨主机时钟对时、也不是内部精确事件时间）。要求相邻采样间隔不超过3秒；候选外部观察窗口 Stale 57..70s、Forgotten 297..310s，允许轮询与 IPC 延迟，不更改产品60/300秒参数。要求初始目标 absent、严格七步转换、每次重现/最终 Offline 有更晚观察时间戳、Stale 不得改变观察时间戳。沉默中出现 Offline、早/晚状态、未知顺序、采样间断、发现停用/撤销或本机进程异常均失败，不能用只有最后状态补齐遗漏。快照证明被采样的状态，不是无间断抓包，也不证明所有事件通知。observer READY 后限时600s，subject 两段静默总400s，加上启动、预检、查询与正常 stop，预计每方向7–9分钟（未实测）。首轮交换角色前先验收一方向，再决定是否补反向，不要求 Win10 在线。若需要模拟物理断链、网卡撤销/恢复，必须另外明确授权与实施方案，不能以本次进程强退替代；本机 POSIX/Windows IPC 恢复已有 P01 证据，此处只验证由实际产品强退带来的远端发现状态恢复。

### 8.2 操作（CI 合并且 main CI 成功后才执行）

分别从仓库根使用固定产物。以下参数是占位，按当次网络查询替换：首先在 Ubuntu 执行 observer，看到 READY 后在 Win11 执行 subject；无需临时更换 VMnet 或禁用任何适配器。

```bash
python3 tools/p02-07/verify_recovery.py p02-b1-linux.zip --role observer --isolated-account --authorized-lab --ack-plaintext --index <LINUX_INDEX> --address <LINUX_IP/PREFIX> --peer-ip <WIN11_IP> 2>&1 | tee p02-recovery-linux-observer.txt
py -3 tools/p02-07/verify_recovery.py p02-b1-windows.zip --role subject --isolated-account --authorized-lab --ack-plaintext --index <WIN11_INDEX> --address <WIN11_IP/PREFIX> --peer-ip <LINUX_IP> 2>&1 | tee p02-recovery-win11-subject.txt
```

两端须分别返回 exit=0、observer 七步及两次 stale/一次 absent timing、subject 两次 owned forced exit、两次成功 restart、最终 graceful stop/absence。日志保留 UTC START/END 与 elapsed，输出只含固定身份的状态/时间/结果，不输出真实地址、报文或路径。仅回传脱敏报告。其他系统状态、真实断链撤销、普通账户与飞秋仍未执行。

本地 Python 3.12 运行 `python3 -m unittest discover -s tools/p02-07 -v` 13 项纯测试全部 PASS（原7项+新增6项），新脚本 py_compile PASS。新增七步状态/刷新重置计时、早晚/跳步拒绝、轮询间断、时间戳回拨、错误恢复戳、模拟 owned handle kill/无 stop/等待及 absence 检查。不执行真实 LAN、未本地运行固定 Windows/Linux 二进制，实际双端 CI 及独立 main CI 仍必需。P02 整体不关闭。
