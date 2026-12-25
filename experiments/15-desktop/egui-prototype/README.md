# 01B1 · egui/eframe 最小可用原型（独立实验）

状态：代码及 CI 生成锁文件已提交，双平台编译及 headless 已通过；Linux 实际窗口修复已复验通过。GUI 是主要产品入口；这不是产品客户端，不读取实际设备、配置、IPC 或网络。仅使用固定合成设备，确认动作明确为本地 preview；不会发送消息。无真实发送能力不显示已送达。

## 范围

- egui/eframe 精确版本 0.33.3，Rust 沿用产品固定 1.100.1；用独立 workspace，默认 feature 关闭，选择 glow、默认字体、X11/Wayland，避免引入 WGPU 与额外 runtime。选择该已发布 patch 版本用于隔离原型，非最终版本锁定；后续核查全依赖许可与维护性。参考 [eframe App API](https://docs.rs/eframe/0.33.3/eframe/trait.App.html)、[egui Context API](https://docs.rs/egui/0.33.3/egui/struct.Context.html)。serde_json 用于合成场景输入/验收输出，不改变协议。
- 680×540 普通桌面窗口、设备搜索/选择、输入框、基本确认/取消、浅/深主题切换及关闭；暂用英文标签，中文输入状态由自动化验证，默认字体不保证 CJK 字形、真实 IME 或高 DPI。
- headless 模式使用真实 egui Context::run 和控件 Response 的位置，注入真实 pointer/text events，通过控件响应采集实际筛选、选择、输入、弹框、主题及 Close viewport command。用共用 scenario.json 对照全部十步，任何错误非零退出。headless 无 native GUI event loop，Close 验证的是 viewport 命令；窗口实际创建及正常退出另经 --window-smoke 观察。普通运行不输出合成验收成功，不执行真实通信。--prototype-self-test --mode windowed 尚未实现，明确拒绝而不冒充通过。
- 本地未安装 Rust 工具链；已由受限权限的 GitHub CI 从 crates.io 为独立 manifest 生成 Cargo.lock（只读临时 draft bootstrap，缺锁必失败），在 draft run 51701410478 的 Ubuntu job 159823453934 取回精确生成的 Cargo.lock（295 packages）与 rustfmt 输出，已提交并移除 bootstrap 逻辑；继续 --locked 的 fmt、Clippy、test、Release、共用 Python 验收工具及 Linux Xvfb native smoke。**不能合并缺锁或任一失败的 candidate 检查**；现有双平台产品门禁不变，须确认 #88 main CI。CI 一律拒绝缺锁。Windows 实际窗口、物理桌面、中文 IME、DPI 仍待用户实机。
- 不修改正式 Cargo workspace/锁文件、产品产物、CLI、Daemon、固定 #249；后续真实 IPC 由独立增量实现。

## 首轮实际 CI 结果与修复

- head `058ede7cb6f314fa7b0aefafe2aa60e622e7bb3a`，[GUI CI #2](https://github.com/valuetodays/lanlink/actions/runs/51701624018)：Windows、Ubuntu 的 fmt、Clippy、locked test（各 2/2）、Release、真实 egui headless 场景（各 10/10）成功。Windows Release 4,766,208 bytes，构建 82s，场景 0.141s；Ubuntu Release 10,678,784 bytes，构建 75s，场景 0.004s；均 stderr 0 bytes。构建时间来自 Cargo 日志，不含依赖安装，非资源基准。
- Ubuntu Xvfb native smoke 失败（job 159824147703，exit 101）：xkbcommon-dl 在实际 X11 窗口启动时无法加载 `libxkbcommon-x11.so`。现有 libxkbcommon-dev 不包含 X11 扩展。添加 Ubuntu 22.04 的 [libxkbcommon-x11-dev](https://packages.ubuntu.com/jammy/libxkbcommon-x11-dev)（包含开发链接名且依赖运行库），并用 ctypes 实际加载该动态库作环境预检；保留 Xvfb 窗口创建与退出测试，不延长超时或跳过。同一双平台门禁复验结果见下。
- [Main CI #269](https://github.com/valuetodays/lanlink/actions/runs/51701267086) 和 [PR 基线 CI #271](https://github.com/valuetodays/lanlink/actions/runs/51701624075) 均成功；修复后须再确认精确新 head 的两组门禁。

## 修复后及 main 门禁证据

- PR #89 精确 head `999b062253491573082996bfbee9f99ef33666e0`：[产品 CI #272](https://github.com/valuetodays/lanlink/actions/runs/51703132218) 与 [GUI CI #3](https://github.com/valuetodays/lanlink/actions/runs/51703132206) 双平台通过；各 2/2 单测、10/10 headless。Ubuntu 日志实际显示 native window event loop, three frames and normal close。
- PR #89 squash 合并 `1b3ef235d6506171ca8ec6d3e22ca39f23179236`；[Main GUI CI #4](https://github.com/valuetodays/lanlink/actions/runs/51703715648) 与 [Main 产品 CI #273](https://github.com/valuetodays/lanlink/actions/runs/51703715670) 均 success。01B1 自动化门禁完成；真实桌面、Windows native window、IME/DPI、全依赖许可、资源与分发仍待验证。原型保留为隔离实验，真实客户端转入 apps/desktop，不替代固定 #249。

## 命令（锁文件提交并通过 CI 后）

Ubuntu 22.04 原型图形依赖（仅开发/桌面实验环境，服务器 CLI 不需要安装）：

```bash
sudo apt-get update && sudo apt-get install -y --no-install-recommends libgl1-mesa-dev libgl1-mesa-dri libx11-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev xvfb xauth
```


```bash
cargo run --manifest-path experiments/15-desktop/egui-prototype/Cargo.toml --locked
cargo test --manifest-path experiments/15-desktop/egui-prototype/Cargo.toml --locked
cargo build --manifest-path experiments/15-desktop/egui-prototype/Cargo.toml --release --locked
```

首次构建预计数分钟（首轮 CI Release 约 75–82 秒，不含安装与 debug 检查，取决于依赖缓存和平台）。headless 已实测小于 1 秒；native window smoke 已通过，超时 30 秒。跨平台验证不替代真实产品实机。
