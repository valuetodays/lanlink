# 28 · Desktop 02D 主窗口、单实例与托盘

基线为 [PR #172](https://github.com/valuetodays/lanlink/pull/172) 后的 `d1111498733a461b77a32a60262dc37f26240814`。沿用 [Desktop 范围](25-parallel-development-and-desktop-plan.md) 和 [会话计划 §1](27-desktop-06a-conversation.md)。本批计划与实测分开记录，实机暂缓。

## 1. 02D1 单实例和窗口恢复

- 仅普通 GUI 启动参与互斥，同一本地账户的数据目录只允许一个主窗口。第二次启动只请求恢复，不启动新订阅、Daemon 或网络服务。退出和崩溃由系统释放文件锁，禁止根据 PID 或文件年龄强制解锁。锁被占用和读写错误要区分。
- 恢复指令只有“显示主窗口”，不接收外部参数。保留原退出确认，关闭桌面不停止 Daemon。状态、设备及订阅探针不占用 GUI 锁。
- 窗口记忆只保存正常窗口的逻辑宽高和可用的位置，拒绝异常值，屏幕缩小后限制在可见范围。最大化和最小化不覆盖最后的正常尺寸。合成测试覆盖缩放、无位置信息、异常数据、重复启动及退出后重新获得锁。
- 依据 [Rust File::try_lock](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock) 使用独立文件句柄。只在 Desktop 实现，保留 Core、IPC 及 Daemon 的接口和配置。

## 2. 02D2 托盘与菜单

- 首选现有 egui/eframe，考察 [tray-icon](https://docs.rs/tray-icon/) Windows 事件循环与 Linux StatusNotifierItem 支持。先在 GitHub Actions 临时目录评估依赖与锁文件增量，不改产品工作区，最终锁定版本后跑双平台门禁。
- 托盘应提供显示主窗口、最小化和退出入口。退出仍需用户确认。窗口维持可从任务栏或重复启动恢复的路径。不依赖桌面一定显示图标。不在托盘显示正文、设备名称或地址。事件合并有界，不能让托盘事件直接改变通信授权。
- 实际 Windows Shell、Ubuntu 桌面扩展、多屏、高 DPI 和前台激活留待集中实机验收。自动化记录平台、能力及失败路径，不把托盘对象创建视为用户已看见图标。

## 3. 02D 实现与使用边界

[研发 PR #173](https://github.com/valuetodays/lanlink/pull/173) 在 apps/desktop/src/shell 下实现进程互斥、窗口状态及托盘，复用原退出确认对话框。

- [Desktop #192](https://github.com/valuetodays/lanlink/actions/runs/52074417222) 在临时清单副本上用 Cargo 解析依赖。最终采用 [tray-icon 0.29.0](https://docs.rs/tray-icon/0.29.0/tray_icon/)（MIT 或 Apache-2.0），关闭默认功能，使用 ksni，锁文件增加 49 个包。Linux 通过 StatusNotifierItem 接入用户会话总线，无需引入 GTK 窗口循环。Windows 在 GUI 事件循环线程安装托盘。依赖评估代码已移除，仅更新 Desktop 工作区的清单和锁文件。分发前仍需复核全部依赖许可。
- 左键激活请求显示，菜单提供 Show LanLink、Minimize、Exit Desktop...。三个动作以有界位标记合并，显示和退出请求优先于最小化。退出请求先恢复窗口再弹框，不直接结束进程。点窗口关闭按钮可取消、最小化或确认退出。**最小化保留任务栏入口**。注册失败时提示用户，注册成功也不保证宿主显示图标。前台激活受窗口管理器限制。
- Windows 使用 `%LOCALAPPDATA%\LanLink\desktop`，Linux 使用 `${XDG_STATE_HOME:-$HOME/.local/state}/lanlink/desktop`。要求绝对路径，Linux 末级目录须由当前用户拥有、权限 0700。互斥范围是同一状态目录，更改环境或换用户可能对应不同实例。主进程持有 instance.lock 文件锁，重复启动只创建空 restore 目录，主进程每 250 毫秒检查并消耗。第二次启动成功表示已请求恢复，不能据此判断窗口已取得前台焦点。
- 正常退出时替换 window.v1，大小采用逻辑点。恢复时限制到当前显示器大小并为边框和任务栏预留空间。位置缺失或负坐标时交给系统定位，无法获取屏幕大小时使用默认窗口。只读取最多 129 字节，超过 128 字节或格式异常忽略。异常退出可能丢失最近尺寸。窗口记忆不保存正文、草稿、账号或授权信息。

## 4. 门禁与可复核证据

### 4.1 修复过程

- [Desktop #193](https://github.com/valuetodays/lanlink/actions/runs/52075024911) 双平台缩放测试期望错误。高 540 减去预留 80 及窗口 440 后允许的最大纵坐标为 20。增加两种高度的精确断言，分别验证限制到 20 和保持 25。
- [Desktop #194](https://github.com/valuetodays/lanlink/actions/runs/52075226788) 双平台 E0308。恢复线程克隆的 Context 遮蔽 GUI 引用，改用独立句柄。[Desktop #195](https://github.com/valuetodays/lanlink/actions/runs/52075415816) 两平台通过。
- 增加正式窗口测试后，[Desktop #196](https://github.com/valuetodays/lanlink/actions/runs/52076060070) Ubuntu 缺少 xwininfo。在工作流声明 x11-utils、dbus-daemon、python3-dbus 和 python3-gi，保留测试断言，重新执行全部检查。

### 4.2 最终结果

PR 提交 `ffa2ab7da41613080a2432bbc5197bc6f0c97638` 的 [产品 #494](https://github.com/valuetodays/lanlink/actions/runs/52076601984) 和 [Desktop #197](https://github.com/valuetodays/lanlink/actions/runs/52076602007) 均通过。合并提交 `8fff2baf27ca278989b531b9a4ab1aede34c06b9` 独立 [Main 产品 #495](https://github.com/valuetodays/lanlink/actions/runs/52077100967) 和 [Desktop #198](https://github.com/valuetodays/lanlink/actions/runs/52077100988) 均通过。

| Main 常规测试 | Windows Server 2022 | Ubuntu 22.04 |
| --- | --- | --- |
| Desktop | 94 passed / 0 ignored | 94 passed / 2 ignored |
| 02D 新增常规，已计入 Desktop | 7/7 | 7/7 |
| CLI / Core / IPC client | 23 / 186 / 36 通过 | 23 / 187 / 32 通过 |
| Daemon | 68 passed / 3 ignored | 77 passed / 4 ignored |
| Network | 76 passed / 2 ignored | 70 passed / 2 ignored |

双平台按 Desktop 工作流运行 fmt、locked Clippy、locked 测试和 Release 构建。进程测试入口为 `python tools/desktop/verify_status.py`，只适用于专用测试账户和隔离环境。

- [Windows 日志](https://github.com/valuetodays/lanlink/actions/runs/52077100988/job/161024911475) 与 [Ubuntu 日志](https://github.com/valuetodays/lanlink/actions/runs/52077100988/job/161024911625) 均覆盖跨进程互斥、恢复请求合并、强退后重新获得锁、退出确认与最小化、窗口状态读写及 100%、125%、150%、200% 合成缩放。子进程输出不额外累加到常规计数。
- Ubuntu 在无托盘服务的 Xvfb 启动两轮正式 Release，核对 713×493 尺寸、第二进程请求及原进程消耗标记、单一窗口和强退后重启。另通过私有 D-Bus 模拟宿主，验证实际注册、菜单内容以及三个点击事件到达。两项 Desktop ignored 专项（托盘、文本）均已独立通过。文本隔离控制器 3.024 秒，CLI 隔离 4.023 秒，前台 Release 双进程 6.331 秒。
- 不据此确认真实任务栏、Windows Shell、Ubuntu 桌面扩展、Wayland 激活、多屏位置或实机缩放。桌面测试进程强退不替代 P02.07B3。固定 P02 产品候选仍为 #249，P02、P03 均未关闭。下一步为 Desktop 04A 本地配置模型，沿用显式授权原则。
