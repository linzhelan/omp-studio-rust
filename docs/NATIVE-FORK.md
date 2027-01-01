# OMP 原生会话分支
 
基于官方 OMP v19.9.2（commit 7b1cdd452dae9650787ed1a42058ea1ee646d643，`packages/coding-agent/src/modes/rpc/rpc-mode.ts` 的 `fork`，以及 `session/session-manager.ts` 的完整会话 fork）。不是复制 Studio 的消息并启一个空会话。
 
1. 在想分支的对话中，完成任务、审批、队列、待结算快照、定时发送和待发送附件。如果尚未连接 OMP，在对话菜单点击「连接 OMP（准备分支）」，或在上下文管理中连接，等待就绪。连接动作不会自动创建分支。
2. 在左侧对话的「…」菜单中点击「创建原生会话分支」。此操作占用该项目的 I/O 屏障并独占已有 OMP 进程。不会同时启动另一个进程写入同一原生会话。
3. Studio 先确认真实、已落盘且空闲的旧 UUID 与原生 JSONL 文件；调用不带 entryId 的官方 `fork`，核对响应未被取消、实际新 UUID/文件、原生 journal header 的 `parentSession` 和 `forkTrigger`，以及旧文件仍存在、源/分支继承用量一致。关闭独占进程后，才注册新本地会话。核验期间正常窗口关闭请求会提示等待，避免进程和新身份尚未收尾时退出。失败/取消或结果不确定不会伪造新会话或自动重试；如 OMP 已创建文件但返回无法核验，请检查原生历史。
4. 新对话出现在会话列表，模型保留原生完整上下文；Studio 从分支点记录新消息，旧对话的历史、草稿、快照与用量不复制/覆盖。分支菜单「查看分支来源」返回原对话。已核验的源/子文件身份保留到后续连接，文件缺失/身份异常则停止，不会静默新建空的同 UUID 会话。
 
完整原生对话分支仍然保留。另可在对话「…」菜单打开「从原生消息节点分支」：连接空闲 OMP 后点击读取最新节点，通过较早/较新分页浏览；只展示原生 user/assistant 文本摘要、时间、真实 ID，不展示工具参数/结果、思考、图片或任意原始 history JSON。每页最多 24 个原生记录、1024 KiB 回复、每条文本摘要最多 600 字符；超大截断节点不提供选择。只保留当前页和最近 128 个返回游标，较早分页继续可用。原生追加顺序可能包含其他旧路径。

选中某条完整原生消息后点击「确认创建节点分支」。此时重新读取已确认分页，验证同一 leafId、同一 native entry ID、同一原生记录摘要哈希，并重新核对旧 UUID/文件及空闲状态，再通过独占的现有 Agent 发官方 `fork(entryId)`。旧文件与旧本地消息保持独立。节点分支的 `parentSession` 实际是源 JSONL 路径（整分支则为源 UUID）；新文件 header 和该路径均需核实。新原生 leaf 可因正常 activation 元数据不同于所选 ID，因此按真实 parentId 反向核验新活动祖先链（至多 32 页），要求包含同一选定消息，且不含后续用户/助手消息；助手的必要工具结果仅在 toolCallId 确实属于该助手调用时允许。核验失败不注册本地分支，不自动重试。子会话的初始用量以新 native stats 为准，无需等同源会话完整用量；原生源路径和选定节点 ID 作为本地来源记录持久化，后续连接确认真实文件及来源 header，不将 Studio 数组索引冒充 entryId。费用与 Token 以分支时核验的 OMP 原生用量为基线，另记分支实际收到的新回复，避免继承用量重复计入；原生历史压缩后无法可靠归属的额外用量可能低估，不凭空补全。
 
## 本地测试（禁止生产模型请求）
 
`cargo test native_fork` 默认只运行本地身份/状态/统计单测。真实 OMP 测试与 Git AI 测试使用相同隔离的 loopback profile：
 
- 启动 `python3 scripts/rpc-smoke.py --serve-only <新临时agent-directory>`；设置独立 HOME/XDG_*，PI_CODING_AGENT_DIR 指向该目录；使用校验过的官方 v19.9.2 OMP 的绝对路径为 OMP_STUDIO_LOCAL_TEST_RUNTIME。
- HTTP_PROXY、HTTPS_PROXY、ALL_PROXY 指向 http://127.0.0.1:9，NO_PROXY=localhost,127.0.0.1；测试不使用任何真实凭据。
- 执行 `cargo test official_omp_native_fork_loopback -- --ignored --nocapture`。测试使用实际 Agent/RPC 连接和模型 fixture，核对 fork 本身不改变源文件字节、显式重连源时原消息不变（OMP 可追加自身 activation 元数据）、子会话重连后继承上下文且后续新用量不改写源文件。

