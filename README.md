# LanLink

A lightweight, decentralized LAN messenger and file transfer application built with Rust.

一个轻量、去中心化、无需中心服务器的局域网即时通信与文件传输工具。同时也是 Rust 网络编程、计算机网络与可观测性的实践工程。

> 当前状态：总体路线 V0.1 已确定；P00 工程基础建设已验收（Windows 10/11、Ubuntu Server x64）；P01.01 原生 IPC 选型与探针已通过；P01.02A 前台 Daemon 骨架已通过双平台 CI，P01.02B1 Linux 原生端点及真实进程验证通过 CI；B2 Windows 原生连接及实际进程验证通过 CI；B3 有界生命周期控制服务已通过双平台 CI，P01.03A 共享正式协议已通过双平台 CI，P01.03B1/B2 Linux/Windows 正式 IPC 客户端已通过双平台 CI，P01.03C1 CLI status/stop 已通过双平台 CI，P01.03C2 CLI start 已通过双平台 CI，P01.04A 事件 codec/有界订阅核心已通过双平台 CI，P01.04B1/B2 Linux/Windows 实际订阅输送已通过双平台 CI，P01.04C 正式订阅客户端与 CLI 已通过双平台 CI，P01.05A 双 binary 归档已通过双平台 CI，P01.05B 混合并发、权限负例、异常恢复及日志隐私已通过双平台 CI，P01.06 Windows 11 与 Ubuntu 24.04 实机通过（Windows 10 实机延期，仍为支持目标）；P01 当前范围验收完成，P02.01 基础协议研究与 Core envelope 已通过双平台 CI，P02.02 有界设备表与单调时钟模型已通过双平台 CI，P02.03 IPv4 UDP transport 与 loopback 实际 Socket 测试已通过双平台 CI，P02.04A 显式授权与调度纯逻辑、P02.04B1 原生 IPv4 快照已通过双平台 CI；P02.04B2a/b 原生 loopback metadata 收发、B2c1 原生授权生命周期已通过双平台 CI；B2c2a Linux 原生地址状态/路由已通过双平台 CI（Windows 回归），B2c2b Windows 原生地址状态/路由已通过双平台 CI，B2c3a 出站预检已通过双平台 CI，B2c3b Linux scoped UDP 已通过双平台 CI，B2c3c Windows scoped UDP 已通过双平台 CI，B2c3d1 单接口调度会话已通过双平台 CI，B2c3d2a Linux 虚拟链路隔离已通过双平台 CI（Windows 回归），d2b1 Windows 私有实验 fixture 已通过双平台 CI，Hyper-V 三 Ubuntu Guest 双 NIC 拓扑及 scoped UDP 已通过三轮独立实验，Windows 11-class 空白硬件资格已通过 PR #58/main CI #201；维护者确认暂缓 hosted Windows Guest 实际启动，跨 OS UDP 隔离留待 P02.07 实机；P02.05A disabled 只读 users 查询已通过双平台 CI，P02.05B1 不可变设备快照已通过双平台 CI，P02.05B2a 分页 wire codec 已通过双平台 CI，P02.05B2b1 查询客户端已通过双平台 CI，P02.05B2b2a 单所有者发送状态机已通过双平台 CI，P02.05B2b2b 原生 IPC 快照进程验证已通过双平台 CI，P02.05C1 设备增量事件 codec/分发已通过双平台 CI，P02.05C2 正式 IPC 客户端与 CLI 事件展示已通过双平台 CI，P02.05C3a 同一 owner 与原生 peer event 通路已通过双平台 CI，P02.05C3b 原生慢读隔离与容量回收已通过双平台 CI，P02.05D1 权威设备表只读借用与失效隔离已通过双平台 CI，P02.05D2 单一发现会话生命周期已通过双平台 CI，P02.05D3a 前台显式授权配置已通过双平台 CI，P02.05D3b Linux 实际 UDP 隔离已通过双平台 CI（Windows 回归），P02.06A 下载 Release 综合回归已通过双平台 CI，P02.06B 多进程 loopback 综合回归已通过双平台 CI，P02.07A 实机工具及 Win11/Ubuntu 本机预检完成，P02.07B1 家庭虚拟网络四方向120/120发现、B2 Windows 双链路隔离阶段性通过（管理员环境），B3 强退/失联、普通账户、真实断链及目标飞秋待验收（固定产品 CI #249，网络默认关闭，不关闭 P02）。Desktop 01B4 只读设备搜索筛选排序已通过双平台 CI，01B5 详情弹框已通过双平台 CI，01B6 右键菜单已通过双平台 CI，01B7 会话窗口已通过双平台 CI，02A 基础状态弹框已通过双平台 CI，02B 退出确认已通过双平台 CI，02C Toast 已通过 PR #102、main 产品 CI #304 和 Desktop CI #31（Windows/Ubuntu 各 46 项 Desktop 测试通过）；P03.01A/B 文本/ACK codec、P03.02A 有界接收去重与 ACK 决策、P03.02B 应用 ID、发送状态与 ACK 匹配、P03.02C 超时/有限重试/异常恢复已通过双平台 CI（[docs/26 §12](docs/26-phase-03-implementation-plan.md)）；P03.03 已实施自动化范围及 E3 交接完成（[docs/26 §42](docs/26-phase-03-implementation-plan.md)，Main 产品 CI #401/Desktop CI #115）：Linux 授权隔离实际 UDP、候选进程正常停止/撤销/SIGKILL 跨进程持久编号恢复通过；Windows 自动化和 D2c 拒绝通过、私有网络正例仍 BLOCKED。P03.04A/B 已通过对应自动化门禁（[docs/26 §59](docs/26-phase-03-implementation-plan.md)）。桌面端可检查 Daemon 文本状态，双击设备可编辑临时草稿。切换设备可保留各自的草稿，关闭聊天窗口只清除当前草稿。普通启动仍关闭文本。仅当 Daemon 已有独立准备的候选或活跃会话时，桌面端可显式订阅全部授权设备的明文文本，按设备查看当前订阅的收发记录。停止订阅或失联会清空记录。桌面端支持发送、Enter、Shift+Enter 和输入法合成事件。CLI 接入见下文。实际输入法、性能目标及完整实机验收仍待验证。

