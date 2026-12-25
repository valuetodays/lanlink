# 01B2A · 真实 Desktop 状态入口

状态：01B2A/B 自动化已通过，01B3A 订阅桥接已通过，01B3B GUI 自动刷新已通过，01B4 搜索筛选排序已通过，01B5 设备详情弹框已通过，01B6 右键菜单已通过，01B7 会话窗口已通过，02A 基础状态弹框已通过，02B 退出确认已通过，02C Toast 待 CI（主入口骨架，非发布候选）。基线 main `1b3ef235d6506171ca8ec6d3e22ca39f23179236`，Main GUI #4 与 Main 产品 #273 已成功。先暂用 egui/eframe 0.33.3 原型已验证的版本，Slint 保留备用，Qt 暂缓。没有最终框架或分发许可结论；后续完整核查依赖许可证与资源/IME/DPI。原始实验独立保留。

- 独立 apps/desktop workspace，复用已存在 lanlink-core、lanlink-ipc path dependency；不改变正式产品根 workspace 及锁、CLI、Daemon、协议、网络、CI #249 ZIP。
- 01B2A 使用真实只读 Method::Status，既有 native 同用户校验及 3s connect + 5s frame budget；无 TCP 回退、无自动 Daemon 启动或停止、无网络监听。
- 初始自动查询一次，手动 Refresh。至多一个后台 worker + 容量一 channel。UI 每50ms 非阻塞 poll（仅在请求期间）；重复刷新禁止；不显示旧 Running 为当前。状态成功仅表示最后一次检查，未启用持续监控。明确区分 NOT_RUNNING、ACCESS_DENIED、TIMEOUT、INVALID_FRAME、UNSUPPORTED_VERSION 及其它失败；线程结束或启动失败不虚报成功。
- 在同一个后台 worker 使用已有统一 Logger Role::Desktop，固定事件 status_checked，无 peer、请求内容、路径；日志失败显示提示，非状态成功替代。关闭 GUI 不等待或停止 Daemon；进程退出可取消尚在途的只读请求，没有持久化或主动网络副作用。
- 01B2A 时仅状态入口，消息发送仍不可用；本增量无模拟设备。
- 本地无 Rust 工具链；draft bootstrap [Desktop CI #1](https://github.com/valuetodays/lanlink/actions/runs/51704433946) Ubuntu job 159833341908 实际生成独立 Cargo.lock（303 packages）和 rustfmt 输出；已精确取回、提交并移除 bootstrap；缺锁必须失败，禁止合并未绿的候选。CI 双平台 fmt/Clippy/test/Release，实际同一 IPC worker 的 --status-probe 以及真实自有 Daemon lifecycle 测试；Linux Xvfb --window-smoke 要求实际 Running 状态并检查窗口启动与关闭不影响 Daemon。Windows 实际窗口待用户验收；模型单测不是 GUI 交互验收。根产品双平台 CI 独立保留。

## 命令（锁文件及 CI 成功后）

```bash
cargo run --manifest-path apps/desktop/Cargo.toml --locked
cargo test --manifest-path apps/desktop/Cargo.toml --locked
```

专用 CI 用户、没有既有 Daemon 的隔离环境内：

```bash
cargo build --workspace --release --locked && cargo build --manifest-path apps/desktop/Cargo.toml --release --locked && python tools/desktop/verify_status.py
```

预计首次构建数分钟；01B2A 过程测试实测 Windows 0.625s、Ubuntu 1.249s；01B2B 主线 Windows 1.000s、Ubuntu 2.346s；01B3A 主线 Windows 5.375s、Ubuntu 5.106s；01B3B 主线 Windows 9.703s、Ubuntu 10.622s；01B4 主线 Windows 9.782s、Ubuntu 9.665s；01B5 主线 Windows 9.797s、Ubuntu 10.365s；01B6 主线 Windows 9.781s、Ubuntu 10.615s；01B7 主线 Windows 9.797s、Ubuntu 10.525s；02A 主线 Windows 9.781s、Ubuntu 11.765s；02B 主线 Windows 9.781s、Ubuntu 9.654s；02C 待测；Windows 不执行 native smoke，Linux 需要与实验同样的图形依赖和 Xvfb。脚本拒绝未知现存 Daemon，仅清理自有进程，默认 discovery disabled，未访问实际 LAN。P02.07B3 保留原固定 #249 实机，普通账户、真实断链及飞秋兼容仍未验收。

## 01B2A 实际验收

[PR #90](https://github.com/valuetodays/lanlink/pull/90) head `0df483637687370bc9006ccf5c2c0444c9f99d00`，Desktop CI #2、产品 #275、原型 #6 双平台 success。Desktop 单测各 3/3，真实进程测试 Windows 0.625s、Ubuntu 1.249s，exit=0；Ubuntu 实际窗口关闭不停止 Daemon。合并 main `1636e15c0810a51db8aa8325df0a711077c8a3d1`，[Main Desktop #3](https://github.com/valuetodays/lanlink/actions/runs/51705417415)、[Main 产品 #276](https://github.com/valuetodays/lanlink/actions/runs/51705417309)、[Main 原型 #7](https://github.com/valuetodays/lanlink/actions/runs/51705417341) 全部 success。

## 01B2B 真实设备快照（CI verified）

- 直接复用 lanlink_ipc::users::query、完整 PeerSnapshot（已有严格分片收集和上限），不新增协议/替代 IPC/自动授权网络。初始化一次、手动 Refresh devices；状态与设备查询各至多一个后台 worker、容量一 channel，两者独立，不宣称原子一致性。设备查询预算沿用 connect 3s + query 20s；UI 非阻塞，失败及检查期间丢弃旧快照而非假装在线。
- 区分 disabled、enabled empty、非空、失败。显示 Online/Stale/Offline、名称、端点、interface scope、host；仅已观察的未认证候选，复用 display_name/display_host 转义，不猜编码、不信任名称。可滚动虚拟行及 hover 完整描述；没有持久化/自动刷新/消息发送。窗口关闭不停止 Daemon。
- 新增四项单元测试：disabled/空/失败区分、三态与安全转义、重复请求及旧快照清除、worker 断开。非空三态使用 Core 合成快照、不是实机发现；真实进程通过同一 worker 查询未经启用发现的自有 Daemon，覆盖 absent/disabled/repeat/退出后 absent，并验证 device 日志；Linux native smoke 必须状态 Running 且设备 Disabled。只记录固定事件和状态/计数，不记录真实 peer。
- 不变更 Cargo manifest/lock，CI 继续严格 locked；本地无 Rust 工具链，Rust 测试由双平台 CI 执行。实际多机非空列表、Windows native GUI、中文字体/IME/DPI 待家庭实机；实时设备状态更新留 01B3。


PR #91 精确 head `9598c76bff3475089cef208dea171d828b5eb090`，[Desktop #5](https://github.com/valuetodays/lanlink/actions/runs/51708204680)、[产品 #278](https://github.com/valuetodays/lanlink/actions/runs/51708204664) 双平台 success；首次 #4 仅 Rustfmt 差异，已修正。squash main `aded58d494c127b8c937e9cf4c265897163514f6`，[Main Desktop #6](https://github.com/valuetodays/lanlink/actions/runs/51710540518)、[Main 产品 #279](https://github.com/valuetodays/lanlink/actions/runs/51710540457) 双平台 success。实际 Desktop 7/7 各，主线 process Windows 1.000s、Ubuntu 2.346s exit=0；真实 disabled users、状态查询与 Ubuntu native 窗口独立 Daemon 通过。非空真实 LAN、Windows 实际窗口仍未验证。

## 01B3A 订阅桥接（CI verified）

01B3 拆为 A 订阅桥接与实际连接生命周期，B 真实 GUI 接线。A 复用同账号 typed Subscription，单后台线程、恒定大小 sticky mailbox（连接变化与 peer dirty 信号，合并多个 peer 事件，不传递正文/身份）；连上及断连均置 resync，不能将事件当成完整设备状态。终止/溢出/断连后丢弃旧连接，至少 2s 后重连，不启动/停止 Daemon、不重新授权网络、不回放，不使用 CLI Ctrl+C handler。关闭 worker 发取消信号，不在 UI 线程 join；原 native connect/ACK/receive 的预算保留，不宣称硬实时。仅固定 subscription_changed 日志及结果，不记录 peer/地址/事件正文，日志故障可观察。A 仅通过 --watch-probe 与单测验证，不改变正常 GUI 的手动刷新行为。B 接线时在订阅建立后查询完整快照、事件合并重查、连接失效丢弃旧/在途快照、显示断开/恢复并保持 UI 非阻塞。

A 新增三项单测（重连 sticky resync、六类 peer 事件合并与 fixture 忽略、错误/日志故障）；扩展 tools/desktop/verify_status.py 真实 Release IPC 专用用户进程场景 absent→connected→owned normal stop→disconnect→restart→connected，成功退出 watcher 后 Daemon 仍运行，固定日志和目录隐私；默认 discovery disabled，不引入产品网络或 fixture。Python AST 本地检查已通过；本地无 Rust 工具链，等待严格 fmt/Clippy/locked test/Release 及产品双平台 CI。真实 peer event 到 GUI 与真实 LAN 仍未验证；固定 #249 不变。


[PR #92](https://github.com/valuetodays/lanlink/pull/92) 精确 head `4ceb73e46a791b5cce6cdb6446ddcd0ba3da7bd3`，[Desktop #8](https://github.com/valuetodays/lanlink/actions/runs/51713368140)、[产品 #281](https://github.com/valuetodays/lanlink/actions/runs/51713368145) 双平台 success；#7 仅 Rustfmt 两处差异，已修正。实际各 10/10；真实订阅 absent/connect/owned normal stop/disconnect/reconnect，Windows 5.391s、Ubuntu 9.312s exit=0。squash main `b2f2134b61318a1357f35ff2ac16e2878bbc4108`，[Main Desktop #9](https://github.com/valuetodays/lanlink/actions/runs/51713958335)、[Main 产品 #282](https://github.com/valuetodays/lanlink/actions/runs/51713958327) 双平台 success，实际各 10/10，Windows 5.375s、Ubuntu 5.106s exit=0。Linux native window、真实 disabled users 与正常 Daemon 独立生命周期通过；真实 LAN、Windows 实际窗口仍待验收。

## 01B3B GUI 自动刷新（CI verified）

01B3B：正常 GUI 接入 Watch 与 LiveDevices 控制器。首次订阅成功后查询完整快照；peer 事件合并为有界 dirty 信号，最多每250ms发起一次查询（无事件且未手动刷新不发查询），保留手动 Refresh devices（已连接且无查询在途时启用）。UI 每100ms读取有界 mailbox、非阻塞查询结果；事件不是 row patch，不宣称事件与快照原子同步。订阅中断/重连即清除旧快照，在途结果作废但仍占用唯一查询槽直到结束，重新连接后必取新快照；事件在途可合并触发下一次查询。展示连接、断开重试、日志故障；worker 异常退出则提示重启 Desktop；单次查询失败可手动重试或等待下个事件，不进行无界重试。不启动/停止 Daemon、不授权网络、不修改根 workspace 或 lock。

新增四项单测（旧结果丢弃、先订阅再查询及断开、事件合并与限速、两次连接间未绘制仍重查）；保留原三项订阅单测及进程 probe，新增同 GUI 控制器的 --live-probe，真实专用用户默认 disabled Daemon 不存在/连接后快照/停机清除/重启重新查询，检查两次 devices_checked 日志及独立退出。Linux native smoke 接入真实订阅和快照。Python AST 本地通过，Rust 无本地工具链，待双平台 CI（预计总14项 Desktop 单测）；非空真实 peer 与 GUI 使用体验仍待实机，固定 #249 不变。


[PR #93](https://github.com/valuetodays/lanlink/pull/93) 精确 head `fbb68f56d0ad61485a770a795f0e8bf40bc037a2`，[Desktop #11](https://github.com/valuetodays/lanlink/actions/runs/51714771161)、[产品 #284](https://github.com/valuetodays/lanlink/actions/runs/51714771121) 双平台 success；#10 仅一处 Rustfmt 差异，已修正。Desktop 各 14/14；实际 status/users、watch-probe、live-probe、默认 disabled Daemon 正常退出与重连、独立生命周期通过，Windows 9.750s、Ubuntu 9.710s exit=0。squash main `6e670805eab290a646ff0a930d9d8a7ad5d3a754`，[Main Desktop #12](https://github.com/valuetodays/lanlink/actions/runs/51715279319)、[Main 产品 #285](https://github.com/valuetodays/lanlink/actions/runs/51715279191) 双平台 success，实际各 14/14，Windows 9.703s、Ubuntu 10.622s exit=0；Linux native smoke 已接入订阅。真实非空 LAN 与 Windows 实际窗口待实机。

## 01B4 搜索、筛选与排序（CI verified）

01B4（B04/B05）：对完整快照做本地搜索、状态筛选、排序的索引投影，不修改 Core/Daemon/IPC 或额外查询。搜索名称、主机名、IP/端口，去除首尾空白、ASCII 大小写不敏感；名称仍为可逆 ASCII 转义，不猜旧编码或把名称当身份；输入限制256字符。筛选 All/Online/Stale/Offline；默认状态 Online/Stale/Offline 再名称排序，可选名称或数值端点排序，同值使用原快照索引确定顺序。仅快照接受或控件变化重建，最多原快照行数索引，排序键临时分配；不每帧对全表排序、不存储额外 peer 副本。显示当前数量/总数，区分 disabled、无观测、无匹配。失效/查询前清除旧投影，控制值在当前窗口保留并用于新快照，不持久化、不记录搜索词；保留原订阅、限流、手动刷新、退出独立性和日志边界。

新增五项投影模型单测（名称/主机/端点与转义搜索，三态与组合筛选，名称/状态/数值端点稳定排序，替换快照保留控件，空与无匹配）及一项 DevicesPanel 接受快照/失效/复查与合成非空 headless 绘制单测。预计 Desktop 累计20项；保留真实 Release 本机 IPC 及 Linux native smoke。合成非空和 headless 不代替物理 UI/实际 LAN，Rust 无本地工具链，待精确 head 双平台门禁。无新依赖，固定 #249 不变。

实际 PR #94 / Main Desktop #14、产品 #287 通过（Ubuntu PR 产品 #286 首次并发启动失败、重跑成功，Issue #95 后由 PR #96 / main 产品 #290、Desktop #17 修正且双平台验收通过）；详细证据见 docs/25 及 docs/19。

## 01B5 设备详情弹框（CI verified）

01B5（B06）：点击设备列表行打开单一只读详情弹框，展示可逆转义名称/主机、IPv4/端口、接口范围、观测状态、最近 packet number、session elapsed 毫秒值及原始 discovery options（不解释未知标志、不冒充墙钟/在线时长或认证身份）。长字段可滚动，窗口关闭清除选中键。仅保留一份完整 PeerKey（scope/endpoint/raw name/raw host），行响应 ID 按该键构建，查找已接受的完整有序快照而非搜索/排序索引；过滤不改变选中对象。普通刷新时保留键但隐藏旧字段，新快照只在精确键仍存在时展示最新状态；缺失/disabled/失败、worker 终止、断开与重连 epoch 清除选中键，不自动重开。无新查询、网络报文、依赖、日志或持久化，不改变 Daemon/IPC、候选 #249 或权限边界。

新增6项 Desktop 单测：排序/过滤/重新索引、同端点不同完整键、刷新隐藏旧数据及失败、missing/disabled/断连/在途旧结果、字段转义与时间语义、合成非空详情 headless 绘制。预计累计26项，保留原真实本机 status/users/watch/live 和 Linux native smoke；合成非空 UI 不等同真实 LAN 或 Windows 实际窗口操作，仍待家庭实机。

[PR #97](https://github.com/valuetodays/lanlink/pull/97) 精确 head `6cb56ea9497066deedc6af975730b3a313cfe2b5`，[Desktop #19](https://github.com/valuetodays/lanlink/actions/runs/51727557619)、[产品 #292](https://github.com/valuetodays/lanlink/actions/runs/51727557595) 双平台 success，各26/26；Desktop #18 初次 Clippy fixture 初始化失败，修正后通过（未跳过门禁）。实际 Release IPC Windows 9.719s、Ubuntu 9.762s。squash main `5683dedd2c97b21958b8189b62b0e06f7dcae69c`，[Main Desktop #20](https://github.com/valuetodays/lanlink/actions/runs/51728172455)、[Main 产品 #293](https://github.com/valuetodays/lanlink/actions/runs/51728172453) 双平台 success，各26/26，真实进程 Windows 9.797s、Ubuntu 10.365s exit=0，Linux native smoke 通过。

## 01B6 设备右键菜单（CI verified）

01B6：在设备列表行提供右键菜单（Device details / Copy IP address / Copy endpoint），保留单击详情。动作仅来自当前快照中精确 PeerKey 与 egui popup ID 对应的可见行；刷新开始/结束、快照失效、断开、连接 epoch、查询控件变化或行不再绘制均关闭旧菜单，禁止旧索引或同端点不同键误操作。仅用户明确点击复制时向 egui 发送纯数值 IP 或 IP:port 的剪贴板命令，不复制名称、主机、日志或任何正文；不自动读取剪贴板，不增加网络通信、IPC、依赖、日志或持久化。未实现的聊天/发送动作不提供占位按钮。

新增4项 Desktop 测试：完整键与 popup ID、刷新/替换/断连失效、显式复制命令内容与详情选择、合成右键交互及失效后不重开。预计累计30项。继续保留真实本机 Release IPC、Linux native smoke 和产品 CI。测试仅核验 headless egui 输出命令，不声称已验证真实 OS 剪贴板、Windows 实际窗口或真实 LAN；Rust 编译与门禁待 CI。固定候选 #249 和 P02 实机延期范围不变。

[PR #98](https://github.com/valuetodays/lanlink/pull/98) 精确 head `626978945ac50155813c532616321ccb5dd27c47`，[Desktop #21](https://github.com/valuetodays/lanlink/actions/runs/51728786253)、[产品 #294](https://github.com/valuetodays/lanlink/actions/runs/51728786306) 双平台 success；Desktop 各30/30，真实进程 Windows 9.750s、Ubuntu 9.715s exit=0。squash main `2e99b376a4c4fd80b2603c9912f9351c5e27b825`，[Main Desktop #22](https://github.com/valuetodays/lanlink/actions/runs/51729271528)、[Main 产品 #295](https://github.com/valuetodays/lanlink/actions/runs/51729271370) 双平台 success、各30/30，实际进程 Windows 9.781s、Ubuntu 10.615s exit=0；Linux native smoke 通过。实际系统剪贴板和物理窗口仍待实机。

## 01B7 会话窗口（CI verified）

01B7 (B07, C01 最小会话容器)：单击仍进入详情（等待 egui 双击判定窗口），同一完整 PeerKey 的双击打开单一独立 egui 会话窗口，右键 Open conversation 也可进入。会话窗口仅展示当前观察的名称、端点、接口、状态和明确的“Messaging is not available in this build.”；没有消息、输入框或发送占位操作。复用完整快照匹配，刷新中隐藏旧字段，精确键消失/disabled/失败、连接失效或关闭清除会话。待判定单击在刷新、断连、排序/筛选变化、行移出绘制范围时取消；双击不触发详情，不把不同键的两次点击当作同一设备。只保留一个会话，后续 C08 再独立推进多窗。无新 IPC、网络、依赖、日志或持久化；B07/C01 仅窗口骨架，非真实消息功能。

新增5项 Desktop 单测：单击/双击/不同完整键及取消、实际 egui 合成双击事件、会话动作选择且无复制命令、快照替换及失联、会话窗口 headless 绘制与刷新/disabled；预计累计35项。保留原产品和 Desktop 双平台 CI 及实际本机 Release IPC 门禁。Rust 本地工具链不可用，尚未编译/执行新增测试；物理双击/剪贴板/实际 LAN 待家庭实机。固定 #249 不变。

[PR #99](https://github.com/valuetodays/lanlink/pull/99) 精确 head `3212719360ec9bf62d22ebe58750c7ce965211d7`，[Desktop #24](https://github.com/valuetodays/lanlink/actions/runs/51730730891)、[产品 #297](https://github.com/valuetodays/lanlink/actions/runs/51730730898) 双平台 success，各35/35；Desktop #23 初次在 Rustfmt 一处换行检查失败，已修正并完整重跑。实际进程 Windows 9.734s、Ubuntu 9.594s exit=0。squash main `de889148d3e4edbd96c0e4cc7c0cddeb0d898c9c`，[Main Desktop #25](https://github.com/valuetodays/lanlink/actions/runs/51731719604)、[Main 产品 #298](https://github.com/valuetodays/lanlink/actions/runs/51731719933) 双平台 success，各35/35，实际进程 Windows 9.797s、Ubuntu 10.525s exit=0，Linux native smoke 通过。实际桌面单击/双击、剪贴板、真实 LAN 仍待实机。

## 02A 基础状态弹框（CI verified）

02A（D01/D02 最小状态弹框）：主界面 Status details 按钮由用户主动触发单个 egui Modal。复用真实 StatusPanel.Reading，不发起额外 IPC/网络查询；按实际 Status 与日志失败分类 Information（未检查、检查中、最近查询成功）、Warning（Daemon 未运行或日志不可用）、Error（权限、超时、协议等错误），日志异常不覆盖真实状态或降低错误级别。内容为固定文本和下一步操作提示，不显示秘密、路径、设备/消息正文。不自动启动或停止 Daemon，不修改权限，不自动在后台失败/重连时弹出。弹框随最新读取结果更新，OK/Escape/点击背景关闭，既有状态查询与订阅继续后台轮询。无新依赖、日志或持久化，确认/退出、Toast 留后续独立批次。

新增3项 Desktop 测试：状态分级、日志失败叠加不掩盖错误、headless modal 显示及 Esc 关闭/后台失败不重开。预计累计38项。当前新增代码未执行，待精确 head 双平台 CI；CI headless 不等于实际桌面验证。保留固定 #249 与 P02 实机延期范围。

[PR #100](https://github.com/valuetodays/lanlink/pull/100) 精确 head `e8920f91dd7bada8305b4308914704681e9540ec`，[Desktop #26](https://github.com/valuetodays/lanlink/actions/runs/51732381297)、[产品 #299](https://github.com/valuetodays/lanlink/actions/runs/51732381312) 双平台 success，各38/38；实际进程 Windows 9.734s、Ubuntu 12.679s exit=0。squash main `5223fd60c425b81dad8fe38add8cebda34413802`，[Main Desktop #27](https://github.com/valuetodays/lanlink/actions/runs/51733073034)、[Main 产品 #300](https://github.com/valuetodays/lanlink/actions/runs/51733073030) 双平台 success、各38/38，真实进程 Windows 9.781s、Ubuntu 11.765s exit=0；Linux native smoke 通过。实际弹框、系统剪贴板和 LAN 仍待实机。

## 02B 退出确认（CI verified）

02B（D03/D09 退出确认）：拦截正常 Desktop 根 viewport close_requested，在未确认时发 CancelClose，单一 Modal 显示退出 Desktop 不会停止本机 Daemon。状态 Idle / Pending / Approved，重复关闭请求合并；Cancel / Escape / 点击背景均取消，只有明确 Exit Desktop 确认才将状态置 Approved 并发送一次 Close。退出确认优先于状态对话框与设备 popup，不修改 IPC、权限、网络、配置、日志和 Daemon 生命周期。保留原后台轮询；显式 --window-smoke 无人工参与，沿同一状态机自动确认，仅用于本机 CI 原生窗口和独立 Daemon 回归（不声称验证真实人工 X/Alt+F4）。下一步 02C Toast 独立实现。

新增3项 Desktop 单测：合成根 viewport Close 请求拦截/合并与取消再请求，只有 Pending 明确确认后发 Close 且只发一次，headless Modal Escape 取消不退出。预计累计41项；待双平台 fmt/Clippy/test/Release 及实际本机 IPC 和 Linux native smoke。未验证物理桌面、系统强制结束等场景；固定 #249 与实机延期边界不变。

[PR #101](https://github.com/valuetodays/lanlink/pull/101) 精确 head `c2ec1c8fca29862bfd82625f4958dcaa559ac082`，[Desktop #28](https://github.com/valuetodays/lanlink/actions/runs/51739724256)、[产品 #301](https://github.com/valuetodays/lanlink/actions/runs/51739724309) 双平台 success、各41/41；实际进程 Windows 9.797s、Ubuntu 10.327s exit=0。squash main `cd584732d451f749f8984e2ae2d13c65740b0152`，[Main Desktop #29](https://github.com/valuetodays/lanlink/actions/runs/51745355372)、[Main 产品 #302](https://github.com/valuetodays/lanlink/actions/runs/51745355319) 双平台 success、各41/41，实际进程 Windows 9.781s、Ubuntu 9.654s exit=0，Linux native smoke 通过。真实 X/Alt+F4、退出确认、系统剪贴板及 LAN 仍待实机。

## 02C Toast（待 CI）

02C（D04，D08 局部）：新增单槽 Toast，固定 3 秒单调时钟到期，后到不同事件替换旧事件、相同活跃事件不延长、不排队、不持久化。仅显式 IP/endpoint 复制动作发送 egui CopyText 后显示 copy requested（没有 OS 剪贴板成功确认，不声称已复制），实际设备更新订阅由非 Connected→Connected 及 Connected→非 Connected 时分别显示连接/断开提示；失败重试、同态事件不反复提示，真实状态仍以现有持续标签为准。右下固定非交互 Area，不接收点击；状态/退出弹框或 popup 打开时不绘制，时间仍流逝。提示不含实际地址、名称、路径或正文，无新增 IPC/网络/日志/依赖；不影响 Daemon 生命周期。

新增5项 Desktop 单测：重复通知不延时及到期边界、新事件替换不排队、headless 绘制/到期、仅显式复制动作触发对应反馈、订阅连接变化映射。预计累计46项。新增测试未执行，待精确 head 双平台完整门禁；真实剪贴板、Toast/窗口体验及真实 LAN 未验收，固定 #249 不变。
