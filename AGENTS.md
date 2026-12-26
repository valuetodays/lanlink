# LanLink AI collaboration guide

本仓库兼顾产品、工程与网络学习。AI 代理应以可理解、可复现的增量交付为目标。

1. 修改前阅读 README.md、docs/00-project-objectives.md、docs/04-development-and-verification.md、docs/07-capability-matrix.md、docs/01-product-roadmap.md、docs/08-product-driven-research.md、docs/03-architecture.md、docs/09-phase-00-implementation-plan.md（P00 阶段）与当前任务相关实验 README。
2. 一次只实施用户指定的阶段子任务；先说明假设、涉及文件、验证方式，不提前生成后续功能。需要外部技术信息时查阅可靠规范/官方资料；依赖选型按需记录理由及证据，不预设 Tokio、Tauri 等。
3. 独立基础实验优先使用 Rust std::net 和标准库，展示关键 Socket 调用、数据流、异常、资源释放；不能隐藏学习所需的网络行为。
4. 写测试、运行实际可执行的检查；未执行注明原因。不得捏造抓包、耗时、成功率、测试结果或将计划标为 verified。
5. 实验完成后记录代码版本、执行命令、环境、正常及异常用例、证据、解释与结论；更新能力状态必须有实际证据。
6. 公开仓库不得提交真实网络原始抓包、秘密、内部主机映射、聊天或文件正文。只用合成数据和脱敏证据。安全测试只在授权隔离环境运行。
7. 保持实验与正式模块分离；核心不依赖 GUI；协议变更有版本、限制、测试和决策依据。
8. 明文实验不得被包装为安全产品；禁止静默协议降级，正式分发前完成安全验证。
9. 保留既有 LICENSE、用户修改和不相关文件，不做无关重构。发现冲突或无法验证，应报告并停止相关操作。
10. 优先提交可审查的小改动；描述已做事项、实际测试、尚未验证和下一步。

11. 产品功能与知识文档双路线并行；每个知识专题以 LanLink 的具体功能问题为研究背景，解释原理、实证与实现关联，并能独立阅读。缺少历史实验记录时标为未验证，不虚构证据。参照 docs/08-product-driven-research.md。
12. UI 框架尚未选定；优先开发便利度，按实测性能决策，不强制自绘，也不使用默认系统外观作为设计目标。监控和 UI 不耦合业务核心。

13. Windows 10/11 x64 与 Linux x64（Ubuntu 优先）为首批目标；macOS 后续支持，P00 起保留跨平台接口，不将某平台的 CI 结果推广到另一平台或真实 LAN。GUI 是主要且优先的产品入口，CLI 是调试/自动化/无桌面环境的正式核心辅助入口；Core / Daemon / CLI / Desktop 分层，平台差异隔离，CLI 与 GUI 不独占网络监听。
14. P00 起执行统一格式、严格 Clippy、构建、单元和集成测试；应用 workspace 提交 Cargo.lock，CI 不静默跳过失败。禁止业务代码使用省略块的条件控制流；异常输入不得导致 panic。具体工程规范以 P00 后续实施确认结果为准。
15. 产品交付优先，不重新安排基础网络课程作为前置条件。AI 查阅资料、设计、实现、测试、维护文档，维护者确认范围和关键设计并负责实机验收。以小 PR、实际 CI 证据、能力矩阵和阶段验收记录推进。

16. 文件日志是正式功能。统一日志接口，默认文件输出且可配置级别/路径、滚动和有界保留；禁止在 CLI 机器可读 stdout 中混入日志，禁止默认写入正文、密钥、完整路径等隐私。日志写入故障须可观察；自动化测试使用临时目录。复用 P00.03 的统一 Logger，见 docs/11-engineering-logging.md；不以日志记载聊天历史。

17. 测试分层及 fixture 见 docs/12-automated-testing.md；进程测试使用实际 binary、独立临时目录与有界等待，新增业务应有正常/边界/失败/回归用例；不以模拟网络代替真实 LAN 验证。

18. CI 与合并门禁见 docs/13-ci-quality-gate.md；两平台必需检查成功才合并，禁止绕过保护。main Ruleset #30209357 已通过实际红灯阻止验证，不改变保护设置。

19. 版本与产物追溯见 docs/14-build-provenance.md；保留 /version 单行契约，/buildinfo 记录编译时元数据，CI artifact 必须下载并校验后验收。不得将 PR 合成 merge SHA 或 PR 产物冒充 main 正式版本。

2026-12-26 当前下一步：P03.01A/B、P03.02A/B/C、P03.03A/B1/B2/C1/C2a/C2b/D1a/D1b/D1c 已通过双平台产品及适用 Desktop CI；C2b [PR #119](https://github.com/valuetodays/lanlink/pull/119)、main 产品 CI #348/Desktop CI #62，证据见 [P03 文本消息实施计划](docs/26-phase-03-implementation-plan.md) §22。D1a [PR #120](https://github.com/valuetodays/lanlink/pull/120)、main 产品 #351/Desktop #65 已通过（§23）；D1b [PR #121](https://github.com/valuetodays/lanlink/pull/121)、main 产品 #355/Desktop #69 已通过（§24）；D1c [PR #122](https://github.com/valuetodays/lanlink/pull/122)、main 产品 #358/Desktop #72 已通过（§25）；D2a [PR #123](https://github.com/valuetodays/lanlink/pull/123)、main 产品 #361/Desktop #75 已通过（§26）；D2b [PR #124](https://github.com/valuetodays/lanlink/pull/124)、main 产品 #364/Desktop #78 已通过（§27）；D2c fixture [PR #125](https://github.com/valuetodays/lanlink/pull/125)、main 产品 #366/Desktop #80 已通过（§28），Windows 真实正例仍 blocked；E1 [PR #126](https://github.com/valuetodays/lanlink/pull/126)、main 产品 #368/Desktop #82 已通过（§29）；E2a [PR #127](https://github.com/valuetodays/lanlink/pull/127)、main 产品 #371/Desktop #85 已通过（§30）；E2b1 [PR #128](https://github.com/valuetodays/lanlink/pull/128)、main 产品 #375/Desktop #89 已通过（§31）；E2b2a [PR #129](https://github.com/valuetodays/lanlink/pull/129)、main 产品 #379/Desktop #93 已通过（§32）；E2b2b [PR #130](https://github.com/valuetodays/lanlink/pull/130)、main 产品 #382/Desktop #96 已通过（§33）；E3a1 [PR #131](https://github.com/valuetodays/lanlink/pull/131)、main 产品 #384/Desktop #98 已通过（§34）；E3a2 [PR #132](https://github.com/valuetodays/lanlink/pull/132)、main 产品 #386/Desktop #100 已通过（§35）；E3b1 [PR #133](https://github.com/valuetodays/lanlink/pull/133)、main 产品 #388/Desktop #102 已通过（§36）；E3b2 [PR #134](https://github.com/valuetodays/lanlink/pull/134)、main 产品 #391/Desktop #105 已通过（§37）；E3c1 [PR #135](https://github.com/valuetodays/lanlink/pull/135)、main 产品 #393/Desktop #107 已通过（§38）；E3c2a [PR #136](https://github.com/valuetodays/lanlink/pull/136) 独立 main 产品 #395 Ubuntu ACK 超时失败（§39）；修复 [PR #137](https://github.com/valuetodays/lanlink/pull/137)、main 产品 #397/Desktop #111 已通过（§40）；当前 E3c2b1 Linux 实际进程全部授权撤销，后续 E3c2b2 强制终止与持久编号跨进程恢复、E3 收尾
