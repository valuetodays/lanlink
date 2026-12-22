# 12 · 自动化测试规范（P00.04）

## 1. 测试分层

与 [工程验证层级](04-development-and-verification.md) 配合使用：

| 类型 | 目的 | 执行 |
| --- | --- | --- |
| 单元（V1） | 纯逻辑、编解码、状态、边界、错误传播 | 每次 PR；crate 内 `#[cfg(test)]` |
| 进程集成（V1） | 实际 CLI、退出码、stdout/stderr、文件副作用 | 每次 PR；`apps/cli/tests/` |
| 本机集成（V2） | 真实 loopback Socket/IPC、超时及资源释放 | 对应能力实现后，每次 PR |
| 双端/真实 LAN（V3/V4） | Windows/Linux、飞秋版本及真实设备互通 | 阶段验收；独立授权环境 |
| 性能/安全（V5） | 压力、故障、资源、恶意输入 | 专项验收，不混淆普通功能测试 |
| 人工产品验收（V6） | GUI、托盘、DPI、安装、升级 | 实机阶段验收 |

P00 只实现前两类；后续测试不得用 mock 通过证明真实 LAN 互通。

## 2. 用例与隔离

- 每个业务增量必须有适用的正常、边界、失败与回归用例，断言输出及真实状态；测试名描述行为，不用空测试充数。修缺陷时优先复现再修复。
- 仅用合成输入；单测优先传入参数、时钟和依赖，避免修改进程全局环境。进程测试只给子进程配置环境变量，使用实际编译的 binary。
- CLI fixture 位于 `apps/cli/tests/common/mod.rs`：PID、时间和计数构造独立临时目录，Drop 尽力清理；默认隔离日志、清除继承的配额配置，stdout/stderr 分别捕获到临时文件，stdin 关闭，默认子进程 10 秒期限；超时或测试 panic 时终止并回收直接子进程。并发进程各自独立捕获，按需明确共享日志目录。
- 捕获文件面向当前小输出 CLI；大流量/常驻 Daemon/进程树需要专门有界流式捕获、取消和进程树清理，P01 后按需实现。强制杀死测试进程或 OS IO 故障时不保证清理完成。CI job 15 分钟兜底。测试不得依赖公网、生产账号、真实联系人或固定端口；后续 loopback 绑定端口 0 并获取实际地址，用同步握手等待就绪，所有等待有截止时间。
- 单平台特有测试使用窄范围条件编译；注明平台差异，不忽略失败，不强制串行来掩盖竞态。

## 3. 执行命令

在 Windows PowerShell 或 Ubuntu shell 的仓库根目录分别运行：

```bash
cargo test --workspace --all-targets --all-features --locked -- --list
cargo test --workspace --all-targets --all-features --locked
cargo test -p lanlink --test cli --locked
cargo test -p lanlink-core --locked
```

第一条仅列出用例，不执行断言；第二条执行当前 workspace 全部 target 的测试，不替代未来 doctest（如新增文档示例，另执行 cargo test --doc --workspace --locked）。质量检查见 [工程规范](11-engineering-logging.md)。CI 记录 UTC 开始/结束/耗时及退出状态；非零不得被吞掉。跨主机和人工测试另行记录命令、环境、实际结果和失败原因。

## 4. 依据

- [Cargo test](https://doc.rust-lang.org/cargo/commands/cargo-test.html)：target 选择、实际 binary、测试参数。
- [Cargo targets](https://doc.rust-lang.org/cargo/reference/cargo-targets.html)：共享 integration test helper。
- [Rust Child](https://doc.rust-lang.org/std/process/struct.Child.html)：主动处理子进程等待、终止和回收。

P00.04 正式 CI 与受控失败断言证据记录在 [阶段计划](09-phase-00-implementation-plan.md)。
