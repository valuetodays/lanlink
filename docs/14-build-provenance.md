# 14 · 版本与构建产物追溯（P00.06）

## 1. 版本契约

Workspace package version 仍为 0.1.0-dev，不代表正式发布。保留稳定的 lanlink /version 单行产品与版本输出。新增 lanlink /buildinfo（buildinfo、--build-info 同义），按固定顺序输出 product/version/git_commit/git_tag/target/profile，每行 key=value。编译时写入而非读取运行时环境；Cargo build.rs 提供 TARGET、PROFILE，CI 验证实际 checkout HEAD == GITHUB_SHA 后注入完整 Git commit。未关联发布 tag 的 PR/main 构建标记 none；本地未提供构建元数据时为 unknown，不能冒充 CI 可追溯产物。不自动推断脏工作树或本地 tag。启动日志 event=started 增加 commit/tag/target/profile；不包含工作目录、环境凭据或内容。版本信息是可追溯标识，不是签名或防篡改证明。

后续试用 tag：v-trial-YYYYMMDD-N（日期按 Asia/Shanghai，N 从 1 递增）；正式 tag：vMAJOR.MINOR.PATCH，SemVer，首版候选 v0.1.0；正式发布时 package version 与 tag 一致。未来 tag 工作流需校验 tag 格式和实际指向 commit 并注入 tag；P00.06 不创建 tag、不发布 Release、不承诺发布功能日期。

## 2. 构建与归档

PR / main native Windows MSVC x64 与 Ubuntu GNU x64 均运行 locked debug 和 release build，并测试实际 binary。沿用 P00.05 稳定必需 job 名及权限。PR checkout 的 GITHUB_SHA 是合成 merge commit，清单另记 PR head；只有 main push artifact 作为当前主线实机候选。名称 lanlink-<target>-<checkout SHA>-<run attempt>，保留 30 天（仓库上限约束），仅 Actions artifact，不是正式发行包。

P00.06 历史 native artifact（schema 1）包含：

- debug/lanlink[.exe] 和 release/lanlink[.exe]，各自 build-info.txt。
- BUILD-MANIFEST.txt：实际 commit、tag、PR head、版本、target、runner、run ID/attempt、构建命令、文件字节大小、rustc -Vv 和 cargo -V。
- SHA256SUMS：两个 binary、两个 build-info、manifest、LICENSE 的 SHA-256。
- LICENSE。

