# 15 · P00.07 综合验收与交接

状态：in-progress；以下真实目标机结果尚未执行。不得用 CI runner 替代目标机。

## 1. 核查与验收候选

P00.01–.06 已有各子任务 CI 及规则集证据，详见 [P00 计划](09-phase-00-implementation-plan.md)。2026-12-22 核查 main HEAD b65ac386cadae61e81d40c0da8147d479596ef51，PR #10 squash 合并， [Main CI #27](https://github.com/valuetodays/lanlink/actions/runs/51038009961) 两必需 job 成功（下载、校验、运行 Release）。workspace 仅 core 与 CLI；直接第三方依赖只有 time 及其传递依赖；未实现网络/IPC/GUI。当前候选二进制版本 0.1.0-dev，非 Release/tag。

| 平台 | Artifact | ZIP 字节数 | 截止 UTC |
| --- | --- | ---: | --- |
| Windows x64 | [17539100782](https://github.com/valuetodays/lanlink/actions/runs/51038009961/artifacts/17539100782) | 272559 | 2027-01-21 |
| Ubuntu x64 | [17537309869](https://github.com/valuetodays/lanlink/actions/runs/51038009961/artifacts/17537309869) | 1827247 | 2027-01-21 |

## 2. 实机验收

下载对应官方 Actions artifact ZIP，解压到独立目录；脚本与解压目录并列或使用绝对路径。无需安装 Rust 或管理员权限，不修改系统 PATH，不访问网络，不访问用户既有日志；测试使用隔离临时目录，结束清理。Linux 只对解压后的 Release 赋执行权限。建议至少一台无 Rust 环境，脚本记录 rustc/cargo 是否在 PATH（不等同全盘确认未安装），无需卸载既有工具链。脚本通过新的 CI 在 Windows Server/Ubuntu runner 自测，但真实机证据独立。

Windows 10/11 x64：下载 [verify-windows.ps1](../tools/p00-07/verify-windows.ps1)，在包含脚本和解压目录 artifact 的目录使用 Windows PowerShell 5.1 或兼容环境，运行一条命令（若本地策略阻止脚本，按组织规则处理，不改变全局策略）：

```powershell
powershell.exe -NoProfile -File .\verify-windows.ps1 -ArtifactRoot .\artifact -ExpectedCommit b65ac386cadae61e81d40c0da8147d479596ef51 > p00-07-windows.txt; $LASTEXITCODE
```

Ubuntu x64：下载 [verify-linux.sh](../tools/p00-07/verify-linux.sh)，同样将解压目录命名为 artifact：

```bash
bash ./verify-linux.sh ./artifact b65ac386cadae61e81d40c0da8147d479596ef51 > p00-07-linux.txt 2>&1; echo "exit=$?"; cat p00-07-linux.txt
```

如果候选过期，重新选择成功 main run，核对完整 commit 与两个 artifact ID，按新 commit 参数验收。脚本固定 P00 最小 CLI 的开发版本及命令契约，不用于后续版本的功能验收。

## 3. 验收范围与证据

| 检查 | 预期 |
| --- | --- |
| OS、架构、Rust PATH 探测，Linux glibc | 记录环境（无 Rust 环境优先） |
| 六个 SHA256SUMS 文件、manifest 与实际 buildinfo | 全部匹配候选 SHA、平台 target、release profile |
| /help、/version、/buildinfo | exit 0，stderr 空 |
| 未实现的 /sendtext 合成参数 | exit 2，stdout 空，不回显输入 |
| 独立目录日志 | started/completed/rejected、构建 commit，合成正文不写入 |
| 路径不可作为日志目录 | exit 1，可识别 stderr |
| OFF 且日志目录无效 | exit 0，stdout 独立 |
| 报告 | UTC 开始、结束、耗时、退出码、PASS/FAIL |

脚本不测试真实 LAN、日常默认日志路径、强制断电、性能或完整 Windows 运行库清单。若不能启动，记录系统版本及缺失运行库/加载器错误；Linux glibc 版本是运行环境信息，不代表完整依赖清单。不要安装新运行库掩盖原始失败，先提供结果，按需排查。报告不主动输出用户名/主机名；分享前检查异常路径是否敏感。

| 目标机 | 结果 |
| --- | --- |
| Windows 10 x64 | 待执行 |
| Windows 11 x64 | 待执行 |
| Ubuntu x64 | 待执行 |

C19 保持 in-progress，C24 仍需 Daemon/Desktop 接入。macOS 非首批，不阻塞。返回三份实际报告后复核、记录结果；只有全部必需门槛满足才关闭 P00。如环境缺失，记录 blocked，不虚报通过。随后按 [P01 实施计划](16-phase-01-implementation-plan.md) 逐任务执行。
