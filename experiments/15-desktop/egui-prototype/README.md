# 01B1 · egui/eframe 最小可用原型（独立实验）

状态：代码及 CI 生成锁文件已提交，待真实编译/运行验证。GUI 是主要产品入口；这不是产品客户端，不读取实际设备、配置、IPC 或网络。仅使用固定合成设备，确认动作明确为本地 preview；不会发送消息。无真实发送能力不显示已送达。

## 范围

- egui/eframe 精确版本 0.33.3，Rust 沿用产品固定 1.100.1；用独立 workspace，默认 feature 关闭，选择 glow、默认字体、X11/Wayland，避免引入 WGPU 与额外 runtime。选择该已发布 patch 版本用于隔离原型，非最终版本锁定；后续核查全依赖许可与维护性。参考 [eframe App API](https://docs.rs/eframe/0.33.3/eframe/trait.App.html)、[egui Context API](https://docs.rs/egui/0.33.3/egui/struct.Context.html)。serde_json 用于合成场景输入/验收输出，不改变协议。
- 680×540 普通桌面窗口、设备搜索/选择、输入框、基本确认/取消、浅/深主题切换及关闭；暂用英文标签，中文输入状态由自动化验证，默认字体不保证 CJK 字形、真实 IME 或高 DPI。
- headless 模式使用真实 egui Context::run 和控件 Response 的位置，注入真实 pointer/text events，通过控件响应采集实际筛选、选择、输入、弹框、主题及 Close viewport command。用共用 scenario.json 对照全部十步，任何错误非零退出。headless 无 native GUI event loop，Close 验证的是 viewport 命令；窗口实际创建及正常退出另经 --window-smoke 观察。普通运行不输出合成验收成功，不执行真实通信。--prototype-self-test --mode windowed 尚未实现，明确拒绝而不冒充通过。
- 本地未安装 Rust 工具链；已由受限权限的 GitHub CI 从 crates.io 为独立 manifest 生成 Cargo.lock（只读临时 draft bootstrap，缺锁必失败），在 draft run 51701410478 的 Ubuntu job 159823453934 取回精确生成的 Cargo.lock（295 packages）与 rustfmt 输出，已提交并移除 bootstrap 逻辑；继续 --locked 的 fmt、Clippy、test、Release、共用 Python 验收工具及 Linux Xvfb native smoke。**不能合并缺锁或任一失败的 candidate 检查**；现有双平台产品门禁不变，须确认 #88 main CI。CI 一律拒绝缺锁。Windows 实际窗口、物理桌面、中文 IME、DPI 仍待用户实机。
- 不修改正式 Cargo workspace/锁文件、产品产物、CLI、Daemon、固定 #249；后续真实 IPC 由独立增量实现。

## 命令（锁文件提交并通过 CI 后）

```bash
cargo run --manifest-path experiments/15-desktop/egui-prototype/Cargo.toml --locked
cargo test --manifest-path experiments/15-desktop/egui-prototype/Cargo.toml --locked
cargo build --manifest-path experiments/15-desktop/egui-prototype/Cargo.toml --release --locked
```

预计首次构建数分钟（尚无实测；取决于依赖缓存和平台）。headless 与 window smoke 预计数秒，仍待 CI。跨平台验证不替代真实产品实机。
