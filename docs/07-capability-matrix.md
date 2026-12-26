# 07 · 能力与进度看板

2026-12-22 V0.1 路线 P00–P08 更新：网络、通信及桌面能力仍为 planned；工程基线 C19 已 verified。文档存在不表示实验已经通过。

| ID | 能力 / 验证目标 | 证据要求 | 实验 | 状态 |
| --- | --- | --- | --- | --- |
| C00 | 双端网络可达、网卡和路由可解释 | 地址、路由、邻居、抓包 | EXP-00 | in-progress（P02.04 原生枚举/路由、Linux 双链路隔离；跨系统/真实 LAN 未验收） |
| C01 | TCP 建连、传输、正常关闭 | 双端日志、SYN/ACK/FIN 或实际关闭序列 | EXP-01/05 | planned |
| C02 | UDP 数据报与广播 | 单播/广播、边界与范围 | EXP-02/03 | in-progress（P02.03 双平台 loopback；P02.05D3b/P02.06A Linux 隔离实际 UDP，Windows 正向发现与真实 LAN 待 P02.07） |
| C03 | 正确分帧及拒绝坏帧 | 拆分、合并、截断、超长测试 | EXP-04 | planned |
| C04 | 发现 ≤3 s（同网段候选目标） | ≥30 次启动样本、p50/p95、失败率 | EXP-06/09 | planned |
| C05 | 消息确认与去重 | ACK 丢失、重复与超时 | EXP-10 | in-progress（P03.02A/B/C Core 状态机、P03.03 Linux D2a/D2b 原生隔离 ACK/重试/去重/超时及 E3 实际候选进程正常/撤销/SIGKILL journal 恢复已通过 Main #401、Desktop #115；P03.04 typed IPC、GUI 与 CLI 自动化及 Linux 正式前台隔离验证通过 Main #471、Desktop #183；Windows D2c 私有正例 BLOCKED，真实 LAN 未验收；见 docs/26 §42、§64～68） |
| C06 | 10 GB+ 文件支持（候选） | 字节数、SHA-256、吞吐量、内存峰值 | EXP-08/11 | planned |
| C07 | 连接异常可恢复 | RST、超时、断网、重连证据 | EXP-05/07 | planned |
| C08 | 并发可控 | 连接数、延迟、RSS、错误率、背压 | EXP-12 | planned |
| C09 | 安全通信与接收授权 | 未信任拒绝、加密、非法路径/长度测试 | EXP-13 | in-progress（仅明文隔离实验的精确 peer/scope 显式授权、pending 拒绝、撤销及无隐式降级有自动化证据，Main #401/docs/26 §42；不证明身份认证或加密，正式产品安全和 Windows 私有正例未验收） |
| C10 | 飞秋/IP Messenger 基础兼容 | 版本矩阵与抓包，明确不兼容项 | EXP-14 | planned |
| C11 | 桌面高 DPI | 100/125/150/200% 截图、交互验证 | EXP-15 | planned |
| C12 | 冷启动 ≤1 s、空闲 RSS ≤50 MB | 进程树口径、环境、样本、启动定义 | EXP-15 | planned |
| C13 | 安装包 ≤15 MB（不含 WebView） | Release 构建大小、依赖说明 | EXP-15 | planned |

| C14 | 飞秋文字双向 | 目标版本、中文、正常/异常收发 | 待选 | planned |
| C15 | 飞秋图片双向 | 实际图片消息、编码、界面显示 | 待选 | planned |
| C16 | 飞秋文件双向 | 接收确认、进度、完整性 | EXP-08/14 | planned |
| C17 | 自定义皮肤与 UI 可替换性 | 共用核心、皮肤切换、中文输入/DPI、框架资源对比 | EXP-15 | planned |
| C18 | Prometheus 可观测性 | 指标输出、隐私、启停开销、Grafana 对照 | 待选 | planned |

