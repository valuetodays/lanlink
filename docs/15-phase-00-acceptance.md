# 15 · P00.07 综合验收与交接

状态：verified（2026-12-22，Windows 10/11 x64 与 Ubuntu 24.04.4 LTS x64 目标机报告全部通过）。不得用 CI runner 替代目标机。

## 1. 核查与验收候选

P00.01–.06 已有各子任务 CI 及规则集证据，详见 [P00 计划](09-phase-00-implementation-plan.md)。2026-12-22 核查 main HEAD b65ac386cadae61e81d40c0da8147d479596ef51，PR #10 squash 合并， [Main CI #27](https://github.com/valuetodays/lanlink/actions/runs/51038009961) 两必需 job 成功（下载、校验、运行 Release）。workspace 仅 core 与 CLI；直接第三方依赖只有 time 及其传递依赖；未实现网络/IPC/GUI。当前候选二进制版本 0.1.0-dev，非 Release/tag。

| 平台 | Artifact | ZIP 字节数 | 截止 UTC |
| --- | --- | ---: | --- |
| Windows x64 | [17539100782](https://github.com/valuetodays/lanlink/actions/runs/51038009961/artifacts/17539100782) | 272559 | 2027-01-21 |
| Ubuntu x64 | [17537309869](https://github.com/valuetodays/lanlink/actions/runs/51038009961/artifacts/17537309869) | 1827247 | 2027-01-21 |

## 2. 实机验收

下载对应官方 Actions artifact ZIP，解压到独立目录；脚本与解压目录并列或使用绝对路径。无需安装 Rust 或管理员权限，不修改系统 PATH，不访问网络，不访问用户既有日志；测试使用隔离临时目录，结束清理。Linux 只对解压后的 Release 赋执行权限。建议至少一台无 Rust 环境，脚本记录 rustc/cargo 是否在 PATH（不等同全盘确认未安装），无需卸载既有工具链。脚本通过 [PR #11](https://github.com/valuetodays/lanlink/pull/11) 的 [CI #30](https://github.com/valuetodays/lanlink/actions/runs/51040640012) 与 main d2af940445106d256f77a4759b5442d207964d25 的 [CI #31](https://github.com/valuetodays/lanlink/actions/runs/51040871965) 在 Windows Server/Ubuntu runner 自测，但真实机证据独立。

Windows 10/11 x64：下载 [verify-windows.ps1](../tools/p00-07/verify-windows.ps1)，在包含脚本和解压目录 artifact 的目录使用 Windows PowerShell 5.1 或兼容环境，运行一条命令（若本地策略阻止脚本，按组织规则处理，不改变全局策略）：

```powershell
powershell.exe -NoProfile -File .\verify-windows.ps1 -ArtifactRoot .\artifact -ExpectedCommit b65ac386cadae61e81d40c0da8147d479596ef51 > p00-07-windows.txt
```

上述命令也可从 CMD 调用，不追加 PowerShell 专用的分号/退出码表达式；最终报告自带 exit。用户首次遇到下载脚本未签名的执行策略限制，按本机授权范围采用仅该 PowerShell 进程的 -ExecutionPolicy Bypass 后完成验收；不要求修改全局执行策略，不绕过组织强制策略。另一台在 CMD 传入分号导致 PositionalParameterNotFound，移除分号后通过。两项均为验收调用环境问题，不是 CLI 产品失败。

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

## 4. 维护者实机报告（2026-12-22）

三次运行均采用同一 main CI #27 候选 commit b65ac386cadae61e81d40c0da8147d479596ef51、0.1.0-dev、git_tag=none、Release profile，以及 PR #11 合并的验收脚本。来源为维护者实际返回的命令输出；以下为脱敏摘录，不记录账号、主机名或本地路径。

| 目标机 | 版本/架构 | rustc/cargo on PATH | UTC 开始 | UTC 结束 | 脚本耗时 | exit |
| --- | --- | --- | --- | --- | --- | --- |
| Windows 11 IoT Enterprise LTSC | 10.0.26100 / x64 | present/present | 12:11:07.2818744 | 12:11:08.4765377 | 1.194s | 0 |
| Windows 10 Enterprise LTSC | 10.0.17763 / x64 | not-on-PATH/not-on-PATH | 12:15:16.0391528 | 12:15:17.0038686 | 0.950s | 0 |
| Ubuntu Server 24.04.4 LTS（无图形界面） | x86_64 / glibc 2.39 | not-on-PATH/not-on-PATH | 12:20:13 | 12:20:13 | 0s（整数秒精度） | 0 |

| 报告检查 | Win11 | Win10 | Ubuntu |
| --- | --- | --- | --- |
| 六文件 SHA256（两个二进制、两个 build-info、manifest、LICENSE） | 6/6 | 6/6 | 6/6 |
| CLI and build provenance（目标平台、完整 commit、版本、release） | PASS | PASS | PASS |
| rejection, file logging, privacy（未实现命令 exit 2） | PASS | PASS | PASS |
| log failure and OFF（非法日志目录 exit 1；OFF exit 0） | PASS | PASS | PASS |
| P00.07 binary smoke | PASS | PASS | PASS |

Windows target=x86_64-pc-windows-msvc；Ubuntu target=x86_64-unknown-linux-gnu。Ubuntu 实际输出包含 Error: unsupported command or arguments. See lanlink /help. 和 Error: unable to initialize file logging.，是预期负例，脚本最终 exit=0。Windows 10 与 Ubuntu 确认无需 PATH 中 Rust/Cargo 即可执行，不宣称已全盘核实未装工具链。Ubuntu headless 作为正式 CLI 目标机，非桌面验收。耗时为整个 smoke 脚本单次测量，不是冷启动或性能指标；Linux 的 0s 是计时粒度限制。

P00.01–.06 的必需证据、CI 与仓库门禁、P00.07 三目标机结果、能力矩阵与 P01 交接均齐备。C19 verified；C24 CLI/核心部分已验证，整体仍 in-progress 直到 Daemon/Desktop 接入。macOS、其他 Linux 发行版、GUI、真实通信、性能/安全及完整运行库依赖矩阵均未验收，不推广为全平台兼容声明。

P00.07 verified；下一步 [P01.01 IPC 调研与契约](16-phase-01-implementation-plan.md)。本阶段未发布正式版本、不实施通信业务。
