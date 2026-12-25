# EXP-15 · Desktop 框架对照（01A）

2026-12-25，北京时间。状态：01A 共用场景与验证工具已实现，候选 GUI 尚未运行。独立实验，不依赖产品 Core/Daemon/IPC，不发网络数据，不写真实配置，不引入生产依赖。本轮不实现托盘、聊天发送或发布产品。后续对应 docs/25 第01批。

## 1. 候选资料评审（不是测量结论）

| 候选 | 资料可确认的方案 | 优先验证的风险 |
| --- | --- | --- |
| egui + eframe | Rust immediate-mode UI，可用原生运行入口，定制界面方便尝试 | API 变化、字体授权/中文 IME、独立窗口/托盘、空闲唤醒、测试接口 |
| Slint | Rust 集成、声明式 UI；文档有测试 backend | 所选版本许可与署名、GUI 测试的许可/稳定性、字体/IME、桌面平台集成 |
| Qt Widgets + Rust 适配 | Qt 桌面工具链与 Rust/C++ 桥接选项 | C++/Qt SDK 与 Rust 构建/部署、绑定覆盖范围、所用模块许可证与长期维护 |

来源（本次核对 2026-12-25）：
- [egui 官方仓库](https://github.com/emilk/egui)、[egui API 文档](https://docs.rs/egui/)、[eframe API 文档](https://docs.rs/eframe/)。
- [Slint FAQ](https://slint.dev/faqs)、[Slint 许可选项](https://slint.dev/pricing)、[测试 backend 文档](https://docs.slint.dev/latest/docs/rust/i_slint_backend_testing/)。
- [Qt 许可文档](https://doc.qt.io/qt-6/licensing.html)、[CXX-Qt 文档](https://kdab.github.io/cxx-qt/book/)。

维护者同日最新决定（docs/25 §0）：egui/eframe 首选，Slint 对照/备用，Qt 暂缓；上述 Qt 资料仅保留历史记录，不安装 SDK、不制作 Qt 原型。GUI 为主要核心入口，CLI 为调试/无桌面环境正式辅助入口；先完成最小 egui 原型，再与通信能力逐项接线。暂缓装饰美化而非 GUI 功能，不要求先做两个完整原型。优先 egui 的假设是 Rust 原生接入成本较低，而非已证实性能或交互优越。实际选择版本后核对 MSRV、锁文件与全依赖许可；不改变仓库 Apache-2.0 源码许可，不把 Slint 测试 backend 商业功能或 Qt 特定模块许可当成免费无条件可分发。没有选择最终框架，不承诺实际兼容或性能。如果某候选使用环境或许可不合适，保留失败原因并用可比较证据决定下一步。

## 2. 统一场景 v1

[scenario.json](scenario.json) 只用固定合成设备，无真实 IP 或用户名。各候选实现同一 10 步场景：初始设备表、筛选 Ubuntu、选择设备、中文/英文与换行编辑、弹框打开及取消、再次打开及确认、切换主题、退出。初始主题、设备身份与预期观察完全一致；不得直接照抄 expected 值产生报告。headless 通过框架可用的真实控件/事件机制验证；windowed 在可用显示环境下实际显示并完成同一交互；若只能调用纯模型则报告仅为模型测试，不算 headless/windowed 候选验收。中文字符串注入不是五笔/拼音 IME 实测，关闭后报告不证明任意系统退出行为。

候选实验 binary 使用 `--prototype-self-test --mode headless|windowed`，在完成场景（包括事件循环退出）后输出单个 UTF-8 JSON，schema=1、scenario=desktop-prototype-v1、candidate=egui/slint/qt、mode 和 steps（每项 action、observed）。实际读取控件/状态产生 observed；任何未执行、跳过、错误、缺项必须非零退出。普通 GUI 启动不得输出合成“验收通过”或访问真实局域网。

`verify_prototype.py` 启动明确指定的候选，自有进程有界等待（默认30秒、最大60秒），独立临时 cwd，校验精确身份与完整有序观察，拒绝非零退出、错误/重复 JSON、超过64 KiB 报告、缺项、错序或不一致。stderr 仅报告字节数，stdout 原始内容不上传，仅接受可信的自有实验 binary，不执行未知或外部用户输入代码。它测量整个候选 self-test 生命周期和主 binary 文件大小，**不是冷启动、安装体积、RSS 或真实 UI 响应时间**。报告本身不能证实实现用了真实控件，后续还需审查候选实现及实际 CI/窗口交互。

## 3. 验证

```bash
python3 -m unittest discover -s experiments/15-desktop -p 'test_*.py' -v
python3 -m py_compile experiments/15-desktop/*.py
```

本轮本地 8 项 Python 标准库测试全部通过（约1.08s），py_compile PASS；含真实自有 Python fixture 成功退出、非零退出拒绝、超时、错序/漏项/重复、身份/schema、编码/大小、模式/预算。fixture 验证 harness，不代表任何 GUI 框架运行。未安装 Rust 工具链、未运行 GUI binary；原 PR #88 head 5231a9a 的 CI #265 实际两端 8/8（Ubuntu 1.022s，Windows 1.043s）；main CI #266 已成功。同步 main 与最新决策后需重新通过 PR/main 门禁。同一必需 workflow 增加独立无显示单测，不改变原检查、产物、runner 或网络权限。

未来候选构建后（当前无候选 binary）：
```bash
python3 experiments/15-desktop/verify_prototype.py /path/to/owned-candidate --candidate egui --mode headless
```

## 4. 01B/01C 的证据

- 固定候选版本、Cargo.lock（独立实验 workspace）、Rust/OS/图形后端/系统依赖、构建命令与失败；先 headless 自动化，窗口 smoke 明确显示环境，不使用无显示成功冒充窗口验证。
- 同一设备、输入、窗口尺寸、主题；后续再补独立多窗口、100/125/150/200% DPI、多屏、真实中文 IME、文件拖放、图片、原生托盘/通知；不提前将这些能力标通过。
- 测量每平台 30 次进程启动到首个可交互帧的 p50/p95、冷/热定义、稳态 CPU、完整进程树内存（按平台记录统计口径）、依赖/发布体积；当前不测、不宣称达到能力矩阵阈值。初选依据开发便利度及实测，性能和许可风险需单独审查。
- 双平台必需 CI、精确 PR head 和独立 main 门禁不变。无实机时真实 IME/DPI/托盘/资源表现保留待验；不阻塞 P02 尚未执行的实机项目，也不替代它们。
