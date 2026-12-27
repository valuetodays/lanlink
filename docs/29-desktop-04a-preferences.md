# 29 · Desktop 04A 本地偏好与安全保存

基线为 [PR #174](https://github.com/valuetodays/lanlink/pull/174) 合并提交 `d613296d275c5b5d61be9b080b354e4abcae2714`，Main 产品 #497，最近一次 Desktop #198。依据 [Desktop 功能表](25-parallel-development-and-desktop-plan.md)、[顺序 §1](27-desktop-06a-conversation.md)、[主窗口与单实例](28-desktop-02d-window.md)。以下为设计，实际结果单独记录。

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
