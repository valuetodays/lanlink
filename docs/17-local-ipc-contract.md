# 17 · P01.01 本机 IPC 选型与契约 V0.1

状态：verified（P01.01 原生 IPC 选型与探针，2026-12-22）；正式 Rust adapter、生命周期及完整权限验证仍待 P01.02–.06。基线为 P00 已通过的 main 8ca3688a463e7642f7f2caf2dfbafa063afb9688。P01 仅同机合成事件，不涉及真实 LAN、飞秋协议或 GUI。

## 1. 目标和取舍

Daemon 持有后续网络监听；CLI/GUI 同一用户通过本机 IPC 访问它。CLI 结束不停止 Daemon。无图形界面的 Ubuntu Server 是正式运行环境。默认每用户单实例，同一用户进程属于同一信任域，不承诺防御同 UID/SID 恶意进程、管理员/root 或已失陷系统。不同普通 OS 用户必须被拒绝；不给网络机器访问。启动不允许自动选择无认证 TCP。端点身份不能仅以名字、PID 或对端自报用户为准。

| 候选 | 优点 | 安全/维护代价 | 决策 |
| --- | --- | --- | --- |
| Linux pathname AF_UNIX SOCK_STREAM + Windows named pipe byte mode | OS 原生本机端点、双方读写、权限与生命周期可控 | Windows 安全描述符与句柄、Linux 路径/peer credentials；有界取消需要平台适配 | 首选 |
| localhost TCP | std::net 跨平台，调试简单 | 任一本机账户可尝试连接，端口被抢占；需要认证秘密、安全发布与对端认证 | 不作为默认或失败回退 |
| interprocess local_socket | 统一读写接口、Windows 安全描述符扩展 | GenericNamespaced 在 Linux 是 abstract socket，不能依赖文件权限；需审查远端拒绝、所有者验证、取消及句柄/权限掩码 | 候选 Rust 封装，未引入 |
| Tokio native IPC | 异步 read/write/timeout、named pipe ServerOptions 支持 remote reject、first instance 和 raw security attrs | 运行时、依赖、OS 安全属性及资源开销；单靠默认 ACL 不安全 | 备选，不预先引入 |
| Unix FIFO / Windows AF_UNIX | 部分平台可用 | FIFO 不适合多个独立双工会话；Windows AF_UNIX 版本/权限语义需额外适配 | 暂不采用 |

选择原生传输为契约；Rust 实现候选为 Linux std UnixStream/UnixListener + Windows 薄适配器（优先审查 interprocess；若不能满足，使用 windows-sys 的有注释、最小 unsafe 包装或 Tokio）。P01.02 前在具体封装上验证以下强制条件再引入依赖并锁定版本。禁止把本次 C# 探针并入产品或预选 Tokio。同步还是异步根据可取消 IO 和资源约束决定；不可取消的阻塞线程不能作为正式无界方案。

## 2. 端点与权限契约

