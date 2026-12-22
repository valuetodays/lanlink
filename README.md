# LanLink

A lightweight, decentralized LAN messenger and file transfer application built with Rust.

一个轻量、去中心化、无需中心服务器的局域网即时通信与文件传输工具。同时也是 Rust 网络编程、计算机网络与可观测性的实践工程。

> 当前状态：规划与实验准备阶段。尚未实现通信功能，所有性能目标均待验证。

## 三个目标

- **Product**：现代化局域网通信工具，首版兼容飞秋，支持文字、图片、文件双向收发、自定义皮肤与高 DPI。
- **Engineering**：从 Rust 标准库 Socket 开始，逐步掌握同步 IO、异步 IO、协议设计和桌面工程。
- **Research**：通过 tcpdump / Wireshark、可控故障与可重复实验理解真实网络行为。

核心原则：产品研发与技术知识沉淀并行，由实际功能引出网络问题，以实验和证据验证结论；不要求先学完整套网络课程。开发便利度优先，性能可测量，UI 与 Rust 核心解耦。

## 文档入口

| 文档 | 内容 |
| --- | --- |
| [项目目标](docs/00-project-objectives.md) | 定位、边界、成功标准 |
| [产品路线](docs/01-product-roadmap.md) | 阶段目标、功能优先级与发布门槛 |
| [网络学习路线](docs/02-network-learning-roadmap.md) | 网络知识与实验对应关系 |
| [架构设计](docs/03-architecture.md) | 分层、模块边界、技术决策 |
| [工程实施与验证流程](docs/04-development-and-verification.md) | 实验驱动、证据、验收、变更控制 |
| [网络实验环境](docs/05-lab-environment.md) | Windows、Ubuntu、网卡、抓包与排错 |
| [通信协议设计原则](docs/06-protocol-design.md) | 消息边界、ACK、发现、文件、安全 |
| [能力与进度看板](docs/07-capability-matrix.md) | 实现状态与可验证目标 |
| [双路线研发与知识索引](docs/08-product-driven-research.md) | 研究背景、知识体系、文档模板及恢复研发约定 |
| [实验总目录](experiments/README.md) | 实验编号、依赖、输出、验收 |
| [第一个 TCP 实验](experiments/01-tcp-basic/README.md) | 从 Socket 到完整抓包分析 |
| [实验记录模板](experiments/TEMPLATE.md) | 可复用报告格式 |
| [AI 协作规则](AGENTS.md) | 对 Codex 等开发代理的约束 |

## 计划中的目录结构

```text
lanlink/
├── docs/                  # 目标、架构、流程、决策
├── experiments/           # 独立实验及验证记录
├── crates/                # 后续正式产品核心（尚未创建）
└── apps/                  # 后续 CLI 和 desktop（尚未创建）
```

## 如何开始

当前暂缓功能开发，优先完成 EnvShelf 发布。恢复研发时先阅读项目目标、产品路线和双路线研发文档，从飞秋基础互通需求着手，按需复用既有实验设计。

## License

Apache License 2.0，详见 [LICENSE](LICENSE)。
