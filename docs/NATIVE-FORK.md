# OMP 原生会话分支
 
基于官方 OMP v19.9.2（commit 7b1cdd452dae9650787ed1a42058ea1ee646d643，`packages/coding-agent/src/modes/rpc/rpc-mode.ts` 的 `fork`，以及 `session/session-manager.ts` 的完整会话 fork）。不是复制 Studio 的消息并启一个空会话。
 
1. 在想分支的对话中，完成任务、审批、队列、待结算快照、定时发送和待发送附件。如果尚未连接 OMP，在对话菜单点击「连接 OMP（准备分支）」，或在上下文管理中连接，等待就绪。连接动作不会自动创建分支。
2. 在左侧对话的「…」菜单中点击「创建原生会话分支」。此操作占用该项目的 I/O 屏障并独占已有 OMP 进程。不会同时启动另一个进程写入同一原生会话。
3. Studio 先确认真实、已落盘且空闲的旧 UUID 与原生 JSONL 文件；调用不带 entryId 的官方 `fork`，核对响应未被取消、实际新 UUID/文件、原生 journal header 的 `parentSession` 和 `forkTrigger`，以及旧文件仍存在、源/分支继承用量一致。关闭独占进程后，才注册新本地会话。核验期间正常窗口关闭请求会提示等待，避免进程和新身份尚未收尾时退出。失败/取消或结果不确定不会伪造新会话或自动重试；如 OMP 已创建文件但返回无法核验，请检查原生历史。
4. 新对话出现在会话列表，模型保留原生完整上下文；Studio 从分支点记录新消息，旧对话的历史、草稿、快照与用量不复制/覆盖。分支菜单「查看分支来源」返回原对话。已核验的源/子文件身份保留到后续连接，文件缺失/身份异常则停止，不会静默新建空的同 UUID 会话。
 
现版只支持完整原生对话分支，未将 Studio 消息数组索引冒充原生 entryId。费用与 Token 以分支时核验的 OMP 原生用量为基线，另记分支实际收到的新回复，避免继承用量重复计入；原生历史压缩后无法可靠归属的额外用量可能低估，不凭空补全。
 
## 本地测试（禁止生产模型请求）
 
`cargo test native_fork` 默认只运行本地身份/状态/统计单测。真实 OMP 测试与 Git AI 测试使用相同隔离的 loopback profile：
 
- 启动 `python3 scripts/rpc-smoke.py --serve-only <新临时agent-directory>`；设置独立 HOME/XDG_*，PI_CODING_AGENT_DIR 指向该目录；使用校验过的官方 v19.9.2 OMP 的绝对路径为 OMP_STUDIO_LOCAL_TEST_RUNTIME。
- HTTP_PROXY、HTTPS_PROXY、ALL_PROXY 指向 http://127.0.0.1:9，NO_PROXY=localhost,127.0.0.1；测试不使用任何真实凭据。
- 执行 `cargo test official_omp_native_fork_loopback -- --ignored --nocapture`。测试使用实际 Agent/RPC 连接和模型 fixture，核对 fork 本身不改变源文件字节、显式重连源时原消息不变（OMP 可追加自身 activation 元数据）、子会话重连后继承上下文且后续新用量不改写源文件。

已用校验 SHA-256 `736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f` 的官方 Linux OMP 与仓库回环 fixture 做协议级实测：实际 native fork 成功；journal v19.9.2 的首行是可选 title slot、第二行是真实 session header；新 UUID/parent/cwd、原字节、15→15 继承 Token 均通过，两会话独立重连并执行分支独立新消息后，源文件不被分支改写。此外，独立 checkout 实际编译/link 整个 GPUI 应用测试目标后，`cargo test native_fork` 结果 3 passed / 1 ignored；以同样隔离回环 profile 执行已编译的 `rpc::native_fork::tests::official_omp_native_fork_loopback`，1 passed（4.36s）。真实 Agent 的完整 fork、打开源/子文件和独立用量全部通过。菜单交互的人工 GUI 验收另行进行。

## 原生 GPUI 实际验证（Linux）

2027-01-02，第四轮集成调试程序在 X11 + 软件 Vulkan、官方 OMP 19.9.2 和孤立 localhost 测试模型下，从一个不含 Git 的新项目开始（全局快照偏好仍为 true）。只对话模式没有工具/扩展 hooks，不要求 Git 快照。实际发送普通消息并收到完整回复/15 Token；点击左侧菜单「创建原生会话分支」，程序显示已确认新分支，实际写入两个不同的 native UUID 与相应原生 JSONL 路径，子项 parent_id 精确匹配原项；原会话两条消息、原用量保持。见 [分支菜单](native-fork-menu.png)、[实际创建确认](native-fork.png)。没有使用商业模型或真实密钥。原生 Rust 协议集成另验证两会话独立重连与分支续聊，不改写源文件。
