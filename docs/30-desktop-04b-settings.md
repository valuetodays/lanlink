# 30 · Desktop 04B 设置窗口

基线为 `d3335a519ad726d55dc5f6d5bf6a1f76b34edaff`。承接 [04A 偏好文件与异常恢复](29-desktop-04a-preferences.md) 和 [Desktop 功能表](25-parallel-development-and-desktop-plan.md)。实机验收继续暂缓。

## 1. 研发顺序与边界

| 批次 | 功能 | 验证重点 |
| --- | --- | --- |
| 04B1 | Settings 分类导航、保存与取消 | 单一草稿、模态键盘焦点、异常恢复 |
| 04B2 | Profile 本机昵称及设备显示名 | Unicode、长度边界、无网络身份变更 |
| 04B3 | Appearance 主题和字号 | 浅色、深色、跟随系统、默认字号与 12～24 逻辑点 |
| 04B4 | Notifications 与文件日志 | 消息提醒不预览正文，日志级别和目录另批处理 |
| 04B5 | 网卡选择与发现授权 | 操作前重新枚举，区分偏好、明确授权及 Daemon 实际状态 |
| 04B6 | 关于与构建信息 | 使用实际编译元数据，缺失时明确标识 |

首批实施 04B1～3 及 04B4 的通知开关。仅改动 apps/desktop/src/main.rs 和 preferences 模块、测试及文档。保持 04A 的版本、目录、权限和读写方式，保留既有日志设置和网卡提示字段。没有日志目录访问、发现授权、协议或网络身份变更。后续批次按实际能力提供入口。文件传输和自动启动继续暂缓。

## 2. 交互与失败处理

- 普通主实例在主窗口点击 Settings。打开时复制当前已加载的偏好，并带入本次运行的临时提醒选择。切换分类保留编辑内容。昵称和设备显示名只在本机显示，不修改线上 NAME、HOST 或编号。不要填写秘密。
- Save settings 校验所有页并提交给唯一的后台保存任务。成功后应用主题、字号及提醒并关闭设置。主窗口原有的临时提醒开关与 Save preferences 仍可单独使用。
- 未提交前 Cancel、Esc 或点击背景丢弃本次编辑。退出确认优先，取消退出后仍可继续编辑。设置期间继续轮询后台状态，暂停会话窗口的输入处理。保存中不允许重复提交或撤销已经发起的写入。
- 无效输入允许原地修正。外部修改、权限或版本错误阻止覆盖，不把错误中的原始内容写入日志。可取消或明确选择从磁盘重新加载，成功时放弃编辑并应用磁盘版本。完整恢复步骤见 04A §4。

## 3. 自动化计划

通过 egui 事件和临时私有目录验证导航、跨页保存、取消、校验、重启、外部冲突和恢复。按 Windows Server 2022 和 Ubuntu 22.04 产品及 Desktop 双门禁执行 PR 和独立 Main，保留既有 Ubuntu Release、托盘和文本隔离专项。实际证据见 §4。

## 4. 04B1～3 及 04B4 通知开关的自动化证据