## 三个目标

- **Product**：现代化局域网通信工具，支持 Windows 10/11、Ubuntu 等 Linux（首批 x64），macOS 后续验证；兼容目标飞秋版本，GUI 为主要产品入口，CLI 为调试、自动化及无桌面环境的正式辅助入口；文字、图片、文件双向收发、自定义皮肤与高 DPI。
- **Engineering**：跨平台 Rust、Core / Daemon / CLI / Desktop 分层、统一滚动文件日志、自动化测试与 CI；产品开发优先，按需研究 Socket、协议及桌面技术。
- **Research**：通过 tcpdump / Wireshark、可控故障与可重复实验理解真实网络行为。

核心原则：以产品交付为主线，技术研究按需推进，产品研发与技术知识沉淀并行，由实际功能引出网络问题，以实验和证据验证结论；不要求先学完整套网络课程。开发便利度优先，性能可测量，UI 与 Rust 核心解耦。

## Linux 显式前台文本会话

仅供获授权的隔离网络。明文、无身份认证。Windows 仍拒绝启动文本会话，等待 D2c 私有网络正例。普通启动、后台和 --discover 不启用文本。

启动前重新核对网卡和地址，只使用无旧编号历史的专用身份。离线执行 `lanlink-daemon --check-packet-state` 验证现有编号。只有确认全新编号空间时，才可首次显式执行 `lanlink-daemon --initialize-packet-state --confirm-new-namespace`。已使用身份丢失历史或校验失败时停止，不可重新初始化代替恢复。

```bash
lanlink-daemon --foreground --text INDEX IPV4/PREFIX NAME HOST --ack-plaintext --confirm-isolated-network --confirm-no-legacy-identity --peer IPV4:PORT NAME HOST
```

