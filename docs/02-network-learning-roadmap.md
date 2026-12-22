# 02 · 网络学习路线

本表是知识索引，不是产品的串行前置课程。以 LanLink 功能需求提出研究问题，按需复用实验并沉淀可独立阅读的 Networking 文档。每项实证结论须有可复现证据；详见 [双路线研发](08-product-driven-research.md)。

| 学习阶段 | 主要问题 | 实验 |
| --- | --- | --- |
| L0 网络基础 | 本机有哪些网卡？数据从哪块网卡出发？ARP 与路由分别做什么？ | EXP-00 |
| L1 TCP | 建连、ACK、seq、FIN/RST、EOF 是什么？ | EXP-01、05 |
| L2 UDP | 无连接意味着什么？数据报边界、丢包、重复？ | EXP-02 |
| L3 发现 | 广播如何传播？多网卡和 NAT 有何限制？ | EXP-03、09 |
| L4 应用层协议 | 一次 write 与一次 read 有何关系？如何分帧？ | EXP-04 |
| L5 可靠性 | 心跳、重传、超时、半开连接、应用 ACK？ | EXP-06、07、10 |
| L6 文件与性能 | 流式 IO、背压、窗口、吞吐量、断点续传？ | EXP-08、11 |
| L7 并发与安全 | 同步与异步的资源差异？如何建立可信连接？ | EXP-12、13 |
| L8 兼容与产品 | IP Messenger 基础协议能否互通？桌面是否影响核心？ | EXP-14、15 |

## 学习方式

先预测现象，再运行代码，再抓包观察；遇到不一致，先排除抓错接口、offload、时钟、缓存等因素，再修改假设。区分 TCP ACK（内核传输层接收确认）、应用 ACK（协议处理确认）和用户已读。区分 TCP 分段、IP 分片与应用层帧。

### 推荐阅读顺序（无需先读完）

- Rust 标准库 std::net：https://doc.rust-lang.org/std/net/
- Rust Book：https://doc.rust-lang.org/book/
- TCP RFC 9293：https://www.rfc-editor.org/rfc/rfc9293
- UDP RFC 768：https://www.rfc-editor.org/rfc/rfc768
- TLS 1.3 RFC 8446：https://www.rfc-editor.org/rfc/rfc8446
- tcpdump 文档：https://www.tcpdump.org/
- Wireshark 用户指南：https://www.wireshark.org/docs/wsug_html_chunked/
- IP Messenger 项目：https://ipmsg.org/

规范用于核对实验解释；抓包是本次环境的证据，不代表所有平台和网络。