已用校验 SHA-256 `736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f` 的官方 Linux OMP 与仓库回环 fixture 做协议级实测：实际 native fork 成功；journal v19.9.2 的首行是可选 title slot、第二行是真实 session header；新 UUID/parent/cwd、原字节、15→15 继承 Token 均通过，两会话独立重连并执行分支独立新消息后，源文件不被分支改写。此外，独立 checkout 实际编译/link 整个 GPUI 应用测试目标后，`cargo test native_fork` 结果 3 passed / 1 ignored；以同样隔离回环 profile 执行已编译的 `rpc::native_fork::tests::official_omp_native_fork_loopback`，1 passed（4.36s）。真实 Agent 的完整 fork、打开源/子文件和独立用量全部通过。菜单交互的人工 GUI 验收另行进行。

## 原生 GPUI 实际验证（Linux）

2027-01-02，第四轮集成调试程序在 X11 + 软件 Vulkan、官方 OMP 19.9.2 和孤立 localhost 测试模型下，从一个不含 Git 的新项目开始（全局快照偏好仍为 true）。只对话模式没有工具/扩展 hooks，不要求 Git 快照。实际发送普通消息并收到完整回复/15 Token；点击左侧菜单「创建原生会话分支」，程序显示已确认新分支，实际写入两个不同的 native UUID 与相应原生 JSONL 路径，子项 parent_id 精确匹配原项；原会话两条消息、原用量保持。见 [分支菜单](native-fork-menu.png)、[实际创建确认](native-fork.png)。没有使用商业模型或真实密钥。原生 Rust 协议集成另验证两会话独立重连与分支续聊，不改写源文件。

### 原生节点分支的回环测试

`cargo test native_entries` 覆盖分页、游标、摘要、陈旧叶节点/记录、祖先链、关联工具结果等；`cargo test official_omp_entry_fork_loopback -- --ignored --nocapture` 使用同样已验证的官方 OMP 和隔离 localhost fixture，产生足够多消息跨页，选中较早助手节点，核验源文件保留、子会话只继承该节点之前的上下文、独立用量和真实重连，并要求本地模拟模型收到早期上下文而不收到源会话后续消息。禁止生产模型请求。

已执行官方 Linux OMP v19.9.2 协议级实测：三轮 synthetic loopback 消息，经 before/limit 多页选第一个助手 entry；新 header 的 parentSession 为源 JSONL 路径、新 leaf 为 activation 元数据，子消息仅保留第一轮，源文件字节不变，native token 总量由源 45 变为子 15。同一官方 runtime 另实测最早 user 节点：子会话只保留该用户消息、排除后续助手消息、初始原生 Token 为 0，源字节不变。均未访问生产模型。

独立 checkout 已实际编译/链接完整 Rust/GPUI 0.1.2 测试目标，常规测试 **125 passed / 6 ignored / 0 failed**。对忽略的 `official_omp_entry_fork_loopback` 和 `official_omp_native_fork_loopback` 用同一校验过的官方 OMP、独立 profile 及本地 fixture 运行，**2 passed，8.70 秒**。真实 Rust 测试跨原生分页选取较早助手消息，核验消息 ID 与内容及分支实际原生统计，重新连接父子会话，并要求 mock provider 收到早期消息而不收到后续源会话提示；子会话新请求未修改源文件。完整原生 fork 回归亦通过。菜单实际 GUI 人工点击验收另行进行。

## 分支修改问题 / 重新请求回答（纯文本）