参数均为占位符。可重复 --peer 指定准确的对端地址、端口和两个别名。启动即允许指定链路发现。READY 后由 GUI 或 listentext 显式订阅，等待状态变为 active，再从另一终端发送。最后一个订阅退出可能使会话关闭。closed 后须先 `lanlink stop`，复核授权后重新启动。

## CLI 文本辅助入口

`lanlink textstatus --json` 只查询，Active 的 session 为十进制字符串，其他状态为 null。普通 Daemon 返回 disabled。已准备授权会话时，`lanlink listentext --jsonl` 持续接收，`lanlink receivetext --timeout 30 --json` 接收一条。三条命令都支持斜杠别名。订阅可能激活 Pending，接收所有授权设备的明文，stdout 包含正文，请保护重定向文件。普通 listen / receive 不接收这些消息。

单次接收从订阅确认后计时，默认 30 秒，可选 1 至 86400 秒。机器模式按行输出 Core 的 text.received 事件。失败写 stderr。退出码沿用 [订阅契约](docs/20-event-subscriptions.md)，包括 3 未启动、4 未开放或拒绝、5 超时、11 溢出、12 断流、130 中断。不会自动启动、重连或重放。

发送使用 `lanlink sendtext --to KEY --subscribe --stdin --json`。先保持接收端或 GUI 的文本订阅处于 Active。KEY 从当前 `users --json` 的在线记录组合为 `interface_scope/ipv4:port/name_hex/host_hex`，支持 `/sendtext /to:KEY`，仍须提供 --subscribe 和 --stdin。输入从标准输入读至 EOF，保留 LF 和 TAB，拒绝 CR、空白正文、无效 UTF-8 和超过 8192 字节的正文。完整 UDP 报文还受头部和身份长度限制。命令行不接收正文。

发送请求仅提交一次。--subscribe 临时订阅当前会话，丢弃其他消息，结束即释放。收到受理后，stdout 的单条结果含 accepted、字符串 session / sequence 及 status。仅 ack_matched 退出 0，ACK 不能证明身份、已读或送达。13 表示明确未提交，14 表示结果未知。受理后超时、断流、中断等保留原错误码和 stderr 诊断，stdout 报 outcome_unknown。受理响应丢失时 stderr 中 accepted 为 null。禁止根据非零退出码盲目重发。

## 主窗口与托盘

- 普通启动时，同一用户状态目录只运行一个桌面实例。再次启动会请求恢复已有窗口。
- 托盘菜单提供 Show LanLink、Minimize 和 Exit Desktop...。点窗口关闭按钮可取消、最小化或确认退出。最小化保留任务栏入口，退出桌面不会停止 Daemon。
- 正常退出时记住最近的普通窗口尺寸和可用位置。系统未提供位置时使用默认定位。托盘显示和前台激活取决于桌面环境。
- [窗口、单实例与托盘验证](docs/28-desktop-02d-window.md) 列出了状态目录、自动化范围和待实机项目。

## 本地偏好