P00.06 历史 CI 上传后通过 GitHub 官方 REST 按上传步骤返回的唯一 artifact ID 下载 ZIP（详见 [归档稳定性修复](13-ci-quality-gate.md#5-归档下载稳定性修复p0103a-后2026-12-22)）。先对照上传步骤的 ZIP SHA-256 摘要，严格限定 7 个归档文件，解压后将 BUILD-MANIFEST.txt 与 SHA256SUMS 和当次构建原件逐字节比较、核对 run ID/attempt，并执行 SHA256SUMS 校验，再执行下载的 Release /help、/version、/buildinfo，核对实际 commit、target、profile 和原 build-info 文件。upload v6 的 Node 24 实际 tag commit 已从官方仓库读取并固定；保留历史 download v7 验收证据，新方案不依赖自建发布服务或名称查询。官方 API：https://docs.github.com/en/rest/actions/artifacts#download-an-artifact 。

## 3. 开发者与实机验收

在 Actions 对应成功的 main run 底部 Artifacts 下载对应 target，解压到单独目录。Windows PowerShell（在解压根目录逐行执行）：

```powershell
Get-FileHash .\release\lanlink.exe -Algorithm SHA256
Get-Content SHA256SUMS
.\release\lanlink.exe /version
.\release\lanlink.exe /buildinfo
.\release\lanlink.exe /help
```

逐一比对 release/lanlink.exe 的摘要和清单；Ubuntu：

```bash
sha256sum --check SHA256SUMS
chmod +x release/lanlink
./release/lanlink /version
./release/lanlink /buildinfo
./release/lanlink /help
```

Actions ZIP 不保留 executable bit，Linux 需 chmod。测试机器不需要安装 Rust 才能执行现有 native binary，但依赖 OS/运行时兼容性；Windows 10/11、实际 Ubuntu 与无 Rust 实机验证属于 P00.07。尚无正式安装包、签名、macOS、网络功能或可重复字节构建承诺。仅从 GitHub 官方 CI 可信运行下载，SHA-256 用于完整性比对。

## 4. 依据

- https://doc.rust-lang.org/cargo/reference/build-scripts.html
- https://docs.github.com/en/actions/tutorials/store-and-share-data
- https://docs.github.com/en/actions/reference/workflows-and-actions/variables
- https://github.com/actions/upload-artifact
- https://github.com/actions/download-artifact

## 5. 验收证据（2026-12-22）

[PR #10](https://github.com/valuetodays/lanlink/pull/10) head 587fc65eeab54d4dfa242896c83ff654f8a2c469，[CI #25](https://github.com/valuetodays/lanlink/actions/runs/51037345851) 实际 checkout 4dd51b5b009d00f58bafb5f3ee42b1f61d4523ea（PR 合成 merge SHA），两平台 21/22 项测试通过；归档上传、下载、全部 6 个文件 SHA-256 校验、下载 Release /help /version /buildinfo 实际运行均成功，metadata 对应 checkout。Artifact REST 列表确认未过期，保留至 2027-01-21 UTC。

| Runner | Debug bytes | Release bytes | ZIP bytes | Artifact ID | Workspace 检查 UTC/耗时 |
| --- | ---: | ---: | ---: | --- | --- |
| Windows Server 2022 | 369152 | 204800 | 272591 | 17538250954 | 10:44:58–10:45:15 / 17s |
| Ubuntu 22.04 | 5931552 | 524456 | 1827280 | 17537663936 | 10:44:51–10:45:01 / 10s |

以上为 PR 产物，不是正式发布或 main 候选；最终 head CI 与 main 产物 ID、校验结果记录在 PR #10 合并评论。Windows/Linux 实机（含无 Rust 环境）留 P00.07，不提前进行网络研发。


## 6. P01.05A 双 binary 归档（CI verified）

当前工作流采用 schema 2，与历史 P00.06 文件集合明确区分：

- debug/、release/ 各含 lanlink、lanlink-daemon（Windows .exe）和 build-info.txt、daemon-build-info.txt。
- BUILD-MANIFEST.txt 增加 artifact_schema=2、debug_daemon_size_bytes、release_daemon_size_bytes；SHA256SUMS 覆盖十文件，ZIP 严格十一文件。
- 原 artifact ID / ZIP digest / 证据校验保留，下载器不能接受缺少 Daemon 或 metadata 的旧归档。历史 P00.07 验收脚本仍可验证旧归档；新版额外校验完整文件集合。
- 下载后运行两个 profile 的两个 binary，核对各自 metadata；Release 实际 CLI start/status/stop 在下载目录执行。详见 [P01.05](21-phase-01-integration-verification.md)。
- Linux 实机对两个 binary chmod +x；Daemon `--build-info` 仅输出构建身份，不启动服务。

## 7. Desktop 04B6 构建信息

Desktop 是独立 Cargo 包。Settings → About 的复制请求及离线 `lanlink-desktop --build-info` 复用 §1 字段顺序。产品名和版本取自 apps/desktop/Cargo.toml，其余四项取自 Core 编译期常量。查询在创建窗口、托盘、日志和 IPC 前返回。

Desktop CI 在编译前核对 checkout HEAD 和 GITHUB_SHA。pull_request 的实际检出可为合成合并提交，不能用分支末次提交替代。分支构建注入 none，手动按标签运行时核对标签指向。两平台执行 Release 文件并逐行验证结果，见 [04B6 实测](30-desktop-04b-settings.md)。本批保留 §6 双程序归档，未将 Desktop 加入产品 ZIP，未创建发布标签或签名。

## 8. P03.05A4 独立 Desktop 配套归档

延续 §6 的产品 schema 2。Desktop 工作流另上传 `lanlink-desktop-<runner.os>-<checkout SHA>-<attempt>`，保留 30 天。每个系统按同一次 main push 的提交配套使用两个 ZIP。Desktop 只提供 Release，构建命令为 `cargo build --manifest-path apps/desktop/Cargo.toml --release --locked`，使用仓库固定的 Rust 与独立 Cargo.lock。产品仍按原工作流和根 Cargo.lock 构建。

- Desktop ZIP 仅含平台对应的 lanlink-desktop 或 lanlink-desktop.exe、build-info.txt、DESKTOP-MANIFEST.txt、LICENSE 和 SHA256SUMS。清单固定 schema 1，记录提交、工作流 run 和 attempt、触发事件、标签、版本、目标、profile 和命令。SHA256SUMS 覆盖其余四项。
- tools/desktop/candidate.py 复用 tools/ci/download_artifact.py 的下载流程。先核对上传步骤输出的 ZIP SHA-256，再检查文件集合、大小上限、内部校验和及预期身份，只写出白名单内的可执行文件，在独立目录运行 --build-info。禁止回退构建目录、解压任意路径或将下载凭据传给 binary。
- 仅使用核对通过的独立 main 产品和 Desktop 运行。两个 run ID 不同，两个 attempt 独立取值，提交、版本、目标及标签须相符。PR 合成提交只验证流程。归档过期或缺失时停止，不能用同名文件替代。允许离线保留原始 ZIP 并按固定摘要复验。
- 复核范围为源码、锁文件、工具链、命令、归档字节和报告，未验证跨主机重新构建字节完全一致。无签名、正式发布或 P02 候选变更。选择和测试证据见 [综合验收](31-phase-03-integrated-acceptance.md)。
