# P03.05A5 · 集中验收前的本机检查

范围是 Windows x64、Ubuntu x64 的同版本三程序候选。只检查配套、离线构建身份和可选的本机默认关闭状态。此处不传入 IP、接口或正文，不建立 LAN 授权，不操作编号文件。普通账户及真实双端验收继续暂缓。Windows D2c 私网正例通过前，不启动 Windows 文本。

## 1. 取件

从 [综合验收记录](../../docs/31-phase-03-integrated-acceptance.md) 中固定的两次独立 main 运行，各下载本平台一个原始 ZIP。以 [candidate.json](candidate.json) 的完整提交、run、attempt、artifact ID 和 SHA-256 为准。将产品 ZIP 命名为 product.zip，Desktop ZIP 命名为 desktop.zip，保留压缩包原字节。下面约定它们位于用户主目录的 lanlink-p03 目录。缺件、过期且无可信原包或校验失败时停止。不要编辑固定值、重打包或借用 P02 #249。

在可信检出的仓库根目录、普通专用账户中执行。使用原生 Python 3，Windows 用 Git Bash，Ubuntu 用 Bash。脚本只依赖标准库，解压位置为私有临时目录，需允许执行受信任的候选。不要将私有目录、日志或原始终端输出上传到公开仓库。

## 2. 单行命令

先只核对配套与实际构建身份。预计 5～20 秒，首次磁盘检查可能更久。此模式不启动服务。

Windows Git Bash

```bash
python tools/p03-05/verify.py "$HOME/lanlink-p03/product.zip" "$HOME/lanlink-p03/desktop.zip" --report "$HOME/lanlink-p03/identity.json"
```

Ubuntu

```bash
python3 tools/p03-05/verify.py "$HOME/lanlink-p03/product.zip" "$HOME/lanlink-p03/desktop.zip" --report "$HOME/lanlink-p03/identity.json"
```

集中验收时再执行以下三轮本机预检。先确认专用账户没有其他 LanLink 实例，测试期间无人共用。预计 10～60 秒，不含下载。只会启动默认关闭的前台服务，每轮检查后停止并核实服务消失。普通 CLI 和 Desktop 均通过 IPC 读取状态，显式 CLI 收件必须拒绝。默认一轮，允许指定 1～10 轮。

Windows Git Bash

```bash
python tools/p03-05/verify.py "$HOME/lanlink-p03/product.zip" "$HOME/lanlink-p03/desktop.zip" --preflight --isolated-account --rounds 3 --report "$HOME/lanlink-p03/local.json"
```

Ubuntu

```bash
python3 tools/p03-05/verify.py "$HOME/lanlink-p03/product.zip" "$HOME/lanlink-p03/desktop.zip" --preflight --isolated-account --rounds 3 --report "$HOME/lanlink-p03/local.json"
```

## 3. 报告与后续

- 退出 0 才可计为所执行项目通过。报告使用新文件，重测换一个文件名。省略 --report 时读终端 [END] 后的 JSON。报告包含 UTC 起止时间、单调计时秒数、平台、校验过格式的候选标识、已成功各轮耗时和阶段结果。step 为 blocked 时先检查前提，report_failed 表示报告写入失败。不得据此覆盖旧报告或跳过失败。
- 离线模式的 disabled_ipc 和两种模式的 network 均为 not_run。三轮只观察状态与资源重获，不推断 LAN 成功率、消息时延、长期稳定性或桌面资源用量。
- 真实验收前在两台机器重新枚举地址和接口，逐项确认测试身份、指定对端、私有网络、授权隔离范围及持久编号历史。旧身份和遗失编号历史不得重新初始化。未确认时停止。保留双方版本、方向、入口、实际结果和脱敏证据，不收集真实聊天内容、机器名或网络明细。
- 后续按 [P03 文本计划](../../docs/26-phase-03-implementation-plan.md) 与 [Desktop 计划](../../docs/27-desktop-06a-conversation.md) 分项执行双向 GUI/CLI、中文输入法、系统提示、托盘与显示体验。P02.07B3、飞秋和真实断链仍按 [P02 原计划](../../docs/24-phase-02-target-acceptance.md) 独立验收。