- Linux：P01.02B1 修订：统一使用 root-owned sticky `/tmp` 下按有效 UID 命名的专用本地目录（0600 锁、0700 目录、0600 socket），不依据 XDG_RUNTIME_DIR 或桌面环境选择不同端点；校验 owner、mode、路径类型、无符号链接、字节长度。不同 mount namespace、管理员清理或系统临时目录政策不在此单实例保证内；无法证明安全则拒绝启动，不使用公共可写 socket 或 Linux abstract namespace。正式实现双方使用 kernel SO_PEERCRED 核对 UID；不信任 JSON 字段。锁文件持有单实例所有权，不能盲目 unlink 已存在的 socket；仅在证明自己拥有锁、路径类型和所有者正确且无存活服务后清理。P01.02 验证竞态、陈旧路径与恶意链接。
- Windows：仅使用本地 `\\.\pipe\` 命名空间；按当前 SID 形成确定性且有界的端点名；第一次创建使用 FILE_FLAG_FIRST_PIPE_INSTANCE；后续实例须在已持有所有权期间创建。显式 owner 当前 SID、受保护 DACL 仅允许该 SID，拒 NETWORK，且 PIPE_REJECT_REMOTE_CLIENTS；不使用默认 DACL。CLI 连接时请求最小数据读写、READ_CONTROL、SYNCHRONIZE，不请求会授予 FILE_CREATE_PIPE_INSTANCE 的 GENERIC_WRITE，SQOS 使用 Identification 防止服务冒充客户端。CLI 在发送数据前从已打开管道句柄 GetSecurityInfo 核验 owner SID；错误即关闭。服务端也需要确认同一用户权限边界（后续真实不同账户/端点冒充/远端负例、同 SID 防护边界和连接取消在 .02/.05/.06 定稿验证）。本机管理员与同账户不在隔离承诺内。
- 不将任何内部 IPC 名称、完整本机路径、真实 SID/UID 或数据正文写入默认日志。连接超时与拒绝应返回稳定错误码。

## 3. 传输与帧契约

字节流，不假定一次 read 等于一条消息；4 字节无符号大端长度前缀（payload 长度，不含头），后接 1–65536 字节 UTF-8 JSON 对象。解析前校验长度；拒绝长度 0、超界、截断、无效 UTF-8/JSON、重复字段、未知版本或未知 kind。禁止使用二进制反序列化任意对象，不接受远端路径/命令作为脚本执行。不在 IPC 内传送大文件字节，后续以授权后的传输 ID/元数据定义文件交接。所有实体大小有界。

请求/响应携带整数 v=1、kind、request_id（1–64 个 ASCII 字母/数字或 -/_）；request.method、params 对象；response.ok 及 result 或 error（稳定 code、不含敏感详情），两者互斥。event 使用 subscription_id、event_id、type 和 data 对象。标识是关联用，不代表网络 ACK 或永久消息 ID。初期每连接一个在途请求；订阅使用专用连接，先 ack 再发新事件，事件有序（单订阅流），退出客户端不停止服务。未经授权不得发送任何事件。

示例（只展示 JSON，实际有长度前缀）：

```json
{"v":1,"kind":"request","request_id":"r-1","method":"status","params":{}}
{"v":1,"kind":"response","request_id":"r-1","ok":true,"result":{"state":"running"}}
{"v":1,"kind":"event","subscription_id":"s-1","event_id":"e-1","type":"fixture.message","data":{"text":"synthetic"}}
```

候选错误码（稳定字符串，后续 CLI 退出映射 .03 冻结）：NOT_RUNNING、ACCESS_DENIED、ADDRESS_IN_USE、TIMEOUT、INVALID_FRAME、UNSUPPORTED_VERSION、UNKNOWN_METHOD、RESOURCE_LIMIT、SUBSCRIPTION_OVERFLOW、INTERNAL。坏帧/超长/未授权直接关闭；原则上不向未知或未经授权对端写响应。格式正确但业务请求无效时返回可关联响应。

初始实现预算（P01 验收时验证和调整）：连接截止 3s；控制请求读/写完整帧总期限 5s（不是每字节重置，使用单调时钟）；最多 32 连接（包括订阅），每订阅最多 64 事件且累计字节不超过 1 MiB，超限明确通知或断开，不无限积压。listen 可长期存在且可取消；receive 等待一个新的事件，可超时；无持久化历史保证，订阅语义及 CLI JSON/JSONL 在 .04 冻结。/start、/stop、/status、/listen、/receive 与对应子命令为既定候选，P01.02/.03 实施时保留 /help、/version、/buildinfo 兼容。

## 4. P01.01 隔离探针

源码在 tools/p01-01，不加入 Cargo workspace，不新增 Cargo 依赖。Linux 使用 Rust std UnixListener/UnixStream，实际独立进程交换 4-byte 长度前缀合成 ping/pong，另一 UID(nobody) 实际 connect 拒绝；验证 0700/0600、重复 bind、坏长度/截断/多帧测试。Windows 使用 PowerShell 5.1 Add-Type 编译小型 C# Win32 P/Invoke 探针以避免先引入生产 Rust FFI，仅通过实际 OS 句柄交换同样的 frame（同进程不同句柄）；显式 owner/DACL、remote reject、first instance、真实 restricted token 访问拒绝（不是另一独立 Windows 用户，待 P01.05/.06），客户端验证已打开端点的 owner。此探针不验证跨机 remote 拒绝、生产 Rust adapter、JSON 语义、并发/取消、真实性能或真实网络；Windows CI step 2 分钟上限，Linux shell 子进程有界。

执行（只在授权隔离环境，Linux CI 需要 sudo -n -u nobody，不能跳过失败；Windows 无需创建账户）：

```bash
bash tools/p01-01/verify-linux.sh
```

```powershell
powershell.exe -NoProfile -File .\tools\p01-01\verify-windows.ps1
```

## 5. 官方及上游依据（2026-12-22 查阅）

- Microsoft CreateNamedPipeW: https://learn.microsoft.com/windows/win32/api/namedpipeapi/nf-namedpipeapi-createnamedpipew
- Named Pipe Security and Access Rights: https://learn.microsoft.com/windows/win32/ipc/named-pipe-security-and-access-rights
- CreateFileW SQOS: https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew
- GetSecurityInfo: https://learn.microsoft.com/windows/win32/api/aclapi/nf-aclapi-getsecurityinfo
- Restricted Tokens: https://learn.microsoft.com/windows/win32/secauthz/restricted-tokens
- Linux unix(7): https://man7.org/linux/man-pages/man7/unix.7.html
- XDG Base Directory Specification: https://specifications.freedesktop.org/basedir/latest/
- interprocess name mapping and Windows listener extension: https://docs.rs/interprocess/latest/interprocess/local_socket/enum.GenericNamespaced.html ; https://docs.rs/crate/interprocess/latest/source/src/os/windows/local_socket.rs
- Tokio ServerOptions and source: https://docs.rs/tokio/latest/tokio/net/windows/named_pipe/struct.ServerOptions.html ; https://docs.rs/crate/tokio/latest/source/src/net/windows/named_pipe.rs

## 6. 验收证据

[PR #13](https://github.com/valuetodays/lanlink/pull/13) head ec3cf1ba476d575203a1a7581d2cf23df97e0010，[CI #35](https://github.com/valuetodays/lanlink/actions/runs/51059655691) 两个必需 job 成功。Rust 1.100.1，Windows Server 2022（PowerShell 5.1 + C# Win32）、Ubuntu 22.04（Rust std）。实际证据：

| 平台 | 检查结果 | UTC 开始 / 结束 | 脚本耗时 | exit |
| --- | --- | --- | --- | --- |
| Windows | exclusive first pipe；restricted token denied by native DACL；connected pipe owner matches current SID；native named pipe round trip | 12:40:18.7417430 / 12:40:19.8680271 | 1.132s | 0 |
| Ubuntu | frame_and_bad_inputs 单测 1/1（多帧、空/超长/截断）；other UID denied by kernel；native Unix socket client/server；exclusive bind | 12:39:58 / 12:39:59 | 1s（整数秒） | 0 |

[CI #34](https://github.com/valuetodays/lanlink/actions/runs/51059155192) attempt 1：Ubuntu 探针通过，Windows artifact 刚上传但下载查询未找到，Windows 探针未执行；attempt 2：下载通过，Windows duplicate first pipe 在最大实例数为 1 时返回 ERROR_PIPE_BUSY (231)，未执行后续断言。因此修正探针的 maxInstances=2，隔离实例容量与 FIRST_PIPE_INSTANCE 语义；#35 真实独占失败为 ACCESS_DENIED (5)，其余断言通过；未跳过任何失败门禁。耗时是探针整段执行，不能外推为 IPC 延迟/吞吐。

P01.01 原生传输选型、契约、两种内核权限负例和最小往返已完成；Linux peer credentials、生产 Rust Windows 适配器、安全取消、真正不同 Windows 账户与跨机远程拒绝等按 .02/.05/.06 验证。C20/C21/C24 不因探针通过而标记产品能力 verified。不新增 Cargo 依赖；下一步 P01.02。最终 PR head 与合并后 CI 见 PR #13 验收评论。