[PR #177](https://github.com/valuetodays/lanlink/pull/177) 覆盖 E01、E02、E03、E06、E07、E08，沿用 E05。本批未接入日志设置 E10、网卡与授权 E04、关于页 E12。E10 按下文 §5～6 推进。

- [Desktop #202](https://github.com/valuetodays/lanlink/actions/runs/52083708708) 在 rustfmt 检查报告函数签名和断言的换行差异。[Desktop #203](https://github.com/valuetodays/lanlink/actions/runs/52083801084) 两个平台均在冲突恢复测试中找不到按钮，各 109 通过、1 失败。当时的查找器未标明具体按钮。将冲突态改成只有 Reload from disk 和 Cancel，提示重新加载会放弃编辑。测试同时检查没有保存按钮、再次请求写入仍受阻、草稿和外部文件未变以及重新加载后更新运行值。
- [Desktop #204](https://github.com/valuetodays/lanlink/actions/runs/52084112750) 在新增控件诊断的格式检查失败。按 rustfmt 修正，设置窗口也预留错误与恢复控件空间，较小窗口可滚动。上述失败版本均未合并。
- 修复提交 `6a875ce39dbf299601a423fd4888d2dda5705135` 的 [PR 产品 #506](https://github.com/valuetodays/lanlink/actions/runs/52084205410)、[Desktop #205](https://github.com/valuetodays/lanlink/actions/runs/52084205331) 均通过。合并提交 `04921db6c5f82c49d9e7ecc4250d6bb3c2a0f2dd` 的独立 [Main 产品 #507](https://github.com/valuetodays/lanlink/actions/runs/52084860655)、[Desktop #206](https://github.com/valuetodays/lanlink/actions/runs/52084860722) 均通过。

| Main 常规测试 | Windows Server 2022 | Ubuntu 22.04 |
| --- | --- | --- |
| Desktop | 110 passed / 0 ignored | 110 passed / 2 ignored |
| 本批新增，计入 Desktop | 4/4 | 4/4 |
| CLI / Core / IPC client | 23 / 186 / 36 通过 | 23 / 187 / 32 通过 |
| Daemon | 68 passed / 3 ignored | 77 passed / 4 ignored |
| Network | 76 passed / 2 ignored | 70 passed / 2 ignored |

[Windows Desktop 日志](https://github.com/valuetodays/lanlink/actions/runs/52084860722/job/161049923888) 和 [Ubuntu Desktop 日志](https://github.com/valuetodays/lanlink/actions/runs/52084860722/job/161049924201) 包含格式、严格 Clippy、单测和 Release 进程回归。聚焦复现可在仓库根目录执行 `cargo test --manifest-path apps/desktop/Cargo.toml --locked preferences::tests::settings::`。CI 使用完整测试集。四项测试用临时目录和 egui 帧覆盖跨页保存与重新打开配置、取消和 Esc 保留临时通知、无效名称跨页阻止提交及修正、外部修改冲突与恢复。昵称和设备名使用合成数据直接填入草稿，导航、主题、字号开关、通知、保存及恢复使用控件点击。未验证系统输入法或真实屏幕显示。

Ubuntu 通过 `python tools/desktop/verify_status.py` 及其子控制器回归 Release 启动与配置保留，两个常规 ignored 专项分别独立执行通过，覆盖私有托盘菜单与桌面文本隔离。桌面文本、CLI 隔离、正式前台双进程控制器分别用时 2.921、3.974、6.128 秒，保留多行发送、乱序 ACK、手动重试、会话撤销、端口释放和编号恢复到 4097 的验证。

Windows D2c 私有网络正例、普通账户、真实断链、兼容性、跨设备文本及桌面实际体验仍待集中验收。P02 固定候选仍为产品 CI #249，P02 和 P03 均未关闭。

## 5. 04B4 文件日志设置设计

延续 [Core 日志契约](11-engineering-logging.md) 和 04A 的可选字段，基线为 `beac98ab41cb345484ad6f06e40a085c8b8e78fd`。仅处理 E10。改动 apps/desktop/src 的 preferences、主窗口及三个后台日志使用点，并扩展 tools/desktop/verify_window.py。保持 Core、Daemon、CLI 及网络权限不变。

- Settings → Logging 编辑 Desktop 最低日志级别及目录。默认使用 Core 的 Info 和系统日志位置，可选 Trace、Debug、Info、Warn、Error、Off。目录留空恢复默认。显式 LANLINK_LOG_LEVEL、LANLINK_LOG_DIR 分别覆盖对应偏好，界面标注覆盖来源。沿用环境中的滚动和保留限制，环境配置错误照常报告。
- 每个 GUI 实例只向状态、设备和订阅工作线程共享这两项日志偏好。启动读入、保存成功或显式重载成功后更新，已取得配置的写入可按旧值结束。取消、保存失败不改变运行值。探针不加载用户偏好，不改进程环境。
- 自定义位置填写本机绝对目录，使用可信、已存在的父目录和独立子目录。禁止上级跳转、根目录、Windows UNC 和设备路径。由工作线程在启用日志时创建最后一级私有目录或检查已有目录，拒绝不合规权限和链接，不修复旧权限，不回退到其他目录。Off 不创建目录。请勿使用映射网络盘或挂载的远端路径，程序不能仅凭路径保证磁盘物理位置。
- 区分偏好保存和实际日志写入。保存前仅做格式验证。目录不可用或写入失败沿用主窗口和状态详情中的日志错误，可用 Refresh status 重新检查。文件滚动、锁、配额和事件格式仍由 Core Logger 负责。不向事件添加正文、显示名、目录或自由格式错误。
- 计划通过双平台 egui 控件、隔离私有目录与真实 Logger 验证级别、权限、环境优先级、无隐式写入和恢复。Ubuntu 在独立 Xvfb 中验证实际 Release 读入与日志内容。合并前后分别核对产品和 Desktop CI。

## 6. 04B4 实施结果与自动化证据

[PR #179](https://github.com/valuetodays/lanlink/pull/179) 的 `9bc5140029b0d1b6499eb7f55abede15917de0b6` 通过 [PR 产品 #510](https://github.com/valuetodays/lanlink/actions/runs/52087026709) 和 [Desktop #207](https://github.com/valuetodays/lanlink/actions/runs/52087026731)。合并提交 `364e2c2154cd45646bdcf12373817ca941b14c7e` 的独立 [Main 产品 #511](https://github.com/valuetodays/lanlink/actions/runs/52087716424) 和 [Desktop #208](https://github.com/valuetodays/lanlink/actions/runs/52087716416) 均通过。

| Main 常规测试 | Windows Server 2022 | Ubuntu 22.04 |
| --- | --- | --- |
| Desktop | 115 passed / 0 ignored | 116 passed / 2 ignored |
| 04B4 日志新增，已计入 | 5/5 | 6/6 |
| CLI / Core / IPC client | 23 / 186 / 36 通过 | 23 / 187 / 32 通过 |
| Daemon | 68 passed / 3 ignored | 77 passed / 4 ignored |
| Network | 76 passed / 2 ignored | 70 passed / 2 ignored |

- [Windows 日志](https://github.com/valuetodays/lanlink/actions/runs/52087716416/job/161058951998) 与 [Ubuntu 日志](https://github.com/valuetodays/lanlink/actions/runs/52087716416/job/161058952423) 均包含格式、严格 Clippy、单元测试及实际进程回归。在根目录执行 `cargo test --manifest-path apps/desktop/Cargo.toml --locked preferences::` 可聚焦复现偏好测试。日志页使用 egui 点击，目录值由测试写入草稿，覆盖相对路径拒绝、跨页阻止提交、明确保存、重新读取和取消。
- 真实 Logger 使用独立临时目录。验证共享设置更新、最低级别过滤、Off 不建目录、各字段独立覆盖、同名普通文件保留且无回退、排除障碍后恢复、拒绝不合规权限。Ubuntu 另验证私有目录链接及其下级路径拒绝。Windows 覆盖继承权限目录拒绝。
- Ubuntu 的 `python tools/desktop/verify_status.py` 调用 `tools/desktop/verify_window.py`。隔离 Xvfb 中以普通 Release 进程读取合成配置，分别验证显式环境覆盖、去掉覆盖后 Off 不建自定义目录、重新启用后在 0700 目录实际出现 status_checked。检查全部临时日志未包含合成昵称及测试根路径。该进程验证使用预置文件，不能替代实际用户操作。
- Ubuntu 两项常规 ignored 专项独立通过，覆盖托盘和桌面文本隔离。桌面文本、CLI 隔离、前台双进程控制器分别耗时 2.971、4.022、6.177 秒。Windows 实际桌面日志设置体验、不同账户与真实路径行为仍待集中验收。

若保存后仍有 File logging unavailable，请检查显式环境变量、父目录和目标目录权限。确认有效级别允许记录对应事件后点击 Refresh status。状态查询成功时记录 Info，失败时记录 Warn。切回默认位置需清空目录，再点 Save settings；不会清理旧目录。下一批为 04B5 网卡选择及明确授权，继续保持无隐式授权。

## 7. 04B5 网卡与发现授权分批设计

基线为 `81260af1db49f1571e6d84697d10e731868de97c`。现有前台 Daemon 在取得本机 IPC 所有权后才允许按明确参数绑定发现服务。普通启动关闭发现，typed users IPC 提供禁用、完整设备快照或失败，不能通过它更改授权。参见 [P02 实施计划](23-phase-02-implementation-plan.md) 与 [Desktop 计划](25-parallel-development-and-desktop-plan.md)。

| 批次 | 范围 | 主要验证 |
| --- | --- | --- |
| 04B5a | Settings → Network，手动列举 IPv4、单选与重新枚举，复用现有设备查询展示最近一次发现状态 | 无默认选择，歧义拒绝，换卡、变更、失败及离开页面时清除选择，选择不落盘 |
| 04B5b | 单独确认并启动仅发现的前台 Daemon，区分已有实例、启动失败、实际就绪与撤销 | 显示准确子网、明文范围和独立非秘密别名。明确同意后再次核对完整快照，拒绝替换现有实例，不自动重试或启用文本。启动与停止须有明确的进程归属 |
| 04B5c | 隔离环境验证实际 Desktop、Daemon、IPC 和 UDP | 验证授权前静默、限定接口、失效撤销、冲突、退出和端口回收。未具备隔离条件的平台不运行真实正例 |

### 7.1 只读选择与复核

- 04B5a 只用仓库内 lanlink-network 的原生快照及纯选择检查，后者抽取自现有 NativeAuthorization 校验，继续复用 Core 策略。Desktop 不绑定 UDP、不发包、不构造授权对象。保持原有锁定版本，不引入新的外部依赖。最终路由、地址状态和端口可用性由 Daemon 决定。
- 用户点击列举时才在后台获取本机 IPv4。只显示接口编号、IPv4/前缀和可选性。保留完整快照用于检查，不把敏感的原生标识写入 UI、文件或日志。仅允许单选，选中后显示子网和定向广播范围。多地址、同址歧义、不可用接口等由既有策略排除。
- 复核再次读取完整快照，检查原生标识、编号、地址、前缀、可用状态及其他接口变动。复核结果仅描述该次观察。变更时清空选择，必须手选。离开分类、关闭设置或启动新的列举均取消旧选择。后台单槽，丢弃已取消的迟到结果。
- 复用 Desktop 已有 typed users 读数，设备流断开、检查中、未启用、已启用和失败分别显示。没有设备也可能已启用。IPC 不提供当前授权网卡，禁止把本机选择与 Daemon 当前范围绑定。打开、复核、保存或恢复偏好均不授予网络权限。旧 interface_hint 仅保留兼容，不用于自动匹配。
- 修改范围为 apps/desktop、crates/lanlink-network 的选择检查和本节文档。通过双平台产品与 Desktop 的锁定构建、单元测试、egui 事件和现有隔离回归核实。04B5a 不包含授权启动。实机暂缓。

### 7.2 04B5a 操作与自动化证据

打开 Settings → Network。上方显示现有设备查询或更新连接状态。点击 List interfaces 后才枚举本机 IPv4。灰色行不可选。手动选择一行后核对接口编号、地址、前缀、子网及广播目的，再点 Recheck selection。两次快照相同也不能证明路由可用、端口可绑定或网卡已获授权。保存不会保留选择，退出这一页再次进入须重新列举。

[PR #181](https://github.com/valuetodays/lanlink/pull/181) 首轮 [Desktop #209](https://github.com/valuetodays/lanlink/actions/runs/52093936091) 在 rustfmt 检查发现主窗口调用和快照检查的三处换行差异，按输出修正。最终提交 `5d999eba1e4d539cbe5db24500b1eec914431a5d` 的 [PR 产品 #515](https://github.com/valuetodays/lanlink/actions/runs/52094057602) 和 [Desktop #210](https://github.com/valuetodays/lanlink/actions/runs/52094057611) 通过。合并提交 `0ad705844c948c5b498c2c68741cf35e0331cf36` 的独立 [Main 产品 #516](https://github.com/valuetodays/lanlink/actions/runs/52094996783) 和 [Desktop #211](https://github.com/valuetodays/lanlink/actions/runs/52094996745) 通过。

| Main 常规测试 | Windows Server 2022 | Ubuntu 22.04 |
| --- | --- | --- |
| Desktop | 120 passed / 0 ignored | 121 passed / 2 ignored |
| Network | 77 passed / 2 ignored | 71 passed / 2 ignored |
| 04B5a 新增，已计入上两行 | Desktop 5、Network 1 通过 | Desktop 5、Network 1 通过 |
| CLI / Core / IPC client | 23 / 186 / 36 通过 | 23 / 187 / 32 通过 |
| Daemon | 68 passed / 3 ignored | 77 passed / 4 ignored |

- [Windows Desktop](https://github.com/valuetodays/lanlink/actions/runs/52094996745/job/161082422402) 和 [Ubuntu Desktop](https://github.com/valuetodays/lanlink/actions/runs/52094996745/job/161082422110) 执行锁定构建、格式、Clippy、单元和进程测试。两端均实际调用原生枚举并检查无默认选择，未输出网卡值。以合成数据验证相同地址下的原生标识变化、前缀或编号变化、接口停用、其他网卡变化、空快照、读取失败、清理与迟到结果。egui 点击验证不可选行、手动选择、切页清空及偏好序列化内容保持不变。
- [Windows 产品](https://github.com/valuetodays/lanlink/actions/runs/52094996783/job/161082424198) 和 [Ubuntu 产品](https://github.com/valuetodays/lanlink/actions/runs/52094996783/job/161082423853) 新增同一接口多地址、重复地址、重复原生标识、无广播能力及空列表的候选检查。聚焦复现可从仓库根目录分别执行 `cargo test --manifest-path apps/desktop/Cargo.toml --locked preferences::network::` 和 `cargo test --locked -p lanlink-network candidate_review_shares_native_ambiguity_checks`。
- Ubuntu 原有私有托盘、桌面文本两个常规 ignored 专项独立执行通过。桌面文本、CLI 隔离、前台双进程分别耗时 3.021、3.974、6.229 秒。以上不包含从 GUI 发起新发现授权的正例，后续由 04B5b、04B5c 实施。Windows D2c 和其他实机继续暂缓，P02 固定产品候选 #249 不变。

### 7.3 04B5b 仅发现的显式前台启动设计

基线 `622048cbc7ce5bdb0ad6b98b91a993b61675dc6e`。涉及 Desktop 的 Network 页与子进程管理、Daemon 前台发现入口、Network 的绑定前检查。保留原来的 --discover、后台启动、typed IPC 和文本契约。只信任与 Desktop 同一安装目录、由用户信任的配套 lanlink-daemon，禁止 PATH 搜索、命令拼接、提权和旧版降级。

1. 手选后点击 Recheck selection，完整快照一致才可输入两个临时、非秘密的线上别名。展示所选编号、IPv4/前缀、子网、定向广播、明文无认证及进程生命周期。勾选授权与风险确认后，单独点击启动。改动范围、重新枚举、编辑别名或离开分类须重新确认。普通保存、设置恢复、订阅和重连都不能触发启动。
2. 后台工作线程先用 typed status 检查，仅 NotRunning 继续。重新枚举并复核原始快照，再使用独立参数启动同目录子进程。已有实例或其他检查失败均不发送 stop。若有并发竞争，由 Daemon 的唯一 IPC 所有权决定，不能把其他实例返回的 running 当作本次成功。
3. 子进程专用前台参数为 `--foreground --desktop-discovery-v1 INDEX IPV4/PREFIX NAME HOST --ack-plaintext`，沿用既有格式和限制。别名、IP 和编号可能被本机进程查看。stdin 匿名管道先传 4 字节大端长度及不超过 256 KiB 的完整复核数据，限时 5 秒。按固定顺序编码各行的编号、IPv4、前缀、启用与广播标志、标识长度和原生标识，仅在进程内存和管道中使用。Daemon 在创建 UDP 前对实际授权基线作逐字节比较。不解析不可信快照来构造授权。截断、超时、不符或无授权均拒绝。无需新依赖。
4. 本次子进程 stdout 的 READY 表示本机绑定完成。启动等待有界，失败只清理本次子进程。撤销发送 REVOKED，保留禁用发现的本机控制服务。停止按钮仅向本次启动的子进程的 stdin 发送单字节 S，等待进程退出后再报告结果。不按 PID 搜索进程，不向当前公共 IPC 端点发 stop。正常退出桌面关闭管道但不停止已启动的 Daemon，必要时复核后使用 lanlink stop。关闭设置只丢弃编辑，不能撤回已明确提交的启动。
5. 只启动明文设备发现，不启用文本、初始化持久编号或复用本地 Profile。按两平台产品及 Desktop 的 PR 和独立 Main 门禁验证参数、管道边界、快照变化、控件与进程归属。真实隔离网络正例留给 04B5c。实机继续暂缓。

### 7.4 04B5b 自动化证据

[PR #183](https://github.com/valuetodays/lanlink/pull/183) 首轮 [Desktop #212](https://github.com/valuetodays/lanlink/actions/runs/52106766159) 的测试换行与 [产品 #519](https://github.com/valuetodays/lanlink/actions/runs/52106766162) 的停止字节 Clippy 检查未通过。按输出修改后，`76a002fc80952a308f49198f58af8e27e3e3c501` 通过 [PR 产品 #520](https://github.com/valuetodays/lanlink/actions/runs/52106875942) 和 [Desktop #213](https://github.com/valuetodays/lanlink/actions/runs/52106875987)。合并提交 `331c26114b8093248956b45f3430fedc71d87e25` 通过独立 [Main 产品 #521](https://github.com/valuetodays/lanlink/actions/runs/52107477804) 和 [Desktop #214](https://github.com/valuetodays/lanlink/actions/runs/52107477788)。

| Main 常规测试 | Windows Server 2022 | Ubuntu 22.04 |
| --- | --- | --- |
| Desktop | 126 passed / 0 ignored | 127 passed / 2 ignored |
| Daemon | 70 passed / 3 ignored | 79 passed / 4 ignored |
| Network | 79 passed / 2 ignored | 73 passed / 2 ignored |
| 本批新增，已计入 | Desktop 6、Daemon 2、Network 2 通过 | Desktop 6、Daemon 2、Network 2 通过 |
| CLI / Core / IPC client | 23 / 186 / 36 通过 | 23 / 187 / 32 通过 |

- [Windows Desktop](https://github.com/valuetodays/lanlink/actions/runs/52107477788/job/161122517751) 与 [Ubuntu Desktop](https://github.com/valuetodays/lanlink/actions/runs/52107477788/job/161122517488) 验证确认仅使用一次、切页丢弃、状态与快照检查、参数分离、完整 READY、自有任务停止。通过 `tools/desktop/verify_status.py` 对实际 Release Daemon 执行截断输入、无效快照和已有所有者拒绝，现有实例保持运行。Ubuntu 原有两个 ignored 专项分别独立通过。桌面文本、CLI 隔离、前台双进程控制器耗时分别为 3.021、4.023、6.229 秒。
- [Windows 产品](https://github.com/valuetodays/lanlink/actions/runs/52107477804/job/161122517487) 和 [Ubuntu 产品](https://github.com/valuetodays/lanlink/actions/runs/52107477804/job/161122517772) 验证前台参数、EOF 与显式停止区分、快照上限及截断、原生标识与其他网卡变化。复现入口为常规 workspace 及 Desktop 锁定测试。该批没有在真实 LAN 启动发现。

### 7.5 04B5c 隔离进程计划

在专用 Ubuntu CI 用户的全新网络和挂载命名空间、私有 tmpfs 及无默认路由的两条测试链路中，使用 Desktop 测试二进制的实际 egui 控件及后台启动器，并将配套 Release Daemon 放在同一临时目录。拒绝脱离隔离条件的直接运行。核查确认前静默、UDP 端口冲突、限定链路 ENTRY 和应答、typed users 与文本关闭、自有子进程停止、接口失效撤销及端口回收。只修改测试和控制器，不为产品添加测试开关。Windows 不在普通 Runner 上发送真实广播。

### 7.6 04B5c 隔离进程自动化证据

[PR #184](https://github.com/valuetodays/lanlink/pull/184) 的 `2ab8b5612da09cae34fa6447e7a6c38348253b4a` 通过 [PR 产品 #522](https://github.com/valuetodays/lanlink/actions/runs/52108373491) 和 [Desktop #215](https://github.com/valuetodays/lanlink/actions/runs/52108373483)。合并提交 `2b7e0287b55d9859cef9667d28d291d9ea5af6ce` 的独立 [Main 产品 #523](https://github.com/valuetodays/lanlink/actions/runs/52109173520) 与 [Desktop #216](https://github.com/valuetodays/lanlink/actions/runs/52109173419) 均通过。常规测试通过数量同 §7.4，Windows Desktop 为 126 passed、0 ignored，Ubuntu Desktop 为 127 passed、3 ignored。Ubuntu 新增一项只在隔离控制器下运行的测试。

| Ubuntu 控制器 | PR #215 | Main #216 |
| --- | ---: | ---: |
| 04B5c 发现 | 4.027 秒 | 3.924 秒 |
| 桌面文本 | 2.972 秒 | 2.920 秒 |
| CLI 文本 | 4.026 秒 | 4.023 秒 |
| 前台文本双进程 | 6.231 秒 | 6.177 秒 |

[Ubuntu Main 日志](https://github.com/valuetodays/lanlink/actions/runs/52109173419/job/161127905900) 中，私有托盘、发现、桌面文本分别独立执行通过。CI 在专用账户完成 Release 构建后执行 `python tools/desktop/verify_status.py`。控制器解析 Cargo 实际构建的桌面测试二进制，先核对直接运行发现正例在 IPC 前被拒绝，再通过 `tools/p02-04/verify-linux-isolation.py` 的 --candidate-test 与 --discovery-desktop 组合在全新网络和挂载命名空间运行。外层只清理本次隔离进程组。

1. 将测试程序与 Release Daemon 放进同一个临时目录。egui 模拟点击列举、手选、复核、未确认启动、勾选、启动及停止。合成别名直接写入临时表单。未同意时本机无 Daemon，两条链路都未观察到发现流量。
2. 占用 UDP/2425 后明确启动，收到端口不可用并回收本地 IPC，未出现发现报文。释放端口并重新确认，所选链路收到 ENTRY 和 ANSENTRY，未选链路发出刺激后仍无应答。typed users 返回一条观察，文本状态保持 Disabled。
3. 桌面端启动的子进程收到专用停止请求，所选链路收到 EXIT，进程退出，IPC 端点消失并能重新绑定 UDP/2425。再次手选复核并启动后关闭所选接口，桌面观察到撤销，typed users 返回 Disabled，仍能停止本次子进程。复查端点、端口及日志，存在撤销事件且未记录受查合成别名或测试网段。
4. [Windows Main 日志](https://github.com/valuetodays/lanlink/actions/runs/52109173419/job/161127906622) 覆盖常规单测和实际 Release 拒绝场景。双链路正例只在 Ubuntu 隔离环境执行，使用真实 egui 控件和启动器、配套 Release Daemon 以及原生 IPC 和 UDP。尚未验收发布版原生窗口的人工操作、Windows 多网卡发现授权正例或真实跨设备兼容性。Windows 文本 D2c 仍待私有网络验收。

04B5 自动化范围到此结束。下一批 04B6 关于与构建信息。所有实机遗留继续暂缓，P02 候选仍为 #249，P02、P03 均未整体关闭。

## 8. 04B6 关于与构建信息

基线为 `0bc834c43b96770cd8327f22fcf48aac9196069e`。承接 [构建追溯契约](14-build-provenance.md) 与 E12。本批只增加 Desktop 的只读关于页、离线查询及实际构建核对。维持现有 CLI、Daemon、产品归档、实机候选和授权边界。

### 8.1 设计与验证计划

1. Settings → About 展示当前 Desktop 可执行文件的名称、版本、完整提交、标签、目标平台和构建配置。保留本地构建缺失信息的 unknown 与明确无标签的 none。版本来自 Desktop 自身的 Cargo 包，提交、标签、目标和配置复用 Core 编译期元数据。构建标识不证明签名、工作树干净或正式发布。
2. 点击 Copy build info 才向系统请求复制固定六行。不得包含用户名、网卡、目录、配置、消息或草稿。关于页不改变草稿或运行设置。离线 `lanlink-desktop --build-info` 在初始化窗口、托盘、日志及 IPC 前返回相同字段，不查询正在运行的 Daemon。
3. Desktop CI 先核对实际 checkout 与 GITHUB_SHA，再为构建注入编译信息。PR 合成提交、PR 分支 head 和主线合并提交分别记录。验证双平台 Release 可执行文件的六个字段，并在运行时替换同名环境变量，确认输出不受影响。核对命令执行后没有日志或偏好副作用。
4. 改动限于构建信息格式复用、Desktop 设置与离线入口、Desktop CI、验证脚本及文档。双平台锁定构建、格式、严格 Clippy、单测、进程与既有 Ubuntu 隔离回归全部通过后合并，另查独立 Main。实机剪贴板与显示体验暂缓。

### 8.2 04B6 自动化证据与适用范围

[PR #186](https://github.com/valuetodays/lanlink/pull/186) 分支末次提交为 `b2314ea5fe4638e1111e64e2cb0959579bafce70`。Windows Server 2022 和 Ubuntu 22.04 两轮均通过。两套 Desktop Release 进程在各自轮次报告相同的完整 Git 提交。

| 构建 | 产品 | Desktop | Desktop 实际检出及报告的 git_commit |
| --- | --- | --- | --- |
| PR 合成提交 | [#526](https://github.com/valuetodays/lanlink/actions/runs/52111663734) | [#217](https://github.com/valuetodays/lanlink/actions/runs/52111663779) | `864c45d8116ea2e34f08803e3d41a6a4ecc7f6be` |
| main 合并提交 | [#527](https://github.com/valuetodays/lanlink/actions/runs/52112413371) | [#218](https://github.com/valuetodays/lanlink/actions/runs/52112413409) | `0e8cbf3195602cdb3ae7b3535dde02f40b543b4b` |

独立 Main 日志的常规测试计数如下。括号为常规运行中的 ignored，未计入通过数。

| 模块 | Windows | Ubuntu |
| --- | ---: | ---: |
| CLI | 23 | 23 |
| Core | 187 | 188 |
| Daemon | 70（3） | 79（4） |
| IPC client | 36 | 32 |
| Network | 79（2） | 73（2） |
| Desktop | 129 | 130（3） |

- Core 新增独立版本格式测试。Desktop 新增三项，覆盖缺失标签和无标签的显示、六字段报告、点击复制并切回 Profile 保留草稿及取消不落盘。检查的是 egui 复制请求，系统剪贴板效果仍待实机。
- [Windows 日志](https://github.com/valuetodays/lanlink/actions/runs/52112413409/job/161138246479) 与 [Ubuntu 日志](https://github.com/valuetodays/lanlink/actions/runs/52112413409/job/161138246882) 均经锁定构建后运行 `python tools/desktop/verify_status.py`。实际执行 `lanlink-desktop --build-info` 返回 0，标准错误为空。逐行比对产品 lanlink-desktop、版本 0.1.0-dev、上表提交、标签 none、目标 x86_64-pc-windows-msvc 或 x86_64-unknown-linux-gnu、配置 release。运行时覆盖构建变量未改变结果。追加 --window-smoke 被拒绝，退出 1。两次调用均未创建隔离日志或偏好目录。
- Ubuntu 单独执行私有托盘菜单、发现启动与撤销、文本接收与撤销三项测试。发现、Desktop 文本、CLI 文本、正式前台配对控制器依次耗时 3.973 秒、2.969 秒、4.022 秒、6.176 秒，均退出 0。保留 ACK 乱序关联、显式重发、会话清理、UDP 释放和持久编号恢复回归。

04B6 自动化通过。下一批按 docs/27 §1 推进 P03.05A，先细化 GUI/CLI 共用 Daemon 的综合自动化与独立候选追溯。暂缓真实剪贴板、系统显示与跨设备验收。Windows 文本 D2c 私网正例仍待验收。P02 固定候选 #249 保留，P02 和 P03 均保持开放。

## 9. Desktop 04B7 配置版本识别与失败恢复（实施前）

基线 8d2104ef。preferences/model.rs 先将整个文档按 v1 严格反序列化，之后才判断版本。若新版新增字段或改变字段类型，原有程序会在判断版本前提示文件无效，误导用户修改可能完好的新版文件。另一个风险是主窗口保存失败后仍能临时切换提醒，错误提示替代了未保存提示，重新加载将覆盖临时选择。

1. 先在 preferences/model/tests.rs 复现新版字段与类型变化，保留畸形、重复版本、未知字段、非整数版本、超限和错误编码的拒绝。preferences/tests.rs 用临时私有目录、真实后台任务与 egui 操作串联外部改动、保存冲突、失败重载、取消、修复后显式重载和重新打开。
2. 保留原 16 KiB 上限、对象检查和 v1 严格校验。仅在解码失败时做只读版本识别，要求完整 UTF-8 JSON 对象、唯一可解析的 u32 版本。识别结果只能选择错误提示，不能生成可用配置。新版引导使用兼容程序。主窗口在错误态且提醒选择未保存时提示重载的影响。设置窗口沿用放弃草稿提示。
3. 失败时禁止写入和应用部分字段。保留原文件、当前运行值和正在编辑的内容，取消只丢弃编辑，成功重载再使用磁盘值。不引入自动降级、隐式保存、授权或日志内容。双平台 PR 和独立 Main 产品、Desktop 门禁，保留真实桌面与固定候选边界。

## 10. Desktop 04B7 双平台复现与自动化证据

[PR #253](https://github.com/valuetodays/lanlink/pull/253) 先提交设计 b6ee9fe4，再以 4aeb7d27 增加四项测试。旧实现在 [Windows](https://github.com/valuetodays/lanlink/actions/runs/52683890449/job/163044279809) 和 [Ubuntu](https://github.com/valuetodays/lanlink/actions/runs/52683890449/job/163044279818) 各失败三项。新版字段被判为 Invalid，连续重载也显示同一错误，主窗口缺少未保存提醒警告。拒绝异常输入的对照用例在修复前已通过。失败版本未合并。

修复 f8def196 保留严格读取，仅在反序列化失败后识别版本用于错误分类。遇到不支持的版本，保留原件，使用兼容版本打开。请勿直接改低版本号。若临时提醒选择与已加载值不同，主窗口在重载前提示会替换该选择。成功重载会放弃未保存的编辑，失败时保留编辑。其他操作见 [04A §4](29-desktop-04a-preferences.md)。

- PR 合成 1ad3084d 的[产品 #678](https://github.com/valuetodays/lanlink/actions/runs/52684195888) 和 [Desktop #307](https://github.com/valuetodays/lanlink/actions/runs/52684195744) 通过。独立 Main `cb274541a3ad16ef8a8367a2b336085a78278b9c` 的[产品 #679](https://github.com/valuetodays/lanlink/actions/runs/52686470439) 和 [Desktop #308](https://github.com/valuetodays/lanlink/actions/runs/52686470468) 八个作业均通过。
- 两轮原样复跑，常规测试均为 [Windows 2022](https://github.com/valuetodays/lanlink/actions/runs/52686470468/job/163052680308) 143 项通过，[Ubuntu 22.04](https://github.com/valuetodays/lanlink/actions/runs/52686470468/job/163052679973) 147 项通过、另 8 项常规忽略。两平台四项新增用例全部通过。覆盖未知字段与类型变化、重复或非法版本、截断、尾随内容、无效 UTF-8 和超限。
- 设置恢复使用临时私有目录、真实后台读写和 egui 合成点击。外部损坏后保存冲突，先后重载损坏及新版文件均保留编辑。取消后运行时昵称、主题与临时提醒保持原值，阻止覆盖新版文件。修复并明确重载后重新打开 Session，验证与磁盘一致。未模拟整机断电或原生桌面重启。
- 既有手动重发、异常退出和 [06G 私网专项](https://github.com/valuetodays/lanlink/actions/runs/52686470468/job/163052680361) 通过。P02 #249、P03 #535/#224 固定候选不变，实机继续暂缓。
