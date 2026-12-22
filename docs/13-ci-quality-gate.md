# 13 · CI 与合并门禁（P00.05）

## 1. 工作流与质量检查

`.github/workflows/toolchain-baseline.yml` 在全部 PR、main push 和手工触发时执行，不用路径过滤跳过必需检查。保留稳定且唯一的 job 名：

| 必需状态检查 | Runner | Native target |
| --- | --- | --- |
| Toolchain (ubuntu-22.04) | ubuntu-22.04 | x86_64-unknown-linux-gnu |
| Toolchain (windows-2022) | windows-2022 | x86_64-pc-windows-msvc |

macOS 不纳入本阶段必需矩阵，后续有明确支持范围再增设检查。Windows Server runner 不等于 Win10/11 实机。

固定 Rust 1.100.1；安装并核对 toolchain/host、编译运行探测程序；locked metadata、fmt、Clippy 所有 warnings 为 error、all-targets/all-features locked check/test、debug CLI smoke、locked Release 编译、执行实际 Release binary 的 /help、/version、未实现命令退出 2，核对 Cargo.lock 未改变。每个 job 15 分钟上限；分别记录开始、结束、耗时、退出码。两个平台均执行，即使某端失败也保留另一端结果；不使用 continue-on-error。

权限仅 contents: read，checkout 不持久化凭据，不使用 pull_request_target。官方 checkout/cache v5（Node.js 24）固定到 CI #18 实际下载的完整提交 SHA，升级须重新验证。缓存仅 Cargo registry index/cache 下载数据，key 包含 native target、rust-toolchain.toml 和 Cargo.lock 的 hash；无 fallback、不缓存 target、凭据或发布文件，cache miss 仍按 Cargo.lock 构建。Release 产物归档与校验和由 P00.06 完成，本阶段不发布。

## 2. main 分支保护

**当前状态：仓库级保护配置及实际阻止合并未核实（blocked），CI 工作流部分已验证。** GitHub 连接器报告仓库 admin 权限，但没有读写保护规则的工具；gh 未认证；浏览器设置页未登录，无法查看。不能据此推断规则不存在。

维护者在 [Settings → Branches](https://github.com/valuetodays/lanlink/settings/branches) 检查现有规则（若使用 Rulesets 则检查 main 对应规则），保留既有更严格的约束，仅补充缺失项：

- 匹配 `main`，要求通过 PR 合并；当前单人项目建议不额外强制人工审批人数。
- Require status checks to pass before merging：`Toolchain (ubuntu-22.04)`、`Toolchain (windows-2022)`；如可选来源，选 GitHub Actions。
- Require branches to be up to date before merging；Do not allow bypassing the above settings（或 Ruleset 无 bypass）；禁止 force pushes/deletions。不要移除既有安全要求，不更改无关仓库设置。
- 保存后提供实际规则截图或已认证的只读规则输出；随后另开临时非 draft PR，触发受控失败，核实合并按钮/状态实际受必需检查阻止（不尝试绕过或冒险合并红灯代码），恢复后关闭验证 PR，记录证据。

所有正式 PR 仍严格核对 head SHA、两平台成功、squash merge、main push CI；此流程约定不等于服务端强制门禁，直到规则与负向阻止均核实后方可标记 P00.05 verified。

## 3. 实际 CI 证据（2026-12-22）

- [PR #7](https://github.com/valuetodays/lanlink/pull/7) 临时 draft head dea57f22f657b4e8c5630bb03f2394c7510cc45e，[CI #17](https://github.com/valuetodays/lanlink/actions/runs/51031287708)：两端全量测试及 Release 构建、实际 CLI 正常，随后受控 Release 版本断言失败，退出 1；明确不是仓库级强制阻止证据。临时断言已删除。旧 v4 Node.js 20 弃用警告促成 v5 更新。
- [CI #18](https://github.com/valuetodays/lanlink/actions/runs/51031526202) head 5a8368447428c4bb3fe4f20a2e9f88fed0bb06fe：两端 v5、无 cache 命中也完整构建，成功保存各自 cache，测试 19/20 通过，Release 运行成功。

| Runner | 测试通过/失败 | Release 编译 | Workspace 检查开始/结束 UTC | 总耗时 |
| --- | --- | --- | --- | --- |
| Windows Server 2022 | 19/0 | 3.99 s | 10:15:33 → 10:15:49 | 16 s |
| Ubuntu 22.04 | 20/0 | 2.57 s | 10:15:25 → 10:15:34 | 9 s |

最终固定 SHA 后的 CI 与合并后 main CI 记录在 PR #7。待补实际规则与红灯不可合并证据；不得据 CI 失败推定分支保护已生效。

## 4. 参考

- https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches
- https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/managing-a-branch-protection-rule
- https://docs.github.com/en/actions/concepts/workflows-and-actions/dependency-caching
- https://docs.github.com/en/actions/reference/security/secure-use
- https://github.com/actions/checkout
- https://github.com/actions/cache
