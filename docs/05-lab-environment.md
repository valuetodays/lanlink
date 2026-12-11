# 05 · 网络实验环境

## 1. 拓扑与工具

建议 Windows 宿主机 + VMware Ubuntu VM，先使用现有 NAT 虚拟网段，必要时再在授权环境切换桥接或独立实验交换机。以下地址均为示例，应以实际环境为准。NAT VM 与宿主可通信不代表广播会穿越 NAT 或到达物理 LAN。

Windows：Rust stable、Git、Wireshark（安装 Npcap）、PowerShell 或 CMD。Ubuntu：Rust stable、tcpdump、iproute2、iputils-ping，故障实验才安装必要工具。

Ubuntu 安装诊断工具：

```bash
sudo apt update
sudo apt install tcpdump iproute2 iputils-ping
rustc --version
cargo --version
tcpdump --version
```

## 2. 建立网络基线（EXP-00）

Windows PowerShell：

```powershell
ipconfig /all
Get-NetIPConfiguration
Get-NetRoute -AddressFamily IPv4
Get-NetNeighbor -AddressFamily IPv4
Get-NetTCPConnection -State Listen
```

Ubuntu：

```bash
ip -br addr
ip route
ip neigh
ss -lntup
tcpdump -D
```

记录双方 IPv4、掩码、网卡名、路由与虚拟网络模式；用实际对端地址 ping（失败不必然表示 TCP 不通）。端口监听后在 Windows 执行 Test-NetConnection <Ubuntu-IP> -Port 9000。确认 Linux 防火墙、Windows 防火墙和 VMware 虚拟网卡；只为实验源地址/端口设置必要允许规则，不关闭整机防火墙。

## 3. 抓包方法

Ubuntu 先查看接口，再选择实际接口（例如 ens33）：

```bash
sudo tcpdump -i ens33 -nn -tttt -S -vv 'tcp port 9000'
sudo tcpdump -i ens33 -nn -s 0 -w exp01.pcap 'tcp port 9000'
tcpdump -nn -tttt -S -r exp01.pcap
sudo tcpdump -i ens33 -nn 'arp or icmp'
sudo tcpdump -i ens33 -nn 'udp port 9001'
```

-i any 可用于初步定位，但可能包含多接口流量；具体二层分析选实际接口。-nn 禁用名称和服务名解析，-S 显示绝对 TCP 序列号，-s 0 保存完整报文（只用于合成测试数据）。Ctrl+C 结束抓包；记录 captured / dropped 统计。

Windows Wireshark 选实际通信接口（VMware NAT 通常对应 VMnet8，以路由为准）。捕获过滤器可用 tcp port 9000；显示过滤器可用 tcp.port == 9000、udp.port == 9001、arp、icmp、tcp.flags.syn == 1。Follow TCP Stream 只用于自己的合成明文实验。

## 4. 排查顺序

接口与地址 → 路由与邻居 → 防火墙 → 监听地址/端口 → SYN/SYN-ACK/RST → 应用日志与帧。抓包未见报文先检查接口和过滤器；网卡 offload 可能使本机所见分段或校验和与线上实际不同，不能直接判断损坏。

## 5. 安全边界

仅在自有或授权实验设备上运行；不得在生产网络随意做广播风暴、限速、丢包或关闭接口。实验端口 9000 TCP、9001 UDP 仅作默认示例，冲突时改用空闲端口。原始抓包与含敏感信息的日志不进入公开仓库。