- 点击 Settings 打开设置。Profile 修改本机昵称和设备显示名，Appearance 选择浅色、深色或跟随系统，并可将字号设为 12～24 逻辑点。Notifications 设置无正文预览的消息提醒。
- 点击 Save settings 一次保存各页修改。未提交时点击 Cancel 或按 Esc 放弃编辑。昵称和设备名只在本机展示。保存设置不会开启发现或订阅消息。
- 主窗口的 New message alerts 可临时切换提醒，点击 Save preferences 或在设置中保存即可跨启动保留。首次启动缺少配置时使用浅色主题、默认字号和关闭通知。
- 普通桌面实例读取状态目录下的 `preferences/settings.json`。格式、版本或权限异常时保留原文件，修复后点击 Reload preferences from disk。配置不保存聊天正文和通信授权。
- Settings → Logging 设置桌面日志最低级别和目录。目录留空使用系统默认位置。自定义时，建议在可信、已存在的本机目录下填写一个新的子目录绝对路径，避免与其他日志混用。保存后点击 Refresh status 检查。目录权限或写入异常会在窗口中提示。
- `LANLINK_LOG_LEVEL` 和 `LANLINK_LOG_DIR` 分别优先于已保存的选择。例如显式设置了 `LANLINK_LOG_LEVEL=INFO` 时，界面保存的 Off 要在移除该环境覆盖并重新启动后生效。设置只影响桌面端，不修改 CLI 或 Daemon。
- Settings → Network 查看最近的 Daemon 发现状态。点击 List interfaces 列举本机 IPv4，选中一行后用 Recheck selection 重新核对。切页会清除未提交的选择，保存不会启动发现或文本通信。
- 如需启动明文发现，请仅在有权使用的受控子网上操作。将匹配的 lanlink-daemon 和桌面程序放在同一可信目录，确认当前没有运行中的 Daemon。复核后填写两个非秘密的公开别名，核对目标子网和广播地址，勾选授权并单独点击 Start discovery Daemon。别名在网络和本机命令行可见。此操作不会开启文本。
- Settings → Network 中的 Stop this discovery Daemon 仅停止本次启动的子进程。关闭设置或退出桌面不会停止已启动的 Daemon。若已退出桌面，先确认当前实例，再使用 `lanlink stop`。
- Settings → About 查看当前桌面程序的版本、提交、标签、目标平台和构建配置。点击 Copy build info 请求复制六行构建信息，不含聊天内容和偏好。切回其他可编辑页面即可继续修改或保存设置。
- 无图形环境可运行 `lanlink-desktop --build-info`，无需启动 Daemon。`unknown` 表示构建时未提供，`none` 表示明确无标签。构建信息不能证明签名或正式发布。
- [本地偏好字段、示例与恢复步骤](docs/29-desktop-04a-preferences.md)及[设置窗口操作与验证](docs/30-desktop-04b-settings.md)。

## 桌面会话

在 Devices 中，**Clear** 只清空搜索词。搜索或状态筛选隐藏了设备时，点 **Show all** 可清空搜索并切回全部状态，保留原排序和当前会话。数量旁的 **Hidden unread** 和 **Hidden drafts** 分别统计被筛掉的设备上仍保留的未读消息和非空草稿。刷新中或设备查询受限时，请等完整列表恢复后再查找。

在搜索框中输入内容只会过滤列表。即使只有一个结果，也要先按 **↓** 选中首行或按 **↑** 选中末行，再按 **Enter** 打开设备详情。继续按方向键可逐行移动，到列表边界时停留。修改搜索条件、切换排序、离开搜索框或刷新设备后，需要重新选择。

单击设备打开 **Device details**。可选 **Open conversation** 进入会话，或用 **Copy IP address** 请求复制 IPv4 地址、用 **Copy endpoint** 请求复制 IPv4 地址和端口（例如 `192.0.2.1:2425`）。右键菜单也提供这两种复制操作。提示 **copy requested** 只表示已发出请求，系统剪贴板内容请自行核对。

列表筛选隐藏设备行后，已打开的详情仍可操作。Online、Stale、Offline 都能复制最近观测到的地址，地址不能证明对端身份或当前可达。刷新期间请等待，列表恢复后重新点击。复制不会切换聊天或关闭详情。

**设备在线只说明发现了对端。** 普通启动和仅开启发现都不会开启文本通信。点击 **Check messaging** 查询 Daemon 的状态，查询不会订阅或授权。

- 显示 Pending 或 Active 时，先核对明文通信范围，再点击 **Start receiving**。CLI 可能已经激活会话，此时 Desktop 仍需单独订阅。按下按钮后如果读数改变，请重新核对再点击。
- 本地订阅和 Daemon 会话一致、设备在线时才会出现发送操作，提交时仍需通过权限检查。状态查询超时或被拒时，先检查连接和访问条件，再重新查询。
- **Stop and clear** 停止 Desktop 本地订阅并清除记录和草稿。其他订阅可能仍在接收。若会话已关闭，需重新确认授权并启动新的会话。断线恢复后也需主动订阅。
- 发送过程中断开时，旧发送线程退出前暂不能再次提交。若提示结果未知，请先与对端核对，重发可能造成重复。

