# 10 · P00.01 工具链与平台基线

2026-12-22 / P00.01 实施记录。工具链选择已落库；实际 CI 工具链探测通过。本文不承诺所有平台运行兼容。

## 决策

| 项目 | 决策 |
| --- | --- |
| Rust | 固定 1.100.1（stable 补丁版本；非自动追随 stable） |
| Edition | 2024；P00.02 workspace 使用 |
| MSRV | 暂以 1.100.1 为开发/构建基线，不承诺更早编译器 |
| 工具链配置 | 根目录 rust-toolchain.toml：minimal + rustfmt + clippy |
| Windows | x86_64-pc-windows-msvc；Windows 10/11 x64 实机待验 |
| Linux | x86_64-unknown-linux-gnu；优先 Ubuntu 22.04/24.04 x64；其他发行版待实际验证 |
| 后续 macOS | aarch64-apple-darwin、x86_64-apple-darwin 候选；尚不声明支持 |

选择 Rust 1.100.1 是基于已核对的正式补丁发布，而非猜测最新版本。2024 Edition 已正式发布，不使用 nightly 或 unstable。MSVC 与 GNU 原生工具链分别在对应 OS 构建，避免初期引入交叉编译链。Linux 选 Ubuntu 22.04 构建探测，另在 24.04 实机验证；Rust target 的最低 libc 要求不等于最终链接产物的最低 libc 要求，P00.06 实测动态依赖，不保证任意 Linux 可运行。Windows 需要 MSVC C++ 工具链及 Windows SDK；发布产物的运行库依赖 P00.06/P00.07 核验，普通用户不需要安装 Rust。

## 开发环境安装（操作指南，尚未在维护者机器执行）

Windows：安装官方 rustup（https://rustup.rs/），以 x64 MSVC toolchain 为准；安装 Visual Studio Build Tools 的 Desktop development with C++ 及 Windows SDK。打开新的 PowerShell，进入仓库，以下命令逐条执行：

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal --component rustfmt --component clippy
rustup show
rustc -Vv
cargo -V
rustfmt --version
cargo clippy --version
```

如当前默认 host 为 GNU，不全局修改维护者设置；使用 lanlink 仓库本地 override 或显式 +1.100.1-x86_64-pc-windows-msvc，确认 rustc host 为 MSVC。

Ubuntu：安装 build-essential、ca-certificates、curl；使用 Rust 官方安装说明安装 rustup，不使用 apt rustc 作为项目固定版本。进入仓库执行：

```bash
rustup toolchain install 1.100.1 --profile minimal --component rustfmt --component clippy
rustup show
rustc -Vv
cargo -V
rustfmt --version
cargo clippy --version
```

## CI 探测方案

先于 P00.05 正式质量门禁建立轻量工具链 probe：ubuntu-22.04、windows-2022 x64；检查版本、host、rustfmt、Clippy，并编译、执行临时 Rust 2024 程序。探测文件不进入正式 workspace，临时目录退出清理。记录开始/结束时间、耗时和退出码；P00.05 扩展或整合此 workflow，不在此任务引入 Cargo workspace。CI Windows Server 不替代 Windows 10/11 实机。

## 实际执行记录

本次执行环境 Debian GNU/Linux 13 x86_64，检测时 rustup、rustc、cargo 均不存在；未在此环境编译。维护者 Windows 11/10、Ubuntu，尚未实际运行。GitHub Actions [run #1](https://github.com/valuetodays/lanlink/actions/runs/51020517163)，PR head 5ec2f0a8bb981377ff3a9e3bc4e0485d4aa00b62，两个 job 均 success；回读 job 日志确认实际执行：

| Runner | Host | 开始/结束（UTC 2026-12-22） | 耗时 | 结果 |
| --- | --- | --- | --- | --- |
| Ubuntu 22.04 | x86_64-unknown-linux-gnu | 09:19:15 → 09:19:25 | 10 s | exit=0 |
| Windows Server 2022 | x86_64-pc-windows-msvc | 09:19:14 → 09:19:31 | 17 s | exit=0 |

两端 rustc 1.100.1 (20ddd0171 2026-11-25)、cargo 1.100.1、rustfmt 1.11.0-stable、Clippy 0.1.100；临时 Rust 2024 程序实际输出 lanlink-toolchain-ok。P00.01 在此指定 CI 环境 verified；Windows 10/11、Ubuntu 实机与最终二进制依赖仍在 P00.07 验收，不等同 C19 全项已通过。后续 P00.02。

## 参考资料（2026-12-22 查阅）

- Rust 官方发布列表：https://blog.rust-lang.org/releases/ （1.100.1，2026-11-27）
- Edition Guide：https://doc.rust-lang.org/edition-guide/rust-2024/index.html
- rustup 工具链文件：https://rust-lang.github.io/rustup/overrides.html
- Rust 平台支持：https://doc.rust-lang.org/rustc/platform-support.html
- Windows MSVC：https://doc.rust-lang.org/rustc/platform-support/windows-msvc.html
- GitHub runner 标签：https://docs.github.com/en/actions/reference/runners/github-hosted-runners
