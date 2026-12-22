# 09 · P00 工程基础建设实施计划 V0.1

制定日期：2026-12-22
状态：in-progress；P00.01–.06 在 Windows/Linux CI 环境验证通过；P00.05 仓库级保护和红灯不可合并已验证；真实结果见各子任务证据。
前置：[项目目标](00-project-objectives.md)、[产品路线](01-product-roadmap.md)、[架构](03-architecture.md)、[验证规范](04-development-and-verification.md)。

## 1. 阶段目标

建立一个可持续研发的跨平台 Rust 工程：最小 Cargo Workspace、明确依赖方向、可重复构建、统一质量门禁、跨平台构建与测试、可追溯版本和阶段进度。先实现一个可运行的最小 CLI 工程骨架作为验证载体；不实现正式通信功能。

首批 Windows 10/11 x64、Linux x64（Ubuntu 优先）；macOS 后续正式支持，CI 可作为早期反馈，不宣称已实机验证。GUI、IPC、网络运行时、具体协议及数据存储均不在此阶段冻结。

## 2. 子任务与依赖

| ID | 任务 | 前置 | 交付物 | 状态 |
| --- | --- | --- | --- | --- |
| P00.01 | 工具链与平台基线 | 无 | Rust 版本/edition/target 决策、安装/核验命令、平台矩阵、工具链配置；[基线说明](10-toolchain-baseline.md) | verified（CI 工具链探测；实机 P00.07） |
| P00.02 | Cargo Workspace 与最小 CLI | .01 | workspace、core、CLI 骨架、Cargo.lock、目录/构建说明 | verified（Windows/Linux CI；实机 P00.07） |
| P00.03 | 编码规范、静态检查与文件日志 | .02 | fmt、Clippy、错误/依赖规范、共享文件日志基础、检查命令；[工程规范与日志](11-engineering-logging.md) | verified（Windows/Linux CI；实机 P00.07） |
| P00.04 | 自动化测试基础 | .02,.03 | core 单测、CLI 进程集成测试、合成数据/临时目录约定；[自动化测试规范](12-automated-testing.md) | verified（Windows/Linux CI；实机 P00.07） |
| P00.05 | 多平台 CI 与合并门禁 | .03,.04 | PR/push 工作流、平台矩阵及检查、失败验证、仓库门禁配置记录；[CI 与合并门禁](13-ci-quality-gate.md) | verified（CI、Ruleset 与实际阻止合并） |
| P00.06 | 版本与构建产物追溯 | .05 | debug/release 构建产物、版本信息、构建清单/校验和、trial/release 发布约定；[版本与产物](14-build-provenance.md) | verified（CI；实机 P00.07） |
| P00.07 | P00 综合验收与 P01 交接 | .01–.06 | CI 证据、实机记录、能力矩阵、遗留项及 P01 边界 | in-progress（[实机验收](15-phase-00-acceptance.md)；[P01 计划](16-phase-01-implementation-plan.md)） |

执行顺序按编号；只实施当前授权的子任务。所有必需验收完成才能标记 P00 verified。非必需的 macOS 实机验收单独记录，不阻塞首批目标。

## 3. 详细实施任务

### P00.01 工具链与平台基线

工作：
- 查阅 Rust/Cargo 官方资料与 GitHub Actions 可用 runner；记录查阅日期、依据及选型理由。
- 确认 stable Rust 确切版本、edition、最低支持 Rust 版本（如暂不承诺更低版本则明确）、Windows MSVC 和 Ubuntu GNU 构建目标、macOS 后续目标。
- 制定 Windows PowerShell / Ubuntu shell 安装与验证步骤；尽量单行命令，记录 rustc -Vv、cargo -V、rustup show、OS/架构与目标。
- 采用 rust-toolchain.toml 固定实际选择的工具链与 fmt/Clippy components；不预先编造版本号。明确构建工具链及系统依赖，应用运行时不要求安装 Rust。
- 记录维护者可用的 Windows 11 宿主、Windows 10 测试环境、Ubuntu 环境；CI runner 不等价于这三种目标机器。