- 普通消息菜单「复制重发（追加）」只把已有文字复制到**当前**会话输入框，再次发送追加新消息，并不是覆盖旧消息。
- 从用户消息菜单「分支修改 / 重答」，或会话菜单的原生历史，按 OMP 原生 ID、时间和摘要选择对应用户节点。Studio 消息序号不能充当原生身份，不会猜测相同文字与节点的对应关系。
- 「确认保留节点分支」仍采用原有 inclusive fork。对于完整、非空、最多 64 KiB 的纯文本用户消息，可改选「确认新分支修改 / 重答」。先用官方 idle-only `fork {entryId}` 核验新的独立原生 UUID、文件、父关系、所选节点及继承用量；随后仅在该新 UUID 上执行官方 `navigate_tree {entryId,summarize:false}`。核验 OMP 的 editorText 哈希与原生消息内容相同、活动 leaf 精确等于所选用户消息的 parent（首节点为 null），并再次验证身份、路径、空闲和用量。不会在来源会话执行 navigate_tree、删除或改写旧消息、不请求 summarization、不自动发送模型、不自动批准工具。原生运行时仍有自身已启用的扩展及权限行为；工作台不绕过。
- 只在完整验证后注册新 Studio 会话，将原问题纯文本放入它的独立输入草稿。原会话和原先草稿、快照、历史用量独立保留，新分支初始新增用量为 0。请从会话列表打开新分支，编辑后或原样按发送获取新回答；这一步才按正常会话方式调用模型，受工具权限、快照与用量计数保护，可能计费。
- 图片、非文本块、空白、过大或不完整节点不可选此操作，仍可保留原生节点。RPC 返回的 editorText 不包括原生编辑器的图片数据，工作台不伪造附件恢复；请在编辑发送前检查文本引用和自行添加所需附件。原附件保留在原生来源，未发送附件不允许无提示丢弃。复杂 prelude 回退不等于直接父节点时拒绝注册；如果 OMP 已创建原生子文件而验证失败，请查原生历史，不自动重试。分支只是对话上下文，不回滚项目工作树。

**实测（Linux，官方 v19.9.2，确定性 localhost 模型）：** Rust `rpc::native_fork::tests::official_omp_edit_branch_loopback` 通过，来源三轮消息中选第二个用户问题、创建并回退独立子会话、得到确切草稿，原 journal 字节不变、原会话草稿及用量不变；新 UUID 独立恢复，明确发送一个本地修改请求后，模型 fixture 断言早期上下文存在、旧问题与后续问题均不在发送历史中、替换请求恰好一次，实际返回验证回复。纯文本、取消、错误哈希、错误 leaf、首节点 null、图片拒绝的单元测试通过。Windows 实机仍待集成验证；没有调用真实商业模型或使用真实账户凭据。

### 第六轮实际 GPUI 端到端验收（Linux）

使用独立 Xvfb 1280×900 桌面、无真实账户凭据的临时 Studio/OMP profile，并使用经 SHA-256 校验的官方 OMP v19.9.2。测试构建 `56a9049069815dee3c7d22849c09b88c6ce60290c475f0530677f31a0edf30ea`，确定性 localhost 模型，HTTP 代理关闭外部访问；以下是软件实际截图。

1. 源原生会话有三轮消息（45 Token），Studio 草稿为 `Keep original source draft`。在第二轮用户消息点击「分支修改 / 重答」，连接 OMP、读取原生历史、选择确切节点 `81ba6ef2`（原问题 `PHASE6_EDIT_TARGET`，早于最后一轮），在确认卡明确点击「确认新分支修改 / 重答」。
2. 提示原生修改分支已确认，打开新 UUID `01a2d399-814f-757c-b30c-e6f4218878dd`，真实输入框预填原问题，0 Token。发送前 localhost 模型 POST 计数始终为原先三次播种请求，确认没有自动请求模型。
3. 将纯文本草稿改为 `PHASE6_EDITED_REQUEST`，明确点击发送。仅增加一个 localhost 模型请求；fixture 当且仅当早期前缀存在、被替换问题与之后的问题均不在用户历史、修改后请求恰好一次时返回 `Edit prefix verified.`。GPUI 实际显示该回复及独立新增 15 Token。原始 native journal SHA-256 与分支前完全一致，回到来源会话可见旧问题、后续问题、原草稿和原 45 Token；未触及真实商业模型。
4. 真实截图暴露一个小问题：长标题在窄侧栏相同前缀难以区分。后续独立 UI 修正将「修改 / 重答」前置到新分支标题；截图对应修正前测试构建。

![真实节点确认](screenshots/phase6-message-edit-confirm.png)

![新分支草稿及零新增用量](screenshots/phase6-message-edit-draft.png)

![修改的模型请求及验证回复](screenshots/phase6-message-edit-answer.png)

![原会话与草稿保持不变](screenshots/phase6-message-edit-source.png)