显式订阅后，双击设备查看本次订阅的消息。收件靠左，发件靠右，每条消息显示时间，发件单独显示状态。设备列表的未读数只统计仍保留的本地收件。有焦点的会话显示到底部时清除该设备的未读标记，不发送已读通知。

当 Chats 里有多个会话共用同一 IP 和端口时，每条还会显示接口范围（scope）和主机名。发送或重发前，请核对会话顶部的名称、主机、端点和接口。这些信息来自未认证的设备观察。按下发送、重发或清稿按钮后如果切换了收件人，请核对新目标并重新点击。

聊天窗口中，点击 Chats 旁的 **Next unread** 可按会话列表顺序跳到下一个有未读消息的其他会话，到末尾会从头查找。只查找当前设备快照中能确认的会话，不受设备搜索框影响。如果只有当前会话有未读，按钮会禁用。切换不会强制把消息区滚到底。

在有消息的会话中，向上滚动可翻看旧消息。新消息到达时，消息区上方会显示未读数。点击 **Latest** 返回当前会话底部并继续跟随新消息。窗口失焦或底部被遮挡时仍保留未读标记。

- Daemon 受理上一条后即可继续发送，所有设备合计最多 8 条在途。正在提交或达到上限时保留当前草稿，不自动排队。结果未知时不会自动重发。ACK 匹配不能证明身份、送达或已读。
- 全部设备共享最多 64 条收件和 64 条发件，仅存于内存。切换设备或关闭聊天窗口会保留本次订阅的记录。选择 Stop and clear 或连接断开时清空记录和全部草稿。
- 在同一聊天窗口切换设备，最多保留 16 份非空草稿。设备列表用 [draft] 标出。满额后请先清理一份草稿。设备从有效快照中移除时丢弃对应草稿。
- 可选择部分文字，点击 Copy 请求复制整条正文。复制的内容可能留在系统剪贴板，停止接收不会清除剪贴板。
- 若发送失败或结果未知，点击 Retry 将原文放入同设备的空草稿。请先检查目标和内容，确认接受可能重复的风险后再点 Send again。Enter 不会直接重发。即使在同一编辑框中删空后再撤销或粘贴，也须点击 Send again。若想改写为普通新消息，请点击 Clear draft，已删空时点击 Cancel retry。这会清除当前草稿和编辑器撤销历史。
- New message alerts 默认关闭，开启后只显示通用提示，应用在后台时还会请求系统提示窗口需要关注。主窗口未保存的开关改动仅本次运行有效。打开 Settings 期间，提醒仍遵循当前运行值，设置页中的改动在保存成功后生效。后台收件仍会请求窗口关注，回到前台会复位。通用提示不会覆盖设置窗口，关闭设置不会重新计时或补发旧提醒。

## 文档入口

- [P03.05E 常驻 Desktop 延迟与调度优化验证](docs/35-phase-03-desktop-latency.md)，无窗口会话基线见 §8，分段与帧间隔对照见 §10。
- [P03.05D Linux Daemon 轮询间隔对照](docs/34-phase-03-poll-comparison.md)，含两轮收发延迟、空闲 CPU、双订阅撤销和调度决策。
- [P03.05C CLI 发送耗时分解](docs/33-phase-03-send-latency.md)，含 Ubuntu 隔离对照、阶段统计和可复核的逐条数据。
- [P03.05B 双平台稳定性及 Ubuntu 隔离文本延迟](docs/32-phase-03-stability.md)，含测试口径、CI 证据和适用范围。

- [P03.05A 综合自动化与候选记录](docs/31-phase-03-integrated-acceptance.md)及[双平台配套预检](tools/p03-05/README.md)。默认只核对归档和构建信息，真实网络验收暂缓。

[Desktop 06A～06C 设计与验证](docs/27-desktop-06a-conversation.md) 记录了双平台自动化证据和实机暂缓期间的研发顺序。