验收：确切版本/目标和依据已记录；至少可用环境完成版本检测，缺失环境如实列出；P00.07 补足 Windows/Linux 实机运行证据。不得把编译目标可用视为 Windows 10 实机兼容。

### P00.02 Cargo Workspace 与最小 CLI

候选结构（按需创建，不批量生成空 crate）：

```text
lanlink/
  Cargo.toml
  Cargo.lock
  rust-toolchain.toml
  .gitignore
  crates/lanlink-core/
  apps/cli/
  docs/
  experiments/
```

工作：
- 创建 workspace 及统一 package 元信息、依赖约定；最小 core 库及名为 lanlink 的 CLI binary，CLI 依赖 core；core 不依赖 CLI、GUI、操作系统服务。
- 仅实现可验证的基础 help/version（含用户提出的 /help；也支持 --help 或 help，完整命令规范由 P01 定稿）与未知命令失败。不得让尚未实现的 sendtext 等返回成功，不启动网络监听。
- Cargo.lock 入库，忽略 target 和本地临时产物；保留 LICENSE、实验目录与既有文档。
- core/daemon/desktop 未来接口在架构文档描述；P01 才建立 daemon/IPC 的真实骨架，P06 再加入 GUI。不引入无用途的 Tokio、Tauri、数据库及 GUI 依赖。

验收：cargo metadata --locked、cargo check --workspace --locked、cargo run --locked --bin lanlink -- /help 与版本输出、未知命令非零退出均有实际结果；实验与产品 workspace 隔离。

P00.02 实施证据（2026-12-22）：PR #4 head ef63c68c7e1fa407efc215747de0317ec4b3175b，[CI #4](https://github.com/valuetodays/lanlink/actions/runs/51023188420)。最小 workspace 仅两个成员 lanlink-core、lanlink；无第三方依赖，Cargo.lock v4 通过 locked 校验。原有 .gitignore 已忽略 target/debug，未覆盖；experiments 保持独立。开发版本暂用 0.1.0-dev，P00.06 再确认完整版本和产物追踪规范。

| Runner | Core 单测 | CLI 集成测试 | 失败 | 验证步骤开始/结束（UTC） | 耗时 |
| --- | --- | --- | --- | --- | --- |
| Ubuntu 22.04 x64 | 1 | 6 | 0 | 09:32:53 → 09:32:54 | 1s |
| Windows Server 2022 x64 | 1 | 5 | 0 | 09:33:00 → 09:33:03 | 3s |

两平台 locked metadata、fmt、Clippy -D warnings、check、test、/help、/version、未实现 /sendtext 退出 2、lockfile 无改动均通过。Linux 额外测试非 Unicode 参数安全拒绝；Windows 没有执行该 Unix 专属用例。CI 日志输出 lanlink 0.1.0-dev。当前只有最小 CLI，不启动网络、不提供文件日志或 IPC；P00.03 才实现日志基础。Windows 10/11 与 Ubuntu 实机留 P00.07。

### P00.03 编码规范、静态检查与文件日志

工作：
- 实现统一文件日志基础（见架构文档），选型评估成熟 Rust 日志库；每个进程入口初始化，业务只使用统一日志接口。支持 UTF-8、等级和目录配置、按日期/大小滚动及保留清理、可观察的写入失败和退出 flush；CLI 机器输出不被日志污染。单独验证文件写入、过滤、轮转/保留、隐私和异常路径；P01 接入 Daemon，P06 接入 Desktop。
- Rust 默认格式规则优先，按需要增加明确配置；Clippy warnings 视为错误，新增例外必须范围最小、记录原因，不以全局 allow 消除告警。
- 明确 Result 错误传播、边界验证、日志隐私、资源释放、无无理由 unsafe；正常/异常用户输入不得 panic；业务条件控制流采用明确块结构，不用难读的压缩写法。
- 依赖遵循最小必要、许可证兼容和可维护性。版本升级有理由及回归测试。编写开发者可直接执行的检查命令，CI 复用同一标准。

