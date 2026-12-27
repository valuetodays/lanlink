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