| 文档 | 内容 |
| --- | --- |
| [项目目标](docs/00-project-objectives.md) | 定位、边界、成功标准 |
| [产品路线](docs/01-product-roadmap.md) | 阶段目标、功能优先级与发布门槛 |
| [网络学习路线](docs/02-network-learning-roadmap.md) | 网络知识与实验对应关系 |
| [架构设计](docs/03-architecture.md) | 分层、模块边界、技术决策 |
| [工程实施与验证流程](docs/04-development-and-verification.md) | 实验驱动、证据、验收、变更控制 |
| [网络实验环境](docs/05-lab-environment.md) | Windows、Ubuntu、网卡、抓包与排错 |
| [通信协议设计原则](docs/06-protocol-design.md) | 消息边界、ACK、发现、文件、安全 |
| [能力与进度看板](docs/07-capability-matrix.md) | 实现状态与可验证目标 |
| [双路线研发与知识索引](docs/08-product-driven-research.md) | 研究背景、知识体系、文档模板及恢复研发约定 |
| [P00 详细实施计划](docs/09-phase-00-implementation-plan.md) | 工程基础建设任务、依赖与验收 |
| [工具链与平台基线](docs/10-toolchain-baseline.md) | P00.01 选型、版本和验证记录 |
| [工程规范与文件日志](docs/11-engineering-logging.md) | P00.03 配置、轮转、测试及约束 |
| [自动化测试规范](docs/12-automated-testing.md) | P00.04 测试分层、进程 fixture、隔离及超时 |
| [CI 与合并门禁](docs/13-ci-quality-gate.md) | P00.05 双平台 Release CI、保护规则配置及待核实项 |
| [版本与构建产物追溯](docs/14-build-provenance.md) | P00.06 /buildinfo、归档、校验和及试用/正式 tag 约定 |
| [P00.07 综合验收](docs/15-phase-00-acceptance.md) | 双平台实机验收脚本、证据与限制 |
| [P01 实施计划](docs/16-phase-01-implementation-plan.md) | Daemon、IPC、CLI 基础任务及门槛 |
| [P01.01 本机 IPC 选型与契约](docs/17-local-ipc-contract.md) | OS 原生 IPC、权限负例、协议与边界 |
| [P01.02 Daemon 生命周期](docs/18-daemon-lifecycle.md) | 前台、所有权与验证边界 |
| [P01.03 正式 IPC 与 CLI](docs/19-ipc-cli-lifecycle.md) | 共享 codec、客户端与命令验收 |
| [P01.04 事件订阅](docs/20-event-subscriptions.md) | 合成事件、协议、订阅与有界队列 |
| [P01.05 综合验证](docs/21-phase-01-integration-verification.md) | 双 binary 产物、并发、权限、异常恢复 |
| [P01.06 目标机验收](docs/22-phase-01-target-acceptance.md) | 固定候选、集中验收脚本和报告 |
| [P02 实机验收](docs/24-phase-02-target-acceptance.md) | 固定候选、授权双端验收及采样 |
| [P02 实施计划](docs/23-phase-02-implementation-plan.md) | 设备发现、在线状态、协议研究及验收 |
| [并行研发与 Desktop 计划](docs/25-parallel-development-and-desktop-plan.md) | 63 项功能、八批实施计划及实机延期边界 |
| [P03 文本消息实施计划](docs/26-phase-03-implementation-plan.md) | 文本/ACK 协议、状态机、Daemon、GUI/CLI 及验收 |
| [实验总目录](experiments/README.md) | 实验编号、依赖、输出、验收 |
| [第一个 TCP 实验](experiments/01-tcp-basic/README.md) | 从 Socket 到完整抓包分析 |
| [实验记录模板](experiments/TEMPLATE.md) | 可复用报告格式 |
| [AI 协作规则](AGENTS.md) | 对 Codex 等开发代理的约束 |

## 工程目录结构（逐阶段完善）

