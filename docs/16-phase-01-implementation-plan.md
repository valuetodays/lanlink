# 16 · P01 Daemon、IPC 与 CLI 基础实施计划（候选 V0.1）

状态：verified（2026-12-23，维护者确认当前范围 Windows 11 / Ubuntu 实机通过；Windows 10 实机延期，不扩展现有 CI，见 [P01.06 验收证据](22-phase-01-target-acceptance.md)），P00.07 综合验收已通过（[证据](15-phase-00-acceptance.md)），P01.01 原生探针与契约已 verified，P01.02 代码已通过 CI（.02A 双平台 CI 已通过，.02B1 Linux 端点 CI 已通过，B2 Windows 原生连接 CI 已通过，B3 有界控制服务代码已通过双平台 CI，P01.03A 共享正式 codec 代码已通过 CI，P01.03B1/B2 Linux/Windows 正式客户端已通过双平台 CI，P01.03C1 CLI status/stop 已通过双平台 CI，P01.03C2 CLI start 已通过双平台 CI，P01.04A Core 订阅机制 CI verified，P01.04B1/B2 Linux/Windows 订阅输送 CI verified，P01.04C 正式 CLI 订阅接收 CI verified，P01.05A 双 binary 产物 CI verified，P01.05B 双平台综合 CI verified，P01.06 当前范围 verified，下一步 P02），见 [IPC 选型与契约](17-local-ipc-contract.md)。本文为交接规划，不表示已选型/已实现。P01 只验证本地 IPC 合成事件，不建立真实 LAN 通信；不预建空网络 crate，不引入 GUI 或数据库。

## 1. 目标

同一用户的常驻 Daemon 独占后续通信生命周期；Ubuntu Server 无图形界面亦为 Daemon + CLI 的正式目标环境，不能依赖桌面会话；CLI/未来 Desktop 经同一 IPC 交互。CLI 支持 Windows 斜杠及 Linux 子命令形式。退出 listen/receive 不停止服务，IPC 不暴露到局域网。业务输出与日志分离；复用 P00 Logger，测试跨平台且通过既有门禁。

## 2. 子任务

| ID | 交付 | 验收及依赖 |
| --- | --- | --- |
| P01.01（verified） | IPC 调研及契约：Windows named pipe、Linux Unix socket、跨平台库与 loopback 替代方案比较；用户权限、路径/命名、版本、请求/响应/事件帧、大小/超时、错误码 | 官方依据、小型双平台探针、未授权访问拒绝、记录选型/依赖及限制；依赖 P00 |
| P01.02（CI verified；正式 CLI 留 .03） | Daemon 骨架及进程生命周期：前台模式、启动、状态、停止；单实例所有权、异常退出、陈旧端点处理；共享日志 | 同时启动竞态仅一实例，明确未运行/已运行，停止释放资源，异常恢复，不误杀其他进程；依赖 .01 |
| P01.03（CI verified） | 本机 IPC 请求响应、CLI start/status/stop；兼容 /help 和 /version /buildinfo；规范文本及机器可读输出、退出码 | 成功/失败/超时/坏帧/版本不兼容可辨，stderr 与 stdout 分离，不允许未授权连接；依赖 .01–.02 |
| P01.04（CI verified） | 合成事件源、实时 listen /listen，限时 receive /receive；事件 ID、边界、多个订阅者、背压、取消、断连恢复；明确是否提供有界 inbox | 两 CLI 同时接收合成事件，慢客户端不会阻塞服务，超时及 Ctrl+C 不停止 Daemon，异常关闭释放订阅；依赖 .03 |
| P01.05（CI verified） | 异常与并发自动化验证、文档及 CLI/Daemon 产物追溯 | 双平台进程测试、资源上限、权限负例、锁及超时、实际日志隐私、产物下载执行；依赖 .02–.04 |
| P01.06（当前范围 verified；Win10 deferred） | 综合实机验收与 P02 交接 | Windows 11 与 Ubuntu 实际启停（Win10 环境具备后补验）、订阅与接收、合成数据、故障恢复；更新 C20/C21/C24；依赖 .05 |

## 2.1 P01.02 增量实施

