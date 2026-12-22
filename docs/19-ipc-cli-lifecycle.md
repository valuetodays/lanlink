# 19 · P01.03 正式 IPC 与 CLI 生命周期

状态：P01.03A 已提交实现，待 CI；B/C 待实施。基线 main `ab14b6df932d5d787bd4b2b54f920c854c548462`（P01.02 双平台 CI #54 成功）。仅本机 IPC；不实现 LAN 消息、订阅、GUI 或系统服务安装。

## 分步实施

| 子任务 | 交付 | 验收 |
| --- | --- | --- |
| P01.03A | Core 中共享正式生命周期 codec 与 framing，Daemon 改用该 API | 严格 v1 请求/响应、分片、超界、版本、关联、重复字段、合法 JSON 转义；实际双平台 daemon |
| P01.03B | 生产本机 IPC 客户端 | Linux SO_PEERCRED、Windows 已打开 handle 的 owner SID；最小权限和 Identification SQOS；连接 3s、交换 5s，不回退 TCP；状态/停止、拒绝和超时 |
| P01.03C | CLI start/status/stop | 双语法、后台启动/就绪、正常停止与收敛、重复启动、状态、稳定退出码及文本/JSON、文件日志不污染 stdout |

## A：协议与依赖

- 复用 [v1 契约](17-local-ipc-contract.md) 的 4 字节大端长度和 1–65536 字节 UTF-8 JSON。保留请求/响应字段及原有顺序编码（解析不依赖顺序）；合法 JSON 转义接收，例如 st\\u0061tus；解码后 request_id/method 必须是 1–64 ASCII 字母/数字或 -/_。生命周期 params 仅允许空对象，后续方法以显式结构扩展。不接受非对象、重复/未知字段、额外尾随内容、无效 UTF-8、非法版本/kind、非整数版本、未知状态/错误码、响应 ID 不符，以及 ok 与 result/error 不一致或显式 null。坏帧、未知版本、未知 kind 不向对端发送响应；格式有效但 method 未知返回 UNKNOWN_METHOD。解析错误仅暴露固定字符串，不包含正文。
- 使用锁定 Serde 1.0.230、serde_json 1.0.157（raw_value，用于精确校验嵌套对象与缺失/显式 null），移除 B3 自写 JSON 子集 parser。已有 serde_core/serde_derive 版本保留；新增运行时依赖 serde、serde_json 及必要间接 itoa/memchr/zmij，不引入 IO runtime。通过 crates.io 官方索引核对版本/校验和；由于当前本机无 cargo，锁条目依据注册表元数据构造，由 CI cargo metadata --locked 及后续 locked 构建实际验证。
- 不使用 Value 默认对象映射覆盖重复键；顶层与嵌套用 deny_unknown_fields 的 typed struct，且预检查 JSON object，避免结构体数组表示；RawValue 保存字段存在性并再次严格解码。Core 不含 unsafe、OS API 或网络监听；共享 read_frame/write_frame 先校验长度再分配，完整读/写使用同一个单调截止，不因字节到达重置，超期后不接受迟到完成。连接预算提供共享常量但尚未应用到生产客户端，留 B。
- 保留 B3 的原生端点、权限、串行连接和成功写完 stop response 后退出策略；不承诺 32 并发、完整事件 schema、客户端或用户 CLI 已可用。未知版本对端关闭而非错误响应，作为兼容限制记录；B 根据实际响应/断连区分可辨错误，不虚构对端版本。
- 依据 [RFC 8259](https://www.rfc-editor.org/rfc/rfc8259)、[Serde container attributes](https://serde.rs/container-attrs.html)、[serde_json RawValue](https://docs.rs/serde_json/1.0.157/serde_json/value/struct.RawValue.html)、[crates.io index](https://github.com/rust-lang/crates.io-index)。Serde 是通用协议解析依赖而非 LAN 传输或 GUI 选型。

## 验证

`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`cargo test --workspace --all-targets --all-features --locked`；Linux/Windows 既有真实 Release Daemon 脚本扩充合法 JSON 转义、重复转义键、未知版本、错误 params 类型与后续状态请求成功。最终以 PR 双平台及 main CI 为准，未执行的测试不标已通过。
