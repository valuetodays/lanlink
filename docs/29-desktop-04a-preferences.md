# 29 · Desktop 04A 本地偏好与安全保存

基线为 [PR #174](https://github.com/valuetodays/lanlink/pull/174) 合并提交 `d613296d275c5b5d61be9b080b354e4abcae2714`，Main 产品 #497，最近一次 Desktop #198。依据 [Desktop 功能表](25-parallel-development-and-desktop-plan.md)、[顺序 §1](27-desktop-06a-conversation.md)、[主窗口与单实例](28-desktop-02d-window.md)。以下为设计，实际结果单独记录。

> 后续进展见 [04B 设置窗口 §5～6](30-desktop-04b-settings.md)。04B4 起，日志级别和目录已接入普通桌面实例。自定义目录须为非根绝对路径，目录权限检查与实际写入均在后台执行。下文只描述 04A 当时的范围。

## 1. 04A 范围

先落实 E05。普通 GUI 主实例持有窗口锁后读取偏好，探针、窗口冒烟、重复启动不参与保存。沿用 02D 状态目录，使用独立子目录 preferences 和 settings.json。窗口尺寸继续使用 window.v1。不得访问编号状态目录，不得迁移身份，不共享 Daemon 的写入权限。

- Windows 位于 `%LOCALAPPDATA%\LanLink\desktop\preferences`，Linux 位于 `${XDG_STATE_HOME:-$HOME/.local/state}/lanlink/desktop/preferences`。
- 只有明确点击保存才写入。直接启动、切换通知、收发、关窗和退出均不自动保存。既有通知开关可在本次运行中临时变更。保存失败保留运行时选择并明确提示。
- 设置分类导航和其他编辑界面留待 04B。04A 读取并应用主题、字号及通知。昵称、设备显示名、网卡提示及日志偏好只作模型校验和往返，不对外发布、不改变已运行的日志和通信。现有日志环境变量继续生效。
- 不序列化正文、草稿、剪贴板、聊天记录、对端表、订阅状态、授权、IP、网卡编号、身份或持久编号。读入任何配置都不能启用发现、启动 Daemon、订阅或发送。网卡提示仅供后续人工对照，操作时仍须重新枚举并明确确认。

## 2. 文件契约

UTF-8 JSON 对象，最多 16 KiB。version 必填且只能是整数 1。其余缺项取安全默认值。拒绝未知或重复字段、错误类型、截断、越界和不支持的版本。整份验证通过后才使用。字段仅保存本机偏好，请勿填写秘密。

| 字段 | 默认 | 限制 |
| --- | --- | --- |
| nickname、device_alias | 空串 | 本机昵称和设备显示名，各最多 64 个 Unicode 字符 |
| interface_hint | 空串 | 网卡描述，最多 128 个字符，仅提示 |
| theme | light | light、dark、system |
| font_size | null | 使用原字号，或 12～24 逻辑点的整数 |
| message_alerts | false | 布尔值，始终无正文预览 |
| log_level | null | 可选 trace、debug、info、warn、error、off |
| log_directory | null | 可选本机绝对目录，禁止上级跳转，不据此访问文件系统 |

文本拒绝控制字符、首尾空白及方向覆盖字符。遵循 [Serde 字段策略](https://serde.rs/container-attrs.html)，使用桌面锁文件中的 serde 1.0.230 和 serde_json 1.0.157（MIT 或 Apache-2.0），Linux 通过现有 libc 0.2.192 常量避免跟随链接和阻塞打开。无新协议。

## 3. 权限、异常与验收计划

- 复用现有本机权限函数，Linux 检查目录 0700、文件 0600、当前有效用户与单硬链接。Windows 使用受保护的当前用户 DACL 并核验打开的文件，拒绝重解析点。已有不合规对象保持原状，不自动放宽权限。
- 首次无文件时不报错。读取失败或版本异常时用安全默认值运行，原文件保留，阻止保存，人工修复后可重新加载。错误提示不包含原始路径、字段值或 JSON 解析详情。
- 显式保存使用单个后台工作槽，同目录排他创建临时文件，写入并同步后复查原始内容，再执行 [rename](https://doc.rust-lang.org/std/fs/fn.rename.html)。不先删除原文件。外部修改导致冲突时不主动覆盖。单实例锁协调正常桌面写入，外部编辑器不参与此锁，复查不提供跨程序事务，也不保证突然断电零丢失。
- 双平台覆盖默认值、Unicode、边界、畸形输入、权限、冲突、写失败、恢复与通知保存。Ubuntu 延续无托盘实际 Release、私有托盘及文本隔离回归。PR 产品和 Desktop 门禁通过后合并，另查独立 Main。实机继续暂缓。

## 4. 使用与恢复

普通启动桌面端，切换 New message alerts 后立即影响本次运行。要跨启动保留，请点击 Save preferences 并等待 Preferences saved。保存中不允许发起第二次保存。正常退出前会等待已请求的保存结束。旧版仅本次运行有效的说明以本节为准。配置不会将文本状态从关闭改为开启。

以下是仅包含已接入偏好的合法示例。字号为逻辑点，省略时保留 egui 的默认字号。跟随系统使用 `system`。

```json
{
  "version": 1,
  "theme": "light",
  "font_size": 16,
  "message_alerts": false
}
```

1. 文件缺失时直接使用默认值，不自动生成。需要创建首份文件时可直接点击 Save preferences。
2. 提示权限异常时，先检查目录、文件归属及是否为链接。不要放宽权限。校验失败不会尝试修改已有对象。
3. 文件损坏或版本更高时先备份原文件，再修复、使用兼容版本或将原文件移离该目录。点击 Reload preferences from disk 后重新加载，当前未保存的临时选择会被磁盘值取代。加载失败保留当前运行值，首次启动失败使用默认值。
4. 如果提示外部改动，先确认编辑器中的最新内容，再重新加载。遇到目录同步失败时，替换可能已经生效，先重新加载确认。应用不会把上次残留的临时文件当作有效配置。

## 5. 04A 自动化证据

[PR #175](https://github.com/valuetodays/lanlink/pull/175) 首轮 [Desktop #199](https://github.com/valuetodays/lanlink/actions/runs/52080307110) 在 rustfmt 检查发现两处换行差异。按输出调整目录同步和 Windows 权限断言后重新执行全部门禁。

修复提交 `ca8906604a210be3f96f33fbf597f1246e826aa7` 的 [PR 产品 #499](https://github.com/valuetodays/lanlink/actions/runs/52080404931) 和 [Desktop #200](https://github.com/valuetodays/lanlink/actions/runs/52080404960) 均通过。合并提交 `911384fd8b5bfad5f71226ed4be31aa90fbd8a3f` 的独立 [Main 产品 #500](https://github.com/valuetodays/lanlink/actions/runs/52081080810)、[Desktop #201](https://github.com/valuetodays/lanlink/actions/runs/52081080836) 均通过。

| Main 常规测试 | Windows Server 2022 | Ubuntu 22.04 |
| --- | --- | --- |
| Desktop | 106 passed / 0 ignored | 106 passed / 2 ignored |
| 04A 新增，计入 Desktop | 12/12 | 12/12 |
| CLI / Core / IPC client | 23 / 186 / 36 通过 | 23 / 187 / 32 通过 |
| Daemon | 68 passed / 3 ignored | 77 passed / 4 ignored |
| Network | 76 passed / 2 ignored | 70 passed / 2 ignored |

- [Windows 日志](https://github.com/valuetodays/lanlink/actions/runs/52081080836/job/161037737066) 和 [Ubuntu 日志](https://github.com/valuetodays/lanlink/actions/runs/52081080836/job/161037737476) 均执行 Desktop 的 fmt、locked Clippy、单元测试及 Release 构建。新增 4 项配置模型、5 项文件存取和 3 项运行会话测试，覆盖 egui 点击、重启读取、未知版本恢复、单工作槽、拒绝外部修改、注入替换失败后原内容保留及私有文件权限。Windows 验证继承目录 ACL 拒绝，Linux 验证符号链接和宽松权限拒绝。
- Ubuntu 的 `tools/desktop/verify_window.py` 在隔离 Xvfb 中分别以无文件、版本 9、版本 1 启动普通 Release，检查无隐式创建、文件内容保持、日志中无合成昵称，以及原有窗口恢复和重复启动。两个 ignored 专项独立执行通过，分别为私有 StatusNotifier 菜单与桌面文本隔离。桌面文本、CLI 隔离和正式前台双进程控制器分别耗时 2.970、4.021、6.176 秒。测试入口为专用 CI 账户下的 `python tools/desktop/verify_status.py`。
- 下一批为 Desktop 04B。先实现设置导航、偏好编辑、保存与取消，再接入日志和网卡选择等涉及运行状态的操作。系统路径实际体验、普通账户、跨设备收发和其余实机继续暂缓，P02 保留固定候选 #249，P02 与 P03 均未关闭。
