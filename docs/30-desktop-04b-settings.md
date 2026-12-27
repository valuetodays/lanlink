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
