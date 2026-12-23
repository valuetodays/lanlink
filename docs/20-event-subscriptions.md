# 20 · P01.04 合成事件、订阅与接收

状态：A Core 已通过双平台 CI；B1/B2/C 待实施；P01.03 已通过双平台 CI。基线 main `39776c999c5cd1fa38ccd174991f77587eeec45c` [CI #81](https://github.com/valuetodays/lanlink/actions/runs/51107694950)。

## 增量顺序

| ID | 交付 | 验收 |
| --- | --- | --- |
| P01.04A（CI verified） | Core v1 订阅 ACK、合成事件 codec 与有界 fan-out | 正常、非法帧、独立 FIFO、订阅上限、字节/数量上限、溢出隔离、取消回收单测 |
| P01.04B1 | Linux Daemon 多连接/订阅输送及取消 | 原生 IPC、控制连接可用、慢/断连、停止收敛 |
| P01.04B2 | Windows Daemon 对等能力 | 同一权限策略、首实例所有权、多实例、取消及真实进程回归 |
| P01.04C | IPC client + CLI listen/receive | 双语法、JSONL/JSON、等待超时、Ctrl+C、独立订阅及日志隔离 |

A 不改变实际 Daemon/CLI 行为，仍不公开 listen/receive。B 具体拆分以代码验证调整；不引入新运行时或第三方依赖。P01.05 仍保留综合并发/权限、分发；P01.06 实机验收。

## 事件语义及协议

- 复用 [本机 IPC v1](17-local-ipc-contract.md) 4 字节大端长度前缀、65536 payload 上限、严格版本与对象规则，不改变 status/stop。
- 连接完成 OS 身份校验后发送一个 `subscribe` 请求，params 为空对象。服务端注册订阅，先写 ACK，再写事件。订阅的起始点为服务端注册时；ACK 之前已入该订阅队列的新事件在 ACK 后可见，不发送历史。未来 listen/receive 使用同一 subscribe，receive 在第一个事件后退出、等待超时由 client 实施。CLI 具体选项/输出在 C 实施并测试，尚不可运行。
- 各订阅广播同一个事件的 event_id，subscription_id 每个订阅独立，单订阅 FIFO；ID 为 daemon 实例内单调编号（s-1、e-1），不承诺跨重启唯一、持久化、离线补发、游标、网络 ACK 或 exactly-once。P01 不提供 inbox；真实消息、持久化、重连补发留后续产品阶段。
- 仅支持合成 `fixture.message` 类型，data.text UTF-8 最多 8192 字节（不是字符数，允许 JSON 转义；最坏扩展仍小于帧上限）；后续产品事件用显式 schema，不接收任意 JSON 对象。只使用合成数据；不默认将 event 正文写入日志。
- 成功 ACK 与生命周期 result 区分；失败沿用固定 error.code。已 ACK 的订阅发生溢出时使用同一 request_id 的失败 response 作为终止帧（不允许第二次成功 ACK），然后关闭；若终止帧无法有界送达则明确断连，不能静默漏掉事件继续订阅。B/C 实现输送/处理；A 只返回队列终态。无法解码、未知版本、关联 ID 不匹配均拒绝。

```json
{"v":1,"kind":"request","request_id":"r-1","method":"subscribe","params":{}}
{"v":1,"kind":"response","request_id":"r-1","ok":true,"result":{"subscription_id":"s-1"}}
{"v":1,"kind":"event","subscription_id":"s-1","event_id":"e-1","type":"fixture.message","data":{"text":"synthetic"}}
{"v":1,"kind":"response","request_id":"r-1","ok":false,"error":{"code":"SUBSCRIPTION_OVERFLOW"}}
```

## 有界队列（A）

- Core 单所有者 Hub，无 IO/线程/等待。最多 31 个订阅，为 32 个连接目标保留至少一个控制连接；B 还须独立限制实际连接/在途帧，不以 Core 数量等同 OS 连接限制。
- 每订阅最多 64 个待发事件、1 MiB 已编码帧字节（含 4 字节长度头）。单次 publish 先校验输入、暂存至多 31 个 payload 再广播，不会因某个慢订阅而等待；每个订阅单独核算。超过任一限制，清空该订阅队列并置永久 overflow 终态（SUBSCRIPTION_OVERFLOW）；其他订阅继续。连接结束时 unsubscribe 释放容量；重连得到新的订阅且不回放。pop 只移除一个 payload，B 只能另持至多一个受限在途帧，不能累积未发送的 pop；队列限制不代表实际 RSS 上限。
- ID 计数 checked_add，耗尽明确 RESOURCE_LIMIT，不回绕。无订阅时发布不保存历史。编解码复用 ipc 私有严格对象、版本、identifier、编码限制；无 unsafe、无新增依赖。
- A 测试：`cargo test -p lanlink-core --locked` 与现有全工作区双平台门禁。未接通 Daemon，不代表真实订阅、慢连接取消、CLI 接收或目标机验收通过。


## A 验收证据（2026-12-23）

[PR #24](https://github.com/valuetodays/lanlink/pull/24)，代码 head `a9c61b53c647b91fd1e6615393e9fdb64b44f24a`，[CI #83](https://github.com/valuetodays/lanlink/actions/runs/51212803913) 两个必需 job success（Rust 1.100.1）。

| 检查 | Ubuntu 22.04 x64 | Windows Server 2022 x64 |
| --- | --- | --- |
| 新 subscription codec 单测 | 4/4 | 4/4 |
| 新 queue / fan-out 单测 | 4/4 | 4/4 |
| Core 全部单测 | 24/24，2.01s | 24/24，2.01s |
| Rustfmt、严格 Clippy、locked build/test、P00 与 P01.01–.03 实际进程及产物回归 | PASS | PASS |

CI #82 因 rustfmt 差异失败，修正格式后 #83 两平台通过；不跳过门禁。Core 单测时间来自完整 suite，并非事件传输延迟或性能基准。仅 Core 已验证，未验证 IPC 多连接、实际事件接收、取消、CLI listen/receive 或真实 LAN。最终文档 head 与 main CI 见 PR #24 验收评论。下一步 B1 Linux Daemon 多连接与订阅输送。