```text
lanlink/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── crates/lanlink-core/   # 平台无关核心
├── crates/lanlink-ipc/    # 原生本机 IPC 客户端（Linux / Windows）
├── crates/lanlink-network/ # 原生只读 IPv4 网卡快照
├── apps/cli/              # lanlink CLI
├── apps/daemon/           # lanlink-daemon 常驻进程
├── docs/                  # 目标、架构、流程、决策
└── experiments/           # 独立实验及验证记录
```

## Daemon 与 CLI 开发预览

`cargo run --locked --bin lanlink-daemon -- --foreground`：取得本用户独占所有权后输出 `READY` 并等待 Ctrl+C（Linux 也支持 SIGTERM）。支持经过 OS 权限校验的本机生命周期 status/stop 请求；另一终端可执行 `lanlink /status` 或 `lanlink /stop`（亦支持 `status`、`stop` 和 `--json`）；另支持 `lanlink /start`（或 `start`，可附 `--json`）后台启动，需将构建的 CLI 和 Daemon 二进制放在同一目录；CLI 退出后仍可独立查询与停止。设备发现及消息未实现，不是正式发布产物；P01.05A CLI + Daemon 同目录归档已通过双平台 CI。

本机新事件接收（P01.04C，双平台 CI verified；仅合成事件，不是 LAN 消息）：

```bash
lanlink listen --jsonl
lanlink receive --timeout 30 --json
lanlink /listen
lanlink /receive /timeout:30
```

Ctrl+C 只退出接收命令；Daemon 继续运行。正常 daemon 没有合成事件源，因此 receive 会超时；合成事件仅由隔离测试显式启用。

## 如何开始

在仓库根目录，使用 P00.01 的固定工具链；CLI 当前提供帮助、版本、构建追溯及本机 Daemon 启动/状态/停止、事件监听/限时接收，不具备 LAN 通信能力。

```bash
cargo run --locked --bin lanlink -- /help
cargo run --locked --bin lanlink -- /version
cargo run --locked --bin lanlink -- /buildinfo
cargo test --workspace --all-targets --all-features --locked
```

直接运行构建后的 lanlink 可使用 `/help` 或 `--help`、`/version` 或 `--version`。未知命令（含尚未实现的发送命令）返回退出码 2，错误信息写 stderr；成功返回 0。`0.1.0-dev` 为内部开发版本，非正式发布 tag。`/buildinfo` 查看编译时 commit、tag、target 与 profile；本地未注入元数据时明确显示 unknown。

P00.01 工具链已通过 CI 探测；P00.02 的 Cargo Workspace 与最小 CLI 已通过双平台 CI；P00.03 文件日志和静态检查已通过双平台 CI；P00.04 自动化测试基础已通过双平台 CI；P00.05 双平台 Release CI 已通过，main Ruleset 与实际阻止合并已验证；P00.06 双平台归档上传、下载校验和构建追溯已验证；P00.07 三目标机实机验收已通过，详见 [验收证据](docs/15-phase-00-acceptance.md)。[P01.06 实机验收](docs/22-phase-01-target-acceptance.md) 当前范围完成（Windows 10 延期），下一步 P02；现有 CI 双平台矩阵不扩展。近期里程碑为 P05 完成 Windows 和 Linux 下 GUI 主入口及 CLI 辅助入口共用的文字、图片、文件双向收发及目标飞秋互通；先行最小 Desktop，按功能逐项接入真实通信，实机门槛不变。CLI 是正式产品能力，但不是普通桌面用户的主要入口。

## 文件日志

默认 INFO、按 UTC 日期/大小轮转、保留 14 天，每文件 10 MiB、同目录 200 MiB。使用 LANLINK_LOG_DIR、LANLINK_LOG_LEVEL 等配置；详情见 [工程规范与文件日志](docs/11-engineering-logging.md)。CLI 和 Daemon 已接入；Desktop 只读状态、设备快照、订阅日志已接入并通过双平台 CI（[Desktop 证据](docs/25-parallel-development-and-desktop-plan.md)），实机及后续消息功能待验收。

## License

Apache License 2.0，详见 [LICENSE](LICENSE)。