验收（命令以 P00.01 确定的工具链实际通过为准）：
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo check --workspace --all-targets --locked
```
文件日志验收：真实临时文件内容、等级过滤、滚动及总量边界、正常退出 flush、不可写目录错误均有测试证据；默认不记录消息正文、密钥、完整文件路径。记录开始/结束时刻和耗时（自动化脚本及实验），检查失败返回非零；如果提供跨平台脚本，必须实际验证各运行环境，不隐式修改源文件。

P00.03 实施证据（2026-12-22）：PR #5 head 2671b17cc1bed320583fb45b2d60d079161c6842，[CI #8](https://github.com/valuetodays/lanlink/actions/runs/51025906507)。首次 [CI #7](https://github.com/valuetodays/lanlink/actions/runs/51025380278) Windows unused_mut、Ubuntu 轮转阈值测试失败；修复条件编译和确定性测试阈值，回填真实 Cargo.lock、恢复严格 locked/fmt 检查。未绕过失败。

| Runner | Core 单测 | CLI 集成 | 未通过 | 开始/结束（UTC） | 耗时 |
| --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 9 | 7 | 0 | 09:46:55 → 09:47:06 | 11 s |
| Ubuntu 22.04 | 9 | 8 | 0 | 09:46:45 → 09:46:52 | 7 s |

验证：fmt、Clippy -D warnings、locked metadata/check/test、真实 CLI、退出码及 Cargo.lock 无变更；UTC 日志/flush、等级与 OFF、按大小及日期轮转、过期清理、跨角色配额、无关文件保护、锁争用超时、非法标签/错误路径/超长记录/初始化后写失败；CLI 6 进程并发实际写入并验证行数、stdout 与隐私隔离。仅验证本地文件诊断基础，C24 后续需接入 Daemon/Desktop。真实磁盘满、断电、性能实测与实机验收仍未执行。设计及命令详见 [工程规范与文件日志](11-engineering-logging.md)。

### P00.04 自动化测试基础

工作：
- core 单元测试验证实际存在的纯逻辑；CLI 集成测试启动实际编译的 binary，检查 help/version、未知命令、stdout/stderr 和退出码。
- 测试使用合成数据、独立临时目录，不依赖公网、真实飞秋或生产账号；清理资源、避免固定端口和无限等待。
- 定义单元、进程级、本机 Socket、跨主机、人工 GUI 等测试分层；本阶段不伪造网络测试。
- 后续新增业务能力同步增加正常、边界、失败和回归用例；不以空测试或单纯编译通过代替功能验收。

验收：cargo test --workspace --all-targets --all-features --locked 实际通过，列出用例和数量；验证一个受控失败断言会使测试进程非零退出（临时验证，不提交故意失败测试）。

P00.04 实施证据（2026-12-22）：[PR #6](https://github.com/valuetodays/lanlink/pull/6) head 0cf6071d062cf380b420e46fa779a4c5dde8cbf6，[CI #13](https://github.com/valuetodays/lanlink/actions/runs/51027690653) 两个平台完成 fmt、Clippy、locked check、测试清单、全量测试、CLI smoke 与 lockfile 无变更检查。

| Runner | Core 单测 | CLI 单测 | CLI 进程集成 | 失败/忽略 | 开始/结束（UTC） | 耗时 |
| --- | --- | --- | --- | --- | --- | --- |
| Windows Server 2022 | 9 | 2 | 8 | 0/0 | 09:56:04 → 09:56:14 | 10 s |
| Ubuntu 22.04 | 9 | 2 | 9 | 0/0 | 09:55:55 → 09:56:01 | 6 s |

[CI #11](https://github.com/valuetodays/lanlink/actions/runs/51027269289) 两处 rustfmt 差异已修正；[CI #12](https://github.com/valuetodays/lanlink/actions/runs/51027460452) head ae92e1efe896421e49f669eff75e17bf3d4ad815，临时 controlled_assertion_failure 实际触发断言失败，两平台退出码均为 101（其他 19/20 用例通过），该测试文件已删除，不进入 main。完整用例名及运行结果见 CI #13 日志。CLI fixture 使用临时文件捕获 stdout/stderr、默认 10 秒期限和直接子进程回收，250 ms 人工挂起用例验证超时；不承诺任意进程树或强制终止测试后清理。CI job 15 分钟兜底。无新依赖、无正式网络/IPC 能力；跨主机、GUI、长驻进程测试留对应阶段。最终文档提交后的 CI 与 main CI 见 PR 合并记录。

### P00.05 多平台 CI 与合并门禁

工作：
- 配置 GitHub Actions 在 PR 和 main push 执行检查，固定关键工具链，使用最小 workflow 权限；缓存以工具链与 lockfile 区分平台（不依赖缓存正确性）。
- Windows x64、Ubuntu x64 为必需 checks；macOS 可作为明确标记的早期兼容检查。其是否作为必需门禁在 P00.05 根据可用 runner 确认，不用 continue-on-error 隐藏必需检查。
- 验证 fmt、Clippy、locked check、测试和 release 构建；确保命令失败能够使相应 job/门禁失败，PR 触发不被 path filter 意外跳过。
- 确认 main 的保护/规则集所需权限、稳定检查名与合并策略；有授权且支持时设置必需检查，不绕过保护。无法配置则记录阻塞并请维护者操作。
- 采用小 PR，核对 head SHA 与实际 CI，成功后方可合并；合并后核对 main push CI。保留失败日志，不虚报通过。

验收：真实 PR CI 对应同一 head SHA，Windows/Linux 必需检查绿色；用临时未合并分支触发受控失败，确认不应被合并并恢复，提交证据；macOS 与仓库保护状态独立记录。

P00.05 实施证据（2026-12-22）：[PR #7](https://github.com/valuetodays/lanlink/pull/7)；[CI #17](https://github.com/valuetodays/lanlink/actions/runs/51031287708) 在两端正常测试和 Release 构建运行后执行临时错误版本断言，退出 1；已恢复。[CI #18](https://github.com/valuetodays/lanlink/actions/runs/51031526202) 双平台成功（Windows 19/19，Ubuntu 20/20；Release 编译 3.99s/2.57s；workspace 检查 16s/9s），cache miss 仍构建并保存缓存。升级官方 checkout/cache v5 并固定实际运行 SHA。保留稳定 job 名 Toolchain (ubuntu-22.04) 与 Toolchain (windows-2022)，macOS 暂不纳入必需检查；未发布产物。最终 head 与 main CI 见 PR 记录。

仓库设置：维护者已配置 [Ruleset #30209357](https://github.com/valuetodays/lanlink/rules/30209357)，实际 REST 读取 active、main 精确匹配、两个必需 checks、strict=true、bypass_actors=[]、current_user_can_bypass=never、要求 PR、禁止删除和强推。非 draft [PR #8](https://github.com/valuetodays/lanlink/pull/8) head 7ba61939372fe5433d022a23e97eba03c5b27624，[CI #22](https://github.com/valuetodays/lanlink/actions/runs/51036233807) 双端断言失败 exit 101 后实际 API mergeable_state=blocked（mergeable=true 无冲突，draft=false，merged=false）。已关闭未合并并删除临时测试；不尝试合并红灯。见 [CI 与合并门禁](13-ci-quality-gate.md)。P00.05 verified。

### P00.06 版本与构建产物追溯

工作：
- 确定应用版本、Git commit、tag（无 tag 时明确）、构建平台和架构的记录规范；版本输出可用于诊断。初始版本及 trial/release tag 语法待此任务决策，最终首版候选 v0.1.0。
- 在已确认的 Windows/Linux target 上执行 cargo build --release --locked；CI 编译产物按平台区分、记录 commit、SHA-256、文件大小、构建命令与工具链。
- 确定 release artifact/CI 保留约定；本阶段只产生可验证的试验构建产物，不发布正式版本，不承诺安装包或资源阈值。
- 最小 CLI 产物在对应平台启动并获取 help/version，记录无 Rust 工具链的运行验证（适用真实测试机）；不声称网络功能或性能达标。

验收：两个首批平台 release 编译、产物可下载与校验、版本可以关联实际 commit；实机运行不足留给 P00.07 检查。

P00.06 实施证据（2026-12-22）：[PR #10](https://github.com/valuetodays/lanlink/pull/10) head 587fc65eeab54d4dfa242896c83ff654f8a2c469，[CI #25](https://github.com/valuetodays/lanlink/actions/runs/51037345851) 实际 checkout 4dd51b5b009d00f58bafb5f3ee42b1f61d4523ea（PR merge SHA）。Windows 21/21、Ubuntu 22/22；Debug/Release 分平台归档（Windows 369152/204800 bytes、Ubuntu 5931552/524456 bytes），Windows artifact 17538250954、Ubuntu 17537663936，实际下载后全部 6 文件 SHA-256 校验及 Release /help /version /buildinfo 均通过。/version 保持原契约，/buildinfo 为编译时元数据，startup 日志补充构建信息。约定 trial tag v-trial-YYYYMMDD-N、正式 tag vMAJOR.MINOR.PATCH；本阶段不创建 tag 或 Release。最终 head 与 main CI/产物见 PR #10 记录；实机验收 P00.07。

### P00.07 综合验收与 P01 交接

工作：
- 检查 P00.01–.06 必需任务及证据；验证 Windows 10、Windows 11、Ubuntu 实际二进制执行（注明系统版本、架构、运行依赖；无 Rust 的机器优先）。
- 核查 main HEAD、最新 CI、实际产物和版本信息；检查不存在任何虚假实现或无关依赖。
- 更新能力 C19、阶段状态与证据链接，记录未验证平台/环境、缺陷、决策、下一步；不更新尚无证据的通信能力。
- 准备 P01 详细实施任务：Daemon 生命周期、IPC、本地权限、CLI 接收模型、合成事件测试。不得在 P00 提前实现它们。

P00.07 执行入口：[验收脚本及候选](15-phase-00-acceptance.md)，[P01 详细计划](16-phase-01-implementation-plan.md)。Windows 10/11 与 Ubuntu 实机结果仍待维护者执行。

## 4. P00 完成判定

- [ ] P00.01–.06 的必需工作和验收全部有证据。
- [ ] Windows/Linux 最小 CLI 真实运行并验证 help/version/错误退出。
- [ ] 统一 fmt、Clippy、测试和构建命令可复现；main CI 和必需检查门禁有效。
- [ ] 可追溯的 Windows/Linux release 构建产物与校验和。
- [ ] 平台差异不泄漏到核心接口，未引入未确认的大型依赖。
- [ ] 更新能力矩阵、真实证据、遗留事项与 P01 交接文档。

如必需环境或权限不可用，写 blocked，说明原因及后续操作；不能用 macOS、CI 或其他平台的结果替代 Windows 10/11 与 Ubuntu 实机。用户只需在阶段末集中实机验证及做必要的产品/仓库设置决策。

## 5. 非目标

不开发局域网设备发现、真正的消息/图片/文件收发、Daemon/IPC 服务、GUI、持久化、监控端点或自有协议。不要求基础网络实验先全部完成。不锁定未来的运行时、IPC 库或 GUI 框架。

P00.01 证据：[基线说明](10-toolchain-baseline.md) 与 [CI #1](https://github.com/valuetodays/lanlink/actions/runs/51020517163)，两端编译执行探测成功。下一步：P00.07。实际执行后在本文件逐项更新状态、commit、CI/证据路径及未验证内容。