- P01.02A（CI verified）：Rust 前台 daemon、OS 所有权 guard、取消、异常退出后所有权恢复、共用日志；不接收 IPC 请求，不声明状态/停止命令已经可用。
- P01.02B1（CI verified）：Linux 固定 UID 运行目录、Unix socket 绑定、陈旧 socket 清理、内核 peer UID 验证、真实进程强杀/SIGTERM/跨会话/跨 UID 测试。尚不公开控制协议。
- P01.02B2（Windows CI verified）：Windows pipe 连接、owner SID 验证、可取消读写及对应实际进程测试。
- P01.02B3（CI verified）：双平台有界生命周期状态/停止服务接口（实现及验收边界见 [生命周期](18-daemon-lifecycle.md)）；解决权限、超时及退出清理问题，不引入临时公开协议。
- P01.03A（CI verified）：共享正式 v1 生命周期 JSON 编解码与有界分帧；双方导入 Core API，严格对象、重复字段、版本与响应关联校验（证据见 [P01.03 文档](19-ipc-cli-lifecycle.md)）。
- P01.03B1（CI verified）：Linux 正式 IPC 客户端、可复用 lanlink-ipc crate 与共享原生端点 primitive；实际 Release daemon status/stop、权限、3s/5s 超时及协议错误负例，证据见 docs/19-ipc-cli-lifecycle.md。
- P01.03B2（CI verified）：Windows 正式 IPC 客户端，复用 B1 客户端入口和 Core 协议；已打开 handle owner SID、最小权限、Identification SQOS、有界连接/读写、稳定错误及真实 daemon/受控负例。
- P01.03C1（CI verified）：正式 CLI status/stop、斜杠及子命令、文本/JSON 输出、稳定退出码、停止收敛及日志隔离；实际双平台 Release CLI/Daemon 测试。
- P01.03C2（CI verified）：CLI start、同用户后台启动与就绪、重复启动、故障和收敛回归；无 PID 查找或强杀未知进程、无认证 TCP，继续保留既有命令。

## 2.2 P01.04 增量实施

见 [P01.04 事件订阅设计](20-event-subscriptions.md)：A（CI verified）共享 codec 与有界队列；B1/B2（双平台 CI verified）Linux/Windows 实际多连接及订阅输送；C（双平台 CI verified）接收 CLI。A 只提供 Core，不提前公开未实现的命令。

## 2.3 P01.05 增量实施

见 [综合验证](21-phase-01-integration-verification.md)：A（CI verified）双 binary 产物及下载执行；B（CI verified）实际下载 Release 综合并发、不同本机账号权限负例与异常恢复； .06 Windows 11 / Ubuntu 实机通过；Win10 延期，见 [验收证据](22-phase-01-target-acceptance.md)。

## 3. .01 需要确定的约束

- 本地权限安全默认：按用户隔离，拒绝其他未授权用户；不默认对所有本机用户开放，也不因为某平台不支持而回退到无授权 TCP。比较平台系统 API、依赖、测试可行性及服务权限方案，若不能验证安全边界则阻塞。
- 请求与响应带版本、请求 ID；限制长度、排队数量和在途请求；坏帧/截断/超长/未支持版本可预测失败。同步或异步由实际需求及实验决定，不在此规划预选运行时或库。
- 约定候选命令：/start、/stop、/status、/listen、/receive；对应 start、stop、status、listen、receive；/to 等真实发送语法在相应阶段落地。listen 订阅实时新事件、receive 等待一个新事件并支持超时；不默认为离线消息持久化。最终 CLI/JSON/JSONL 格式、退出码、订阅边界、溢出和游标语义在 .01/.04 文档冻结。
- 用户可见行为和权限变更需明确确认；实现路线由工程验证决定。所有合成事件是测试 fixture，不伪造实际消息已发送。
- 使用隔离临时目录/端点，进程退出与有限等待；不依赖真实消息、私人数据或生产端口，不默认启用系统自启动/服务安装。

## 4. 阶段完成门槛

与 P00 相同的精确 PR head 以及 main CI 证据；实际 Windows/Linux native IPC，不以模拟替代系统权限/生命周期测试；完整记录环境、命令、时间、异常、证据和局限。C20/C21 只更新已验证的 P01 本地部分；C24 记录 Daemon 接入，Desktop 仍待 P06。P02 才引入真实设备发现和飞秋兼容研究，不提前实现发送文本/图片/文件。
