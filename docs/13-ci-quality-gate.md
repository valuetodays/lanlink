# 13 · CI 与合并门禁（P00.05）

## 1. 工作流与质量检查

`.github/workflows/toolchain-baseline.yml` 在全部 PR、main push 和手工触发时执行，不用路径过滤跳过必需检查。保留稳定且唯一的 job 名：

| 必需状态检查 | Runner | Native target |
| --- | --- | --- |
| Toolchain (ubuntu-22.04) | ubuntu-22.04 | x86_64-unknown-linux-gnu |
| Toolchain (windows-2022) | windows-2022 | x86_64-pc-windows-msvc |

macOS 不纳入本阶段必需矩阵，后续有明确支持范围再增设检查。Windows Server runner 不等于 Win10/11 实机。

固定 Rust 1.100.1；安装并核对 toolchain/host、编译运行探测程序；locked metadata、fmt、Clippy 所有 warnings 为 error、all-targets/all-features locked check/test、debug CLI smoke、locked Release 编译、执行实际 Release binary 的 /help、/version、未实现命令退出 2，核对 Cargo.lock 未改变。每个 job 15 分钟上限；分别记录开始、结束、耗时、退出码。两个平台均执行，即使某端失败也保留另一端结果；不使用 continue-on-error。

权限 contents: read 与 actions: read（仅用于本次归档的官方 REST 下载），checkout 不持久化凭据，不使用 pull_request_target。官方 checkout/cache v5（Node.js 24）固定到 CI #18 实际下载的完整提交 SHA，升级须重新验证。缓存仅 Cargo registry index/cache 下载数据，key 包含 native target、rust-toolchain.toml 和 Cargo.lock 的 hash；无 fallback、不缓存 target、凭据或发布文件，cache miss 仍按 Cargo.lock 构建。P00.06 在同一必需 job 内增加归档上传、重新下载、SHA-256 和实际运行验证，详见 [构建追溯](14-build-provenance.md)；不发布正式 Release。

## 2. main 分支保护