| ID | 能力 / 验证目标 | 证据要求 | 阶段 | 状态 |
| --- | --- | --- | --- | --- |
| C19 | 跨平台工程基线 | Windows/Linux CI、版本、格式/Clippy/测试/构建与产物检查 | P00 | verified（CI + Windows 10/11、Ubuntu 实机） |
| C20 | Daemon 与本机 IPC 生命周期 | 启停、重复启动、权限边界、异常、退出与资源释放 | P01 | verified（P01 本机范围：P01.03/.05B 双平台 CI，P01.06 Windows 11 / Ubuntu 实机 PASS；Win10 deferred；跨机器权限未实测；见 docs/22-phase-01-target-acceptance.md） |
| C21 | CLI 正式接口 | help/version/status、文本及 JSON/JSONL 输出、退出码、事件订阅与超时；发送命令随 F01–F03 开发 | P01–P05 | in-progress（P01.03C1/C2 启动/状态/停止、P01.04A Core 订阅机制、P01.04B1/B2 Linux/Windows 实际 IPC 订阅输送 CI verified；P01.04C 正式 CLI 接收/取消/超时/格式双平台 CI verified（docs/20-event-subscriptions.md）；P01.05B 混合并发及本机权限负例 CI verified；P01.06 Windows 11 / Ubuntu 实机 PASS，Win10 deferred；P03.04C2 文本状态、显式收件、指定完整键发送与终态自动化及 D Linux Release 进程隔离通过，Windows 文本正例及跨机待验收，见 docs/26 §65～68） |
| C22 | Windows ↔ Linux 文本/图片/文件 | 两端版本、双向正常/失败用例、实际内容和完整性证据 | P03–P05 | planned |
| C23 | CLI ↔ GUI 共用常驻服务 | GUI 与 CLI 同时接入、不抢占端口、关闭客户端不停止服务 | P06 | in-progress（Desktop 与 CLI 复用同用户 IPC；PR #93/Main Desktop #12 真实本机状态、快照、订阅重连及独立退出双平台 CI verified；完整混合消息场景及真实 LAN 待验收，docs/25） |
| C24 | 统一文件日志 | 实际日志、等级过滤、滚动/保留上限、异常、隐私、CLI stdout 隔离 | P00.03/P01/P06 | in-progress（CLI 与核心 CI 及 P00 实机 smoke 通过；Daemon 文件日志及隐私 CI verified（docs/21-phase-01-integration-verification.md）；P01.06 Windows 11 / Ubuntu 文件日志与隐私实机 PASS，Win10 deferred；Desktop 只读状态、快照和订阅固定事件日志双平台 CI verified（PR #93/Main Desktop #12，docs/25），完整 GUI 实机及消息阶段待验收） |

P00.01 工具链探测已通过 [CI #1](https://github.com/valuetodays/lanlink/actions/runs/51020517163)（[证据](10-toolchain-baseline.md)），P00.02 workspace 与最小 CLI 已通过 [CI #4](https://github.com/valuetodays/lanlink/actions/runs/51023188420)，尚不代表完整 C21 CLI 接收/发送功能通过；P00.03 文件日志核心与 CLI 已通过 [CI #8](https://github.com/valuetodays/lanlink/actions/runs/51025906507)，[规范与限制](11-engineering-logging.md)；P00.04 测试基础已通过 [CI #13](https://github.com/valuetodays/lanlink/actions/runs/51027690653)，受控失败断言见 [CI #12](https://github.com/valuetodays/lanlink/actions/runs/51027460452)；P00.05 双平台 Release CI 已通过 [CI #18](https://github.com/valuetodays/lanlink/actions/runs/51031526202)，仓库级保护与红灯不可合并已通过 [CI #22](https://github.com/valuetodays/lanlink/actions/runs/51036233807) / PR #8 blocked 状态验证（[门禁规范](13-ci-quality-gate.md)）；P00.06 双平台 Debug/Release 归档、下载 SHA-256 和实际执行已通过 [CI #25](https://github.com/valuetodays/lanlink/actions/runs/51037345851)（[产物规范](14-build-provenance.md)）；P00.07 三目标机实机验收均通过（[实机证据](15-phase-00-acceptance.md)），C19 verified；P01 当前范围已验收（[P01.06](22-phase-01-target-acceptance.md)，Win10 延期），下一步 P02。产品阶段状态见 [路线](01-product-roadmap.md)。

原性能阈值作为初始参考，最终预算结合框架开发便利度与实测结果确定；尚未冻结。

## 更新规则

每个 verified 条目应补充实验报告路径、commit、平台、日期、实际结果及限制。阈值初步采用 p95 发现/冷启动（样本 ≥30）作为评估口径，RSS 记录空闲稳定后的完整进程树及平台统计方式；共享内存可能重复计数。性能基线未测前不得宣称达到。跨平台分别标注，不将 Windows 的结果推广为 Linux/macOS 结果。
