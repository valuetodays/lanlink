# EXP-01 · 第一个 TCP Socket 实验

状态：planned（仅实验设计，无代码、无真实运行结果）。

## 目标

不依赖 Tokio 或 HTTP 框架，用 Rust std::net 理解 TCP 建连、双向字节流、ACK、半关闭、EOF 与连接释放。依赖 EXP-00 网络基线。暂不验证分帧、性能、加密。

## 假设

- H1：连接建立通常可见 SYN → SYN/ACK → ACK。
- H2：客户端发送 11 字节 ASCII Hello World，服务端收到相同内容并回送；TCP ACK 确认字节序列，并非应用 ACK。
- H3：客户端 shutdown(Write) 后仍可读服务端数据；服务端在读完已发送数据后看到 EOF。
- H4：目标可达但无监听且无丢弃规则时，连接通常被拒绝；静默丢弃则可能超时。实际结果以抓包为准。

## A. 最小代码任务（后续实施）

建立独立 Cargo package tcp-basic，包含 src/bin/server.rs 和 src/bin/client.rs。仅使用 std::net::{TcpListener,TcpStream,Shutdown}、std::io::{Read,Write}、Duration。监听地址和连接地址作为参数；默认 loopback 127.0.0.1:9000。实验允许通过显式参数绑定受控 VM 接口 IP。设置连接、读写超时和最大接收量（例如 4096 字节）。不假设一次 read 能读完整字符串。

服务端：bind → accept → 设置超时 → 循环 read 直到 EOF 或上限 → 打印内容/字节数 → write_all 回送 → shutdown(Write) → 退出。客户端：connect_timeout → 设置超时 → write_all 11 字节 → shutdown(Write) → 循环 read 直到 EOF 或上限 → 检查回送 → 退出。日志打印本地/远端 socket 地址、动作、字节数、错误与相对耗时。两端都设置超时；使用受控合成数据。

预期命令（实现参数接口之后使用，当前不可直接运行）：

```bash
cargo run --bin server -- 127.0.0.1:9000
cargo run --bin client -- 127.0.0.1:9000
```

## B. 本机验证（V2）

1. 确认 9000 空闲，启动 server。
2. Ubuntu 另一个终端抓 loopback：sudo tcpdump -i lo -nn -S -tttt -vv 'tcp port 9000'。
3. 启动 client，核对日志的 11 字节和原样回送。
4. 停止抓包；逐行解释 SYN、SYN/ACK、ACK、payload、FIN；某些 ACK 可合并，关闭顺序不强求固定四个独立包。
5. 使用 ss -tn state time-wait 查看是否有相关连接状态；TIME_WAIT 可能很快消失或不出现在预期端，结合关闭方向解释。

## C. 双端验证（V3）

Ubuntu server 绑定实际 VM IPv4:9000，Windows client 指向该地址（不要照抄示例 IP）。先打开 Ubuntu tcpdump（实际接口）与 Windows Wireshark（实际 VM 网卡），再发起连接。可单独运行 Test-NetConnection <VM-IP> -Port 9000 诊断，但应重新启动单连接 server，并重新开始实验抓包，避免把探测连接误当作业务连接。

```bash
sudo tcpdump -i ens33 -nn -S -tttt -vv 'tcp port 9000'
```

保存独立实验 pcap（仅本地），两个方向的日志和最小脱敏报文。对照客户端临时端口与服务端 9000，记录两个方向 seq、ack、payload 长度、flags 与时间关系。

## D. 对照实验

| 用例 | 修改 | 预期 |
| --- | --- | --- |
| T1 | 不启动 server，直接连接 | Connection refused 或按网络策略超时；解释 RST/无响应 |
| T2 | 改发两段 Hello 和空格+World | 应用接收仍为 11 字节；不能要求 TCP 分段/读取次数固定 |
| T3 | 客户端写后不做 shutdown，等待回送 | 服务端等待 EOF，双方超时；说明应用协议边界必要性 |
| T4 | 服务端等待时中止进程 | 记录 EOF/RST 或其他实际错误，不预设唯一结果 |
| T5 | 受控规则静默丢弃实验端口流量（可选） | 连接超时或重传；仅隔离环境执行并恢复规则 |

每次恢复基线、重新运行 server，至少重复正常路径三次；每个故障记录真实日志和抓包。若无安全隔离条件则跳过 T5，写明原因。

## E. 完成条件

- [ ] 两端编译通过并可独立运行。
- [ ] loopback 与双端正常路径均通过，实际发送/回送字节一致。
- [ ] 能从抓包解释三次握手、seq/ack 递进、数据方向、半关闭与 EOF。
- [ ] 能解释为什么 SYN/FIN 各占用一个序列号、纯 ACK 通常不消耗序列空间。
- [ ] T1–T4 已执行并记录；T5 执行或标注不适用。
- [ ] 区分 TCP ACK、write_all 成功和应用处理确认。
- [ ] 按 [模板](../TEMPLATE.md) 提交脱敏记录，更新 C01 实际验证状态与限制。

关联后续实验 EXP-02 UDP；按产品需求选择下一项，桌面框架实验可独立推进。