**当前状态：verified（2026-12-22）。** 维护者已建立新版 [Ruleset protect main](https://github.com/valuetodays/lanlink/rules/30209357)，通过 GitHub REST GET /repos/valuetodays/lanlink/rulesets/30209357 实际读取：enforcement=active，include refs/heads/main，bypass_actors=[]，current_user_can_bypass=never；deletion / non_fast_forward / pull_request（required_approving_review_count=0，allowed_merge_methods merge/squash/rebase）/ required_status_checks（strict=true，integration_id=15368，精确 Ubuntu/Windows job 名）。经典保护接口返回 403，不影响 Ruleset 的独立读证。main protected=true。

非 draft [PR #8](https://github.com/valuetodays/lanlink/pull/8) head 7ba61939372fe5433d022a23e97eba03c5b27624、base ecf3d0230812b0b49e5491a9aee9910038ce7789；[CI #22](https://github.com/valuetodays/lanlink/actions/runs/51036233807) 两端 controlled_ruleset_probe 断言失败，exit=101。CI 完成后 GET /pulls/8 返回 state=open, draft=false, mergeable=true（无冲突）, mergeable_state=blocked, merged=false；证明服务端实际拒绝合并状态，不发起危险合并请求。已关闭未合并 PR，移除探针文件，main 未受影响。成功 PR 仍须核对 head SHA 与两端 CI、squash merge、main push CI。

## 3. 实际 CI 证据（2026-12-22）

- [PR #7](https://github.com/valuetodays/lanlink/pull/7) 临时 draft head dea57f22f657b4e8c5630bb03f2394c7510cc45e，[CI #17](https://github.com/valuetodays/lanlink/actions/runs/51031287708)：两端全量测试及 Release 构建、实际 CLI 正常，随后受控 Release 版本断言失败，退出 1；明确不是仓库级强制阻止证据。临时断言已删除。旧 v4 Node.js 20 弃用警告促成 v5 更新。
- [CI #18](https://github.com/valuetodays/lanlink/actions/runs/51031526202) head 5a8368447428c4bb3fe4f20a2e9f88fed0bb06fe：两端 v5、无 cache 命中也完整构建，成功保存各自 cache，测试 19/20 通过，Release 运行成功。

| Runner | 测试通过/失败 | Release 编译 | Workspace 检查开始/结束 UTC | 总耗时 |
| --- | --- | --- | --- | --- |
| Windows Server 2022 | 19/0 | 3.99 s | 10:15:33 → 10:15:49 | 16 s |
| Ubuntu 22.04 | 20/0 | 2.57 s | 10:15:25 → 10:15:34 | 9 s |

最终固定 SHA 后 [CI #20](https://github.com/valuetodays/lanlink/actions/runs/51031937585) 与 main [CI #21](https://github.com/valuetodays/lanlink/actions/runs/51032179003) 全绿，实际 Ruleset/红灯阻止证据见第 2 节。

## 4. 参考

- https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches
- https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/managing-a-branch-protection-rule
- https://docs.github.com/en/actions/concepts/workflows-and-actions/dependency-caching
- https://docs.github.com/en/actions/reference/security/secure-use
- https://github.com/actions/checkout
- https://github.com/actions/cache

## 5. 归档下载稳定性修复（P01.03A 后，2026-12-22）

[main CI #58](https://github.com/valuetodays/lanlink/actions/runs/51077832238) 对 commit `68826cd8764edc29ed4bee5f95d18f313ad111bb` 的 Ubuntu job 成功；Windows 三次尝试均通过工作区检查、编译与上传，但立即按名称下载报 Artifact not found。完成后 REST 列表确认三个 Windows ZIP 均存在（ID 17554023353 / 17556235275 / 17553729117，未过期），表明归档查询可见性存在时序风险，不证明此前 main 的 Windows 下载执行成功。详情见 [PR #18](https://github.com/valuetodays/lanlink/pull/18) 验收评论。

修复仅涉及 CI 与文档：上传 Action 保留固定 SHA，下载改用官方 REST 精确 artifact ID / ZIP 摘要；6 次有界尝试，间隔 5s，每个 curl 调用 15s 上限，外层步骤 5 分钟。仅重试 404/408/429/指定 5xx 和明确的临时传输错误；身份错误、异常 ZIP、摘要不一致、重试耗尽直接失败。Python/curl 为 CI runner 工具，无产品 Rust 依赖。新增下载器回归测试为必需 job 的一部分。actions: read 为 GitHub job token 最小额外权限，无写权限；令牌仅认证 API 请求，不发送至签名存储 URL；不记录令牌、签名 URL 或 HTTP 正文。继续禁止 continue-on-error、回退本地构建产物、跳过 SHA-256 或改变 Ruleset/job 名。

本机 Python 3.12.16 实测 8/8 单元测试通过（404 后恢复、传输失败清理重试、预算耗尽、非重试错误/不安全 URL、令牌隔离、ZIP 摘要及未知路径拒绝、合法解压），Python 编译及 YAML 解析成功。真实 PR/main 双平台 CI 为最终验收，尚未执行时不标通过。

### 实际修复验收

[PR #19](https://github.com/valuetodays/lanlink/pull/19) 代码 head `7905277827d6a95e5b3161c8aca959af5a74b129`，[CI #59](https://github.com/valuetodays/lanlink/actions/runs/51081443089) 两个必需 job 成功，8/8 下载器用例均通过。真实下载日志（不是模拟）：

| Runner | artifact ID | 首次尝试 | 成功尝试 | 下载耗时 | ZIP bytes | SHA-256/来源/下载二进制执行 |
| --- | --- | --- | --- | --- | ---: | --- |
| Ubuntu 22.04 | 17555882568 | HTTP 404 | 2 | 6.250s | 2371540 | PASS |
| Windows Server 2022 | 17556757924 | curl exit=28 | 2 | 17.891s | 274065 | PASS |

真实恢复说明有界重试有效；不能保证未来所有 GitHub 服务异常均能恢复。超出预算仍失败。最终文档提交与新 main 验收见 PR #19 评论，不将历史 #58 的失败标为通过。
