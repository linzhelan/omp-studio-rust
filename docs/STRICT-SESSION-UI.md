# 独立严格对话：原生交互原型与验收

**当前仍为独立实验原型，正式入口未启用。** 需要经审核的专用运行时、配置/密钥 GUI 和会话 GUI 全部通过验收后，才可以另行审核发布开关。普通 OMP 会话、普通会话历史和普通 API 凭据不会被这个窗口接管或迁移。

## 完成的受限工作流

- 用户明确审核专用配置 ID、项目、服务商、模型、模型地址与模型限制，再明确启动新的独立会话。
- 单独的原生 GPUI 窗口。后台 worker 独占验证过的 Manager/Profile/StrictSession 和一次性 Approval 对象，UI 只传递受限命令；不会读取 API Key、发送原始 RPC、调用普通 Agent 或自动回退。
- 支持纯文本任务与真实 assistant 文本增量/最终消息（本窗口显示有界，不更改运行时上下文）。输入法组合阶段不发送；已匹配且确切成功的原生 prompt response 则记录发送并清空输入，单纯写入子进程管道不算确认。
- 一次性关联的文件读取/写入；读取展示项目内确切相对路径，写入展示确切、完整的拟写入内容（空格、不可见字符与换行提供可辨认的转义），非原文件 diff。写入必须明确确认已核对全部内容，再主动一次性批准。过大、不能完整审核的写入只可拒绝；不会截断后批准。
- 不支持并发重叠审批；遇到无法唯一呈现的审批、重复响应、已作出决定的同一调用再次出现审批、协议/身份不符时断开且不自动重试。
- 发送等待确认、执行、逐次审批、停止与断开、正常退出、失败都有独立状态。停止期间已有批准操作不能保证撤销；未知结果不会自动重试。未收到正向原生回复的输入保留并标记为未确认。
- 普通 Studio 不持久化此处消息或密钥。窗口关闭后不恢复此处对话历史；仅专用 Runtime 自身可能保留原生记录，目前无安全恢复入口。明确不支持 shell、MCP、Skills、附件、@ 引用、/ 指令、OAuth、自动授权、普通 Agent 回退、直接快照恢复或完整代码 diff；这也不是操作系统沙箱。

## 当前实际验收

基线源码提交 `a6b2c5a65a032ef0006b4eafabdca48e62535cf1`，严格 Runtime 的正向确认和一次性调用边界增加了可复现的测试。

- [Windows hosted CI #53233652024](https://github.com/linzhelan/omp-studio-rust/actions/runs/53233652024) 成功：格式、全部目标编译和严格 UI 的门禁/显示/消息提取单元测试均通过。该 CI 本身不宣称实际 Windows 运行时 UI 全链路验收。
- Linux 全部目标检查、应用测试二进制链接通过。实际本地隔离合成子进程回归 `strict_prompt_receipt_and_decided_call_cannot_be_replayed` 1 项通过、0 失败、1.39 秒；缺少正向回复时不宣称已确认、重复回复拒绝、同一个已决定调用的新审批拒绝、无写入。
- Linux Xvfb 的正式 GPUI 严格会话窗口（不是设计稿或浏览器替代）：`actual_native_strict_session_ui_read_write_and_deny` 1 项通过、0 失败、7.82 秒。实际复用已导入的合成专用配置，进行明确启动、组合文本防误发送、合成真实 RPC 文本增量、已匹配正向回复才清空输入、确切读取、拒绝写入（文件不存在）、查看并确认完整内容后批准写入（确切文件内容存在）、拒绝过期审批 ID、正常关闭并核验配置 lease 释放。重新打开专用配置后模拟缺少原生回复，保留输入并显示未确认而非已发送。另一次新会话在写入审批等待时停止，实际合成协议中止与退出确认，无文件变动。
- Linux 使用测试内置固定合成进程和合成密钥，不代表真正的 OS vault、外部模型或物理输入法。真实审核的 Windows 实验 Runtime/本地模拟模型端点的完整 GUI 配置→严格会话路径仍需要独立 hosted 验收，生产 gate 未变更。

复现（Linux 需实际 X11/Wayland 图形环境和 Python3，仅测试 fixture，不使用普通用户配置）：

```sh
cargo test --locked strict_prompt_receipt_and_decided_call_cannot_be_replayed -- --ignored --nocapture
cargo test --locked actual_native_strict_session_ui_read_write_and_deny -- --ignored --nocapture
```

日志摘录：

```text
test rpc::strict_runtime::tests::strict_prompt_receipt_and_decided_call_cannot_be_replayed ... ok
test result: ok. 1 passed; 0 failed; 220 filtered out; finished in 1.39s

Native strict Studio window: reviewed startup, IME-safe send, linked read approval, denied write, acknowledged exact write, stale review rejection, normal close/profile lease, unacknowledged draft preserved, stop during pending approval verified.
test strict_session_ui::native_fixture_tests::actual_native_strict_session_ui_read_write_and_deny ... ok
test result: ok. 1 passed; 0 failed; 220 filtered out; finished in 7.82s
```


### 原生窗口紧凑布局复验

最终原型源码 `e9fd604b754c26482805b7a323a4d89f0d21d25f` 在真实可见 Linux GPUI 窗口完成 860×740 与 620×600 逻辑像素原生 resize。实测发现旧布局在审批卡片较高时会截住下方停止/断开控件；修复为审批卡片跟随可滚动消息区域，有固定的待审批提示和「查看审批」定位按钮，停止/取消连接始终留在窗口底部。小窗口需要在审批区域上下滚动核对完整内容，不能把可见的按钮当成已审核内容。最终合成实际原生窗口测试 1 项通过、0 失败、18.17 秒（稳定渲染、两次原生尺寸调整及截图时间包含在内）。

以下为运行同一次测试捕获的真实原生窗口，测试项目、配置 ID、模型地址均为合成且已隔离，没有真实密钥、真实账户、实际模型服务或真实项目数据；不是设计稿。宽窗口展示完整短写入内容，批准按钮在明确核对前禁用；紧凑窗口展示滚动区域与仍可触达的停止/取消控件。

![实际原生严格会话写入审批，860×740](strict-session-write-linux.png)

![实际原生严格会话紧凑窗口，620×600](strict-session-compact-linux.png)

本轮另一次 Windows 独立 [CI #53234345630](https://github.com/linzhelan/omp-studio-rust/actions/runs/53234345630) 对同一最终原型源码执行格式、all-target 编译、门禁和展示单元测试。实际 Windows 端 GUI 配置与会话全链路验收由独立 hosted fixture 接续，未在此文档预先宣称通过。
