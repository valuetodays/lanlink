# 11 · 工程规范与文件日志（P00.03）

2026-12-22。当前范围仅通用日志基础及最小 CLI，不含真实网络、Daemon、Desktop 或聊天历史。

## 1. 代码与质量要求

- Rust 2024，固定工具链、Cargo.lock；禁止无理由 unsafe（现有 crate forbid unsafe_code）。
- cargo fmt 默认规则；CI 不修改源码。Clippy 所有 warnings 为 error；不全局 allow；平台特定代码各自验证。
- Rust 业务代码使用明确块结构、Result 处理可恢复失败、限制 IO 等待；不使用 panic/unwrap 处理外部输入。测试允许 expect/assert。
- 第三方依赖按必要性选用、固定版本、提交实际生成的 lockfile，记录许可证与用途。开发/实验脚本记录开始、结束和耗时，非零失败。
- 日志、错误、业务输出分开；不记录敏感内容，不把错误字符串中的私密路径直接输出。

仓库根目录逐条执行：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo check --workspace --all-targets --locked
cargo test --workspace --all-targets --all-features --locked
```

## 2. 选型

比较 flexi_logger 的 AgeOrSize + 单一 Cleanup 策略及重启时的日期边界、log4rs 的 trigger/roller 组合；当前需要同一日志目录内多进程协调、同时执行保留日期和总容量约束、写入失败可由 CLI 观测。选择显式 Result 的统一同步 Logger 接口、Rust std 文件 IO/文件锁和 time 0.3.55（MIT OR Apache-2.0，formatting）处理真实 UTC 日历、RFC3339 时间戳，不自行计算公历时间，也不预设网络运行时。该自研薄文件存储层需通过轮转、配额、过期、并发、失败测试；P07 再测高频性能，必要时可替换实现而不改变调用契约。

参考（2026-12-22 查询）：
- https://docs.rs/flexi_logger/latest/flexi_logger/enum.Criterion.html
- https://docs.rs/flexi_logger/latest/flexi_logger/enum.Cleanup.html
- https://docs.rs/log4rs/latest/log4rs/append/rolling_file/policy/compound/struct.CompoundPolicy.html
- https://doc.rust-lang.org/std/fs/struct.File.html
- https://docs.rs/time/0.3.55/time/

## 3. 配置契约

Desktop 04B4 增加了本机级别和目录偏好，两个同名环境设置各自优先，目录留空沿用下表默认值。自定义目录的权限和错误恢复见 [设置窗口 §5～6](30-desktop-04b-settings.md)。

| 环境变量 | 默认 | 规则 |
| --- | --- | --- |
| LANLINK_LOG_LEVEL | INFO | TRACE/DEBUG/INFO/WARN/ERROR/OFF（大小写不敏感） |
| LANLINK_LOG_DIR | 用户状态目录 | 显式绝对路径；Windows %LOCALAPPDATA%/LanLink/logs，Linux XDG_STATE_HOME/lanlink/logs 或 HOME/.local/state/lanlink/logs |
| LANLINK_LOG_MAX_FILE_BYTES | 10485760 | 正整数 |
| LANLINK_LOG_MAX_TOTAL_BYTES | 209715200 | 大于等于单文件上限；同一目录所有 LanLink 角色文件共享 |
| LANLINK_LOG_RETENTION_DAYS | 14 | 正整数；按 UTC 自然日 |

OFF 不创建日志目录。路径、额度非法或实际 IO 失败必须可见；当前最小 CLI 记录启动/完成/拒绝，初始化或写入失败返回 1，固定错误消息写 stderr，不暴露路径。命令本身的 stdout 不掺杂诊断日志；若最终写日志失败，已输出的结果不可撤回，以退出码为准。帮助/版本成功为 0，未知命令为 2。后续 Daemon/GUI 需要明确故障处理策略，不能直接等同 CLI 退出行为。

实例（PowerShell）：

```powershell
$env:LANLINK_LOG_DIR = "$env:TEMP\lanlink-logs"
$env:LANLINK_LOG_LEVEL = "DEBUG"
cargo run --locked --bin lanlink -- /version
Get-ChildItem $env:LANLINK_LOG_DIR
```

Ubuntu：

```bash
LANLINK_LOG_DIR=/tmp/lanlink-example-logs LANLINK_LOG_LEVEL=DEBUG cargo run --locked --bin lanlink -- /version
```

建议使用用户私有目录；不要把共享不受信目录、网络盘或生产敏感日志交给 logger。Windows 继承目录 ACL；Unix 新建目录/文件使用 0700/0600（现有目录权限不自动改变）。不自动上传。

## 4. 输出、滚动及边界

文件名 lanlink-cli-YYYY-MM-DD-00000000.log 等，role 取 cli/daemon/desktop，数字序号用于当天按大小滚动。日志记录 UTC RFC3339 时间（Z 表示 UTC）、级别、组件、角色、PID、版本、固定事件名、可选数字请求 ID、结果码、耗时；不存在聊天正文等自由文本字段。事件标签限制 ASCII 字母/数字/连字符/下划线并限制长度，避免换行注入。调用方不得将秘密或路径作为标签。CLI 暂未有 IPC 请求 ID，缺失字段用 -；P00.06 起 event=started 附带编译时 commit/tag/target/profile，其他记录格式不变；未注入元数据时 unknown，见 [构建追溯](14-build-provenance.md)。

- 每次写入在专用 .lanlink.lock 的跨进程独占锁保护下，先扫描匹配的当前/历史正式日志，再按 UTC 自然日过期清理，按日期/序号从旧到新清理以留出写入预算，然后按角色、日期和大小选文件。只操作严格匹配命名的普通文件，不清理无关文件及符号链接；角色共享总配额，其他非 LanLink 文件及零字节锁文件不计入上限。
- 当天单文件写前检查额度；单条超限返回错误；历史文件若原配置更大，不截断重写，仍受总量/保留策略清理。降低限额后下次实际记录时生效；OFF 或完全无日志时不运行清理线程。
- 同目录协作进程使用同样配置；不同进程以自己的配置执行清理，禁止混用策略而期待固定保留时间。锁等待上限 2 秒，超时返回错误，不无限等待。同步文件操作 + 每条 flush，正常退出没有应用缓冲待写；不承诺断电、崩溃、磁盘故障时所有日志持久化，不宣称 fsync。
- 当前每条记录扫描目录，适合初期低频诊断；高频吞吐与资源开销待 P07。不是适用于不可信目录的安全清理器；不防御其他不协作进程同时篡改日志目录或同名文件。

## 5. 验证及限制

自动化测试仅使用各自临时目录、合成固定标签；覆盖级别、时间格式、滚动、过期、跨角色配额、无关文件保留、非规范名字、非法标签、关闭日志、不可写目录、超大记录、锁争用超时及多个 CLI 进程并发。真正磁盘满/强制崩溃、macOS、P01 Daemon、P06 Desktop 实机尚未验证。

正式 CI 证据见 P00 计划。首次试验 CI #7 出现 Windows unused_mut 和 Ubuntu 滚动测试阈值未触发，已修正平台条件编译及测试参数；实际 Cargo.lock 从该 CI 生成内容回填，撤销临时自动格式化及 lockfile 生成步骤，后续使用 locked 只读检查。
