# 01B2A · 真实 Desktop 状态入口

状态：实现待 CI（主入口骨架，非发布候选）。基线 main `1b3ef235d6506171ca8ec6d3e22ca39f23179236`，Main GUI #4 与 Main 产品 #273 已成功。先暂用 egui/eframe 0.33.3 原型已验证的版本，Slint 保留备用，Qt 暂缓。没有最终框架或分发许可结论；后续完整核查依赖许可证与资源/IME/DPI。原始实验独立保留。

- 独立 apps/desktop workspace，复用已存在 lanlink-core、lanlink-ipc path dependency；不改变正式产品根 workspace 及锁、CLI、Daemon、协议、网络、CI #249 ZIP。
- 仅真实只读 Method::Status，既有 native 同用户校验及 3s connect + 5s frame budget；无 TCP 回退、无自动 Daemon 启动或停止、无网络监听。
- 初始自动查询一次，手动 Refresh。至多一个后台 worker + 容量一 channel。UI 每50ms 非阻塞 poll（仅在请求期间）；重复刷新禁止；不显示旧 Running 为当前。状态成功仅表示最后一次检查，未启用持续监控。明确区分 NOT_RUNNING、ACCESS_DENIED、TIMEOUT、INVALID_FRAME、UNSUPPORTED_VERSION 及其它失败；线程结束或启动失败不虚报成功。
- 在同一个后台 worker 使用已有统一 Logger Role::Desktop，固定事件 status_checked，无 peer、请求内容、路径；日志失败显示提示，非状态成功替代。关闭 GUI 不等待或停止 Daemon；进程退出可取消尚在途的只读请求，没有持久化或主动网络副作用。
- 暂用英文，设备列表/消息发送明确不可用；本增量无模拟设备。后续 01B2B/01B3 处理真实设备列表及刷新/状态事件，不提前开发消息功能。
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

预计首次构建数分钟，过程测试约10–30秒（未实测）；Windows 不执行 native smoke，Linux 需要与实验同样的图形依赖和 Xvfb。脚本拒绝未知现存 Daemon，仅清理自有进程，默认 discovery disabled，未访问实际 LAN。P02.07B3 保留原固定 #249 实机，普通账户、真实断链及飞秋兼容仍未验收。
