# 功能完成情况

## 功能基线总览（第十三版 0.1.11，后续版本详见文末）

以下是现有工作台的**实际可用范围与未完成边界**。已验证分为生产代码自动化、官方 Runtime 本地回环、真实 GPUI 点击和 Windows hosted 实机；不能相互替代。未使用真实商业账号、收费模型或用户设备来测试。独立实验不等于已随正式版本交付。

| 优先级 / 模块 | 已实现、实测依据 | 仍需完善 / 不宣称完成 |
| --- | --- | --- |
| P0 Runtime | 固定官方 OMP 随 Windows 包、检测、指定路径、下载校验、独立安装/明确选用/回滚、真实会话恢复、阻断无效审批；实际 Windows Runtime 安装诊断及 Linux GPUI 验证 | 自动更新不会覆盖运行中二进制；第八轮真实断线 journal 身份核验和拒绝空上下文；其它外部 Runtime 兼容继续覆盖 |
| P0 AI 对话 | 真实流式消息、思考/工具/审批、Markdown、图片、费用统计、分页/搜索、独立窗口、原生完整/消息节点/修改问题分支；真实官方 OMP localhost 多项 smoke | 未按真实商业账号验证完整输出差异；原生接口不支持的图片分支/复杂表单等不伪造 |
| P0 输入 | 多行、Enter/Shift+Enter、独立草稿、原生指令/文件/Agent 引用、图片预览、显式压缩、模型能力与动态帧预算；真实拖拽/vision/text-only 验证 | Windows 合成原生输入防护已实测；用户真机中文 IME、粘贴在多平台的完整体验及官方入站 1MiB 推荐上限；大文本引用是截断预览，不是自动全文 |
| P0 模型和凭据 | 图形服务商与模型配置、环境变量引用、连接测试、收藏/默认模型、账号清单、独立官方登录入口（第七轮，Windows Console 实测）、真实目录元数据和精确手动模型编辑/删除（第八轮）；本地模型实测；0.1.9 已开放 Windows x64 可选独立加密密钥图形配置，已通过真实 Windows 安装/新专属凭据/模型配置/流式审批全流程 | 普通 OMP 仍存在上游明文回退/环境继承；严格模式不支持 Shell/MCP/Skills/OAuth、原生 Anthropic/Gemini、复杂模型选项或完整会话恢复；真实商业模型与用户设备未验 |
| P0 项目/会话 | 项目分组/收藏/归档/独立草稿/并行运行/原生分支/恢复布局；真实父子会话与原日志保留、后台审批/结束提醒（第七轮实际双会话 GUI）、同会话独立窗口唯一性及草稿保持（第八轮实际原生测试） | 应用内通知不等于系统通知，应用关闭后无运行任务 |
| P0/P1 修改审查与快照 | 普通目录无 Git 的真实审批写入、审查/恢复备份；Git 项目已有修改保护、行级左右 Diff、精确新侧行导航（第八轮真实 GUI）、拒绝不明路径/冲突 | 二进制、超限文本、隐私/排除路径不纳入；外部编辑归因不能保证；Windows 用户真实文件系统边界继续验收 |
| P1 文件与 Git | 真目录树/全局搜索/多标签编辑/行号/查找替换/校验外部改动、真实 Git 状态/分支/暂存/提交历史/AI 提交说明；第七轮新增结构化工作树与文件操作 | 第七轮实际 Linux 工作树 GUI 与右键操作验收通过；外部编辑器实机待验，Linux 外部默认编辑不盲目运行；无需完整 IDE/LSP |
| P1 终端 | portable-pty/vt100，多标签/复制选择/动态尺寸/ANSI，真实 Windows ConPTY 中文/色彩/尺寸/退出/重启、终端选区经确认保留为 AI 草稿（第九轮） | 第十轮真实 Windows native ConPTY 焦点快捷键不被工作台截获；用户实际 IME/PowerShell 5.1 环境、所有终端应用兼容未覆盖 |
| P1 Agent Hub | 原生子 Agent 运行状态、实时输出、父子关联与支持范围内的暂停/恢复/补充/停止，官方 localhost 验证 | 不伪造原生未支持的独立任务接口 |
| P1 MCP 与 Skills | 真配置管理、独立 MCP 测试、当前已运行会话工具/prompt、真实 EOF 重连、全局/项目 Skills 安装/启停/编辑/调用/备份、真实插件清单和覆盖状态（第八轮），实际 GUI 与 RPC、逐服务有界诊断记录（第九轮）；第十轮真实 GUI 按准确作用域启停原生 marketplace 插件，过时状态拒绝 | MCP 逐服务在线/进程/日志不可从当前 RPC 可靠获取；未测试用户未指定远端服务，插件市场暂缓 |
| P2 软件体验 | Windows 原生浅色三栏、持久布局、13 类设置、真实用量、快捷键、实际 Windows 安装/卸载/上一版升级、真实固定 Runtime、官方发行校验和更新检测；第七轮保存验证及安全退出交接、第九轮可选新手提示 | 无物理 Windows 多 DPI/IME 数据；不自动执行未确认的安装器；未宣称硬件 GPU 的低 CPU 或内存 |
| P2 性能 | 实测 100003 历史的分页/搜索，异步 IO，低空闲 CPU；第七轮聚焦成本证实 Linux 软件 Vulkan 约 2Hz 正常 caret 全场呈现，无重复动画循环证据 | Windows 0.1.5 与 0.1.6 hosted 实际 idle/first visible HWND 已测；完整渲染、硬件 GPU 和用户设备待测；不通过关闭输入动画伪造跑分 |

原版非核心 Web/远程/语音/屏幕共享等按用户范围暂不扩展。后文保留每一轮的详细代码、实机截图、命令和发布链接。

基线审计：Rust `3d411c5`，参考原版 `2cd5449`。以下为源码/既有 README 中可见的基线能力；没有因此声称本轮构建或真机验证通过。审计状态：**已有**＝实现存在待回归；**部分**＝流程存在但有限制；**待实现**＝本轮尚未实现；**暂缓**＝明确不属于本阶段。后续附提交或测试报告。

| 优先 | 模块 | 基线状态 | 现有实现 / 主要差距 |
| --- | --- | --- | --- |
| P0 | OMP Runtime | 部分 | 官方 JSONL RPC、会话/模型命令；需验证非阻塞写入、终态、审批关联、启动/崩溃/恢复诊断及安装/升级。原版补丁专用 RPC 不视为等价。 |
| P0 | 对话与流式展示 | 部分 | Markdown 已完成消息、实时片段、工具结果、折叠；流式及独立窗口可用性、结构化工具/思考、时间/费用、长内容/滚动需完善。 |
| P0 | 对话操作 | 部分 | 停止、排队、历史、归档、复制；编辑/重发/分支、上下文压缩/清理、引用及搜索需核对官方支持。 |
| P0 | 工具审批 | 部分 | 确认、单选、输入；请求 ID 的关联、取消/陈旧回调及结构化多选/表单需核对协议。无权限绕过。 |
| P0 | 输入 | 部分 | 多行、单会话草稿、小型附件及模型设置；IME 快捷键、附件预检与路径验证、文件引用、命令建议、大文件需协议验证。 |
| P0 | 模型、凭证与服务商 | 部分 | Runtime 模型列表、CLI OAuth 登录；图形模型配置/收藏/独立模型、安全密钥、连接测试、服务商自定义和多账号需核对真实 OMP 文档。 |
| P0 | 项目/会话 | 部分 | 最近项目、多会话、历史归档、独立窗口；分组、置顶/收藏、真实状态、恢复上次项目/会话与布局、会话管理。 |
| P0 | AI 修改审查 | 部分 | 可选 Git 跟踪文本快照及编辑比较；需记录前后清单、新增删除、差异统计、保护已有更改、安全恢复/备份、并行归因限制。 |
| P1 | 文件 | 部分 | 索引/内容检索、预览/编辑、保存前外部更改校验；基线 500 文件/2 MB 编辑限制、按需树、全局检索、Git 标识、多标签/外部打开/引用。 |
| P1 | Git | 部分 | 状态、差异、暂存/撤出、提交、日志/工作树；分支切换、显式同步、提交详情、命令防注入、异步状态。 |
| P1 | 终端 | 部分 | portable-pty/vt100、多终端、SSH/WSL 入口；动态尺寸、滚动、Unicode/IME/键盘、剪贴板/选择、重启。 |
| P1 | Agent Hub | 部分 | 子 Agent 查询/停止；需真实树层级、活动状态、进度/输出、失败、按协议支持的控制。 |
| P1 | MCP | 部分 | OMP 配置/入口待核对；图形安全配置、服务状态/连接、工具、日志和项目级范围需实现或诚实显示限制。 |
| P1 | Skills | 待实现 | 本地/项目/全局列表、详情、安装、更新、卸载及基本插件管理，以 OMP 真实格式为准。 |
| P1 | 代码快照恢复 | 部分 | 基线限已跟踪文本，默认关闭；新增/修改/删除、审核基线校验、选择性恢复、存储上限/清理及备份。 |
| P2 | 首页及统计 | 部分 | 最近项目及会话、7/30 天统计；真实运行状态/用量/费用、快捷入口；无历史会话时可关闭的三步新手提示（本地 Runtime、实际项目、已选默认 vs 本次实际模型测试），[首次使用说明](FIRST-RUN.md)。 |
| P2 | 设置与布局 | 部分 | 浅色主题、侧栏折叠/若干页面/分屏；统一 Fluent 风格、三栏可调与布局持久化，设置分类真实生效。 |
| P2 | 快捷键 | 部分 | 基线组合键提交、部分 UI 控制；应用级快捷键必须不干扰终端与 IME。 |
| P2 | 性能/稳定性 | 部分 | 后台任务和基本原子存储；高频重绘、流式积累、长列表、持久化锁、后台 IO 与错误/退出清理。 |
| P2 | Windows 交付/更新 | 部分 | Actions 便携包、固定 OMP 19.9.2 SHA-256；完整门禁、图标/版本、可靠安装/更新和可下载产物、实际不同 DPI 安装验证。 |
| 保留 | 定时任务、独立窗口、SSH/WSL 入口 | 已有 | 维持现有基本能力；不扩展为复杂平台。 |
| 暂缓 | Web、内嵌浏览器/电脑操作、语音、复杂窗口、完整远程开发、IDE、市场及原版数据迁移 | 暂缓 | 只保留已有入口，不新增非核心功能。 |

## 本轮验证记录

| 检查 | 状态 |
| --- | --- |
| 阅读源码、参考原版协议边界 | 已审计，代码模块正在开发 |
| cargo fmt --check / check --all-targets / clippy --all-targets / test --locked / build --release --locked | 待本轮实际执行 |
| Windows 自动构建 / 可下载程序 / 原生应用实机 | 待实际执行 |
| 实机功能逐项验证及截图 | 待实际执行；基线 README 截图属于既有版本，不能代表本轮成果 |

状态更新必须引用实际命令、截图、行为或 CI 链接。即使编译通过，也不要把未操作过的功能标记为端到端已验证。

## 第一轮重构集成（Windows 优先预览）

以下记录已进入代码的能力及验收缺口，不等同于全部 P0/P1/P2 完成。

| 模块 | 本轮实际改进 | 尚未验收／待完善 |
|---|---|---|
| 运行时 | 可执行文件严格解析、v2 协商、RPC 请求关联、大小限制、队列终态、异常诊断、同 UUID 恢复与退出清理 | 自动升级、安全的崩溃恢复体验、Windows 实机；原版专用补丁未移植 |
| 对话 | 流式思考与工具记录、交互表单、队列操作、引用、重发、独立草稿、子 Agent 输出 | 分支/全部消息操作、完整 IME/DPI、长历史虚拟化、图片交互 |
| 输入 | 校验真实图片 MIME、序列化帧大小、项目内文件引用、附件有界读取 | 大文件引用体验、拖拽与粘贴、文件夹及 Agent 补全待实机验证；附件传输仍限 680 KB |
| 项目／工作台 | GPUI 三栏布局、左右折叠、宽度/终端高度调整、持久布局、项目分组、会话状态和搜索 | 高 DPI、重启、并行会话/独立窗口手动回归 |
| 模型／服务商 | 图形编辑 OMP 原生配置、常用服务商预设、环境变量凭证引用、CLI OAuth、模型选择 | GUI 安全密钥库、多账号、连接验证范围、真实模型凭证不可用 |
| 修改审查 | Git 项目每轮前后清单、文本新增/删除/修改、行级比较、有条件回滚/备份、敏感路径排除、后台采集与并行失效保护 | 大文件/二进制不纳入；外部编辑无法保证来源归因；Windows 实机回滚、左右并排 Diff |
| 文件／Git | 按需目录、全项目有界搜索、编辑保护、外部打开、Git 分支/变更/同步/历史与工作树、异步 Git | 多标签编辑/完整编辑器、高级冲突操作、AI 提交说明待完善 |
| 终端 | portable-pty/vt100 动态窗口、选择复制粘贴、滚动、重启、多个标签 | Windows ConPTY 与中文输入实机 |
| MCP | 与实际 OMP 全局/项目配置兼容、编辑、启停配置、CLI 查询 | 真实服务连接、日志与进程控制实机 |
| Skills | 全局/项目列表、详情、安全安装本地/GitHub、启用禁用、编辑与卸载 | 真实插件更新和管理、实际技能调用回归 |
| Windows | 完整 CI 门禁、原生图标/版本、GPUI PerMonitorV2 DPI manifest、便携 ZIP、WiX MSI、SHA256 与发布工作流 | 第一轮 CI 在测试链接时发现重复 manifest；应用仅嵌图标/版本已修复，需 CI 重跑及安装实测 |
| 性能及稳定 | Git/快照运行在后台；任务前后的项目 IO 互斥；更严格的快照恢复安全边界 | 巨型仓库/长聊天压测、SQLite（当前已有多实例文件锁）及自动更新仍需完善 |

已实测：Linux 官方 OMP 19.9.2（经固定 SHA256 校验），使用孤立用户配置和本地测试模型，执行真实 RPC 握手、流式回复、文件读取和写入、明确拒绝命令（确认未执行）、同一 UUID 恢复及退出。复现：`python3 scripts/rpc-smoke.py /path/to/omp`。这是官方 runtime + 测试模型端到端，不等同于商业服务商实测。Linux `cargo check --all-targets --locked --offline` 在第一轮集成后通过；其余完整门禁正在验证。

### 2027-01-02 Linux 集成测试

- `cargo fmt --check`、`cargo check --all-targets --locked --offline`、`cargo clippy --all-targets --locked --offline` 全部成功（Clippy 有建议警告）。
- `cargo test --locked --offline`：33 通过、0 失败、1 个需要外部 Runtime 的测试默认忽略。随后启动独立的真实 OMP 19.9.2 和本地测试模型，单独执行 `rpc::tests::local_omp --ignored`：1 通过。
- Linux 调试构建成功；Windows release 构建和安装尚未最终验收。

### 原生桌面实机回归（Linux X11 + 软件 Vulkan）

- 真实 GPUI 程序启动、打开隔离 Git 项目、创建对话、选择/显示本地模型、实际 AI 回复成功。通过启动的程序发现并修复重复 hover 样式的 panic；重跑原生桌面成功。
- 打开文件/Git/终端/Agent/常规/模型/MCP/Skills 设置页。终端输入命令，实机取得 OMP_GUI_TERMINAL_OK。
- 切换工具模式，真实 OMP 调用 write 新增 written.txt；聊天显示工具结果，快照准确识别新增 1 行，查看 Diff，用户确认恢复后删除该新增文件，磁盘已验证恢复备份存在。
- [工作台](workbench.png)、[对话](chat.png)、[Diff](review.png)、[模型设置](models.png)、[终端](terminal.png) 均取自实际运行程序；不是设计图。
- 仍未实测 Windows DPI/IME、真实商业模型、MCP 连接及 Skills 执行、多会话并行与完整更新流程。

### 输入与工具审批体验

- 输入框实际操作验证 Enter 发送、Shift+Enter 插入换行；消息存档正确保留两行。使用 GPUI 标记文本检查防止组合态发送，Windows 中文输入法仍需实机确认。
- 在工具模式中，原生 OMP 自身默认策略允许某些命令运行；新增默认 `--approval-mode always-ask`，由官方运行时真正要求审批。可显式选择遵循现有 OMP 设置；新会话继承默认值，单会话修改在重新连接后生效。工作台不自动同意，不在不支持的旧版本上偷偷降级。Linux 全目标编译通过；该新增默认策略的实际 GUI 审批回归进行中。

### Release 构建及原生审批复验

Linux 真实优化版 `cargo build --release --locked --offline` 成功（约 47 MB 主程序；不含独立 OMP）。最终集成的 fmt、check、Clippy、33 条常规测试通过；真实 OMP 客户端烟测另 1 条通过。首次 Windows 上一轮门禁已通过 fmt/check/clippy/test，但发布任务为包含新审批默认值的最新提交重新运行，Windows 安装包尚未验证完成。

在 Linux **release** 二进制实际 GUI 中（独立 profile、官方 OMP 19.9.2、本地测试模型）：

- Enter 发送、多行消息保留正确（调试构建）；release 再发消息成功。
- 运行时真实发来命令权限确认；选择 **Deny**，确认 `denied.txt` 不存在，历史记载真实工具拒绝结果。
- 运行时真实发来文件写入权限确认；选择单次 **Approve**，确认新文件写入，文件树自动更新、工具结果展示正确。
- 查看独立轮次新增 1 行的 Diff，明确确认恢复，验证新增文件已删除、恢复备份存在。
- [原生审批截图](approval.png)、[对话与文件树](chat.png)、[恢复差异](review.png)。未测试 Windows 中文输入法和 DPI，不将软件 Vulkan Linux 回归等同为 Windows 实机。

### 额外 release 实机验证

- 隔离 Git 项目：真实 GUI 暂存、提交修改，在 Git 历史确认新提交且工作区干净。
- 中断程序并重新启动：自动恢复上个项目、原会话及真实历史；向同一 UUID 会话再次发送消息并收到回复。
- 打开独立对话窗口并发送消息，主会话存档显示同一原生会话收到完整回复。
- 第一个工具会话等待命令审批期间，创建并运行第二会话；第二会话独立完成回复，首会话未获批准的命令仍未执行。未测试长时间并行负载和 Windows 窗口 DPI。

## 第二轮（next-phase 集成中）

- 图形模型真实连接测试：用户确认可能计费，OMP 独立无工具/无项目上下文发送固定短请求，精准核对实际 provider/model，超时与取消。隔离本地模型实际 GUI 成功，见 [截图](model-test.png)。官方账号列表请求也在隔离 profile 成功（108 个提供商）；真实账号注销不能无凭据验证。
- 原生账号与安全凭据：见 [CREDENTIALS.md](CREDENTIALS.md)。官方运行时目前不能保证图形密钥导入始终加密落盘，且工具子进程可能继承环境变量，故不提供不安全密码输入/存储或虚假加密宣称。
- 真实官方发布检测与下载校验模块、项目路径引用补全/大文件引用、会话内搜索/输入历史及原生上下文操作、多文件标签和 Git 比较已经实现到集成分支；完整 GPUI 编译、功能和 Windows 验收正在继续进行。

### next-phase 集成测试

第二批模块经合并冲突审查，Linux 全目标编译通过；`cargo test --locked --offline` 58 通过 / 0 失败 / 2 个明示需外部 Runtime 或公共 API 的测试默认忽略。新增真实左右 Diff（旧/新行号与对齐、分页、窄屏回退、轮次筛选、打开关联文件）、按实际模型响应的用量统计，窄屏布局、低频刷新及快捷键修正。多标签、文件变化监听、真实模型测试和更新检查均整合到此分支。新版本整体 UI 实机回归、Windows 第二批构建仍待完成；不当作最终全部验收。

Windows 首版所有五项门禁及 ZIP 打包已成功；MSI 在 WiX ICE64 目录规则报错，已从安装层级移除无必要的自定义 ProgramsFolder，并将便携 ZIP+SHA256 独立先上传。新的 Windows CI 中，需实际确认 MSI 和发布资产成功。

第二轮真实 UI 验证：58 条默认测试及两个单独外部测试（官方 Runtime 19.9.2、本地测试模型，以及官方公共发布元数据）均成功；Linux 调试构建通过。原生程序实际打开多文件标签并保留两份独立未保存草稿，外部改动检测提示及时且禁止覆盖，显式放弃一个标签仍保留另一份草稿，另一个保存成功。真实 OMP 新增文件、逐次权限确认、并排差异、打开关联文件、返回审查和原生上下文分类读取均成功。实际截图：[工作台](workbench.png)、[多标签](editor-tabs.png)、[外部冲突保护](editor-conflict.png)、[左右 Diff](review.png)、[上下文分类](context.png)。第二轮 Windows 仍待验收。

附件增强：59 条常规测试全部通过（另两个外部烟测已单独通过），Linux debug 构建成功。真实 X11 剪贴板 PNG 粘贴，图像尺寸/缩略图/字节数可见，未自动发送；移除附件后普通文本粘贴保持正常。真实项目路径搜索面板能选中文件并插入原生 OMP @ 路径；无自动发送。见 [附件](attachment.png) 与 [路径引用](reference.png)。系统文件拖放及 Windows 剪贴板需对应桌面回归。

### 首个 Windows 预览已发布

[windows-preview-d5c23e10](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-d5c23e10)：[Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53197786901) 全五项门禁均通过，ZIP、MSI、SHA256SUMS 资产发布成功；实际下载了清单，其 SHA256 及两项资产摘要与 GitHub 发布 API 一致。未在 Windows 桌面实测安装与 DPI/IME。该发布是第一轮稳定预览，第二轮改进在后续版本。

第二轮 Agent Hub 增强（真实原生层级、终止历史、显式进程暂停/恢复及实际子任务控制）、MCP 真实单服务连接/工具列表与禁用导入、编辑器 Unicode 查找替换/选区引用已实现并等待最终集成测试。官方 OMP 不支持子 Agent 复活/重试和单个暂停操作，不伪造。MCP 隔离真实 runtime 测试明确选中的模拟服务连接成功，未启动其余服务或调用工具。详见 [MCP.md](MCP.md)。

第二轮追加集成：73 条默认测试成功，2 个明示外部烟测先前分别成功；Linux all-targets、Clippy 通过。原生 GUI Unicode 查找/全部替换在 emoji 与中文并存时定位准确，两次替换只改变草稿，Ctrl+Z 恢复原文且盘面不变；真实 OMP 项目 MCP 单服务诊断返回 1 个模拟服务的真实工具，选定服务启动、未调用其工具；GUI 更新检查实际取得已发布的官方 ZIP/MSI 名称与 SHA256，与发布清单一致。完整大文件 GUI 下载回归未完成（测试会话结束时仅有未发布的临时文件，后续另一次活跃测试被安全审查拦截未知目标域，停止该网络路径）。官方发布资产核验已独立通过。[编辑器查找替换](editor-find.png)、[MCP 实测](mcp-test.png)、[更新检查](update.png)。
Skills 已新增可信 GitHub 来源/commit/指纹、显式暂存与审查、备份与关闭新版的安全更新机制（详见 [SKILLS.md](SKILLS.md)）；相关 4 项集成测试通过，真实外部技能更新未执行。用户确认后才联系相关 GitHub 来源，不执行技能内容。

### 默认网络访问安全修复

根据官方 OMP v19.9.2 源码，`models` 在缓存缺失时默认 online-if-uncached，因此不能作为自动离线枚举。新版默认设置读取仅解析本地已知原生配置与技能目录，不运行 OMP 或任意凭据命令；显式二次确认后才进行普通在线目录查询（不采用强制 refresh）。定位含糊的 profile 或 dotenv 覆盖时拒绝猜测写入。真正的官方会话启动可能包含其原生背景发现，仍由用户配置/明确启动决定。详见 [OFFLINE.md](OFFLINE.md)。之前触发的未知域安全拦截没有绕过；首版已发安全提示。第二轮发布等待新版全部 Windows 构建门禁。


### 第二版 Windows 安全预览已发布（2027-01-02）

- 源码 `5908d27c8b29628d0e66ec7e041a3d053b7ece66`，[Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53202225579) 两个任务全部成功；fmt、all-targets、Clippy、test --locked 和 release build --locked 五项全过。Windows 单测 71 通过、0 失败、2 个外部烟测默认忽略（此前在 Linux 分别运行成功）。
- [第二版发布](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-5908d27c) 实际发布 ZIP（207928452 字节）、MSI（204288000 字节）、SHA256SUMS；下载清单的 SHA256 与 GitHub API 一致，ZIP/MSI 清单摘要与发布 API 一致。
- 纯本地设置修复已经包含在第二版。尚未实际执行 Windows MSI 安装/卸载或 Windows 桌面 DPI/IME 回归。首版和第二版 MSI 产品版本相同，已安装首版者建议先卸载旧应用或改用新目录的 ZIP。下一轮将递增版本并增加实际安装/卸载门禁。

## 第三轮：原生交互、性能与安全验收

集成版 0.1.1（Windows 和 Linux 门禁将在发布提交运行）。

| 模块 | 本轮实际改进及限制 |
|---|---|
| 对话 | 主、独立对话每页最多挂载 40 条记录，允许更早/更新/最新及搜索原文定位；固定阅读位置、增量搜索，长消息可展开，复制和导出保留已有本地记录。原有单条文本/RPC 帧安全限制仍在，不夸大为无限历史。 |
| 图片 | 支持真实原生 RPC assistant image_end/message_end、工具 result.content 和已发送用户图片。PNG/JPEG/WebP 有界后台校验、缩略图、点击独立适屏预览；不解析远程/文件 URL，Markdown 自动媒体和原始 HTML 以占位代替；文本、链接、代码保留。每条最多 8 张，全局 16 MB 有界预留。超限或损坏显示占位。 |
| 输入 | 使用 OMP 当前会话实际指令/别名/子命令目录，Tab 或选择补全，不自动执行；@Agent 仅实际原生 ID，保留 @ 文件路径且防止跨草稿或过期异步结果替换。IME 组合态不误发送，Windows 中文输入法仍需实机。 |
| 文件 | 两个文件面板共用真实目录层级异步按需加载，逐层展开/折叠，拒绝迟到结果、符号链接越界、限制可见行与刷新量；全局检索、多标签编辑、Git 标记保留。 |
| Git | AI 说明仅预览真实暂存 diff，严格限制和疑似敏感内容拦截；显式确认后用选中的真实 OMP 模型，核对准确 provider/model 和空闲无工具状态。建议仅手动填入，不自动提交或推送；不能保证检测全部秘密。 |
| 设置/Skills | 本地显示原生加密偏好，不读取密钥、数据库或启动 OMP；二次确认仅写 true 偏好，不能证明 vault 实际加密。Skills 本地已验证备份恢复、二次审查、恢复版本默认禁用；原版本和当前备份保留。真实 GUI 安全 API Key 录入仍受 OMP 回退明文限制。 |
| 交付 | 版本递增为 0.1.1 供 MSI 正常升级。新增 Windows CI 核对解压与安装 payload、真实 per-user MSI 安装/卸载及快捷方式/版本；尝试独立 profile 原生窗体并明确记录结果。新增 Linux 五项 locked 门禁。未在用户 Windows 桌面实际验证 DPI/IME。 |

### 第三轮 Linux 集成实测

- `cargo fmt --check`、`cargo check --all-targets --locked --offline`、`cargo clippy --all-targets --locked --offline` 全过；`cargo test --locked --offline` 执行 105 项，102 通过、0 失败、3 项外部烟测默认忽略。随后实际校验官方 OMP 19.9.2 Linux x64 发布二进制 SHA256，使用仅 localhost 本地模型和独立 HOME/Profile，单独执行 `git_ai::tests::official_omp_commit_loopback`、`rpc::tests::local_omp`：各 1 通过；公共运行时 metadata 测试此前单独通过，本轮未重复。另运行 `scripts/rpc-smoke.py` 实际通过握手、流式、读取、写入、拒绝命令、同 UUID 会话恢复、退出。
- Git AI 本地模型烟测断言模型收到实际暂存行，未收到未暂存/未跟踪的测试哨兵，未提供工具；未使用真实密钥或商业模型。真实原生 GUI `AI 生成提交说明 · 先预览` 展示实际暂存 diff 和确认按钮；另一个仅有一份 staged 文件、未暂存修改和未跟踪 .env 的隔离仓库中，确认发送至 localhost 的真实 OMP 模型，实际收到固定建议，核对暂存区并手动填入；Git 状态仍为 AM fixture.txt / ?? .env，HEAD 不存在，确认未提交或推送。
- Linux debug 原生程序编译成功，使用 X11 与软件 Vulkan 运行。可重复造数：`python3 scripts/gui-fixture.py /新建的测试目录 --messages 100003`，以该目录下的 profile 作为 OMP_STUDIO_HOME；无模型调用。实际打开 100003 条合成历史（仅显示 99964–100003）、展开两层真实目录到 sample.rs、浏览 99924–99963、查找第 3 条唯一结果、点击原文定位到 1–40；独立对话窗仍保持最新页，实际内嵌图像与外部图片占位清晰可见。点击实际缩略图打开 240×120 合成图片的独立适屏预览，并关闭回到对话。
- 截图均取自正在运行的实际 GPUI 程序（隔离测试项目/合成内容）：[10 万条历史与文件树](transcript-100k.png)、[旧页](transcript-older.png)、[搜索](transcript-search.png)、[原文定位](transcript-located.png)、[独立窗口](transcript-popout.png)、[图片预览](image-preview.png)、[Git AI 暂存差异](git-ai-preview.png)、[本地模型真实建议](git-ai-suggested.png)、[明确填入但未提交](git-ai-filled.png)。
- 待验收：第三轮 Linux release 与 Windows 门禁及安装脚本，Windows 真实桌面 DPI/IME、实际商业模型/系统密钥库、原生分支/工具和 Skills/MCP 更多实机交互、多子 Agent 真实工作流。明确区分本地合成模型和商用服务。

### 0.1.1 第三版实际交付

2027-01-02，[第三版 0.1.1](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-282bbb9b) 源码 `282bbb9b733edd387455e0e51a40e5d623e7af84` 已公开发布。Windows [CI 53207016838](https://github.com/linzhelan/omp-studio-rust/actions/runs/53207016838) 两项任务成功：五项门禁，96 通过、0 失败、3 外部测试忽略；便携 ZIP 五份 payload 与构建完全一致；**实际 per-user MSI 安装、版本、开始菜单快捷方式、原生 Windows 窗口启动、正常关闭、实际卸载及文件/快捷方式清理全部成功**（hosted Windows runner 日志）。仍未在真实用户设备验证不同 DPI/IME，未测试已有安装升级。发布清单自身 SHA256 与 API 一致，MSI 204484608 字节、ZIP 208125241 字节，两个摘要均与发布 API 一致。

第三轮本机 Linux `cargo build --release --locked --offline` 成功（58 MiB 主程序，不含 OMP）；与先前 fmt/check/clippy/test 102 项组成全五项门禁，两个官方 OMP 回环烟测另通过。新增 Linux [CI 53207016762](https://github.com/linzhelan/omp-studio-rust/actions/runs/53207016762) 五项全部通过，102 通过、0 失败、3 忽略，release 构建成功。

## 第四轮集成中的实际成果

- 完整原生会话分支：独占真实已连接的 OMP，检查旧/新 UUID、原生 journal、父关系与继承用量，原历史保留、新统计不重复；普通关闭需等待独占进程回收。见 [NATIVE-FORK.md](NATIVE-FORK.md)、[真实 GUI](native-fork.png)。原生消息节点级分支仍需后续，未将 Studio 消息数组索引冒充 native entryId。
- 实际 GUI 暴露非 Git 文件夹的只对话快照错误；现在普通无工具/无扩展 hook 的只对话不要求 Git 快照，显式 slash/shell 和工具会话仍保持安全策略。用默认快照开启的真实非 Git 测试项目成功发送消息、收到隔离本地模型回复、创建原生分支；0.1.1 已向用户提供临时仅聊天关闭快照的提示。
- Agent Hub 实际 OMP v19.9.2 `/tan`、`task` 子任务原生 RPC smoke 验证实时文字、turn_end、steer 内容实际进入子会话、父 toolCallId、停止/重复停止拒绝、进程暂停/恢复、终止记录保留。修复异步父工具已返回、子任务仍运行时的父关系丢失及原生 text_delta/turn_end 渲染遗漏。复现：`scripts/agent-hub-smoke.py` 使用校验过的官方 runtime 和本地模型。
- 前两个模块 root 集成完整 GPUI check/default tests 107 pass、0 fail、5 ignored；实际完整 Rust ignored native fork 与 Agent Hub 适配器各 1 pass（非 stub）。合入更新模块与只对话修复后 fmt/check/default tests 111 pass、0 fail、5 ignored，debug build 通过；最终其他第四轮模块及五项 release 门禁仍待验证。
- 更新流程新增官方摘要绑定断点续传、取消、进度、重新完整校验、明确确认后仅打开终端系统文件管理器，以及退出准备检查；不自动执行安装程序，不冒充 Windows Authenticode 签名验证，用户保存/结束任务后手动安装。见 [UPDATING.md](UPDATING.md)。

- 设置中心：13 个真实设置分类，固定左导航及独立滚动、窄窗口换行分类；保留模型/账号/MCP/Skills/权限/更新真实操作与安全确认，新的启动恢复开关和紧凑布局持久化。独立 GPUI 全目标、Clippy、105 项单测和 debug 构建通过。真实 1180×770 与 900×640 原生 GUI 各主要页、独立滚动、模型收藏/默认及布局启动偏好实测成功；实机发现并修复重复 hover 样式导致的崩溃后重新验证。没有真实账号/密钥或联网模型请求。[桌面设置](settings-center.png)、[窄尺寸适配](settings-narrow.png)。

- 实际更新 GUI：从官方 GitHub 下载第三版完整 ZIP，中途取消在 105214385 字节、保留摘要绑定的 `.part`，点击继续后显示 50% 进度，最终正式 ZIP 208125241 字节，实际独立 SHA256 校验与发布一致，部分文件清理；打开文件位置按钮实际出现二次确认，没有安装任何程序。详见 [UPDATING.md](UPDATING.md)、[真实续传进度](update-resume.png)。
- 空闲性能：长消息默认 96 行及 24 KiB 双限、完整展开/复制/搜索不丢本地内容；相同滚动位置去重、未变化文件树/文档探测不触发重绘、离开聊天时正确释放已离开页面的焦点。真实 Linux X11 软件 Vulkan 单次 A/B，123 条消息自然失焦单核 CPU 16.72%→0.87%、100003 条 22.88%→2.12%；focused 输入仍约 46–52%（软件 GPU 光标重绘），不是 Windows 或硬件 GPU 性能。实际滚动离开尾部后窗口稳定、早页/最新页/长消息展开正常。完整测量与限制见 [PERFORMANCE.md](PERFORMANCE.md)。

- 普通非 Git 项目快照 v2：严格通过真实 Git 检测明确非仓库，拒绝坏仓库、嵌套仓库与不确定身份；有界遍历并尊重非 Git 项目忽略规则，排除隐藏、凭据、构建目录、链接、特殊文件和不确定路径，绑定真实根/文件身份并保留原有备份、冲突与权限保护。前后只在能够确证安全范围时才允许恢复；无法确认自动拒绝。普通目录仍需可用的 Git 程序用于类型确认与差异。独立生产入口 12 项真实快照测试（新非 Git + 旧 Git 回归）通过，Windows 句柄安全代码的 cross-target harness 编译通过；实际 Windows 重解析点运行仍待验证。

### 第四轮 0.1.2 最终集成验证

- Linux 全部实际整合源码 `cargo fmt --check`、`cargo check --all-targets --locked --offline`、`cargo clippy --all-targets --locked --offline`、`TMPDIR=/dev/shm cargo test --locked --offline` 通过（123 通过、0 失败、5 项外部烟测默认忽略）；debug build 成功。此测试环境的常规临时目录含沙箱合成 .git，使用真正没有 Git 祖先的独立临时目录测试 plain v2。包含 plain v2 的最终 `cargo build --release --locked --offline` 实际通过（Linux 主程序 61446784 字节，不含 OMP）；Linux 本地五项门禁全部成功。
- 实际原生 Linux GUI 普通非 Git 项目、快照开启、工具模式默认每次询问：通过校验过的官方 OMP 19.9.2 + localhost 模拟模型发起 write 工具，界面真实单次批准后创建 written.txt；原生快照识别唯一新增文件 +1/-0、[左右 Diff](plain-folder-review.png)、[明确恢复确认](plain-folder-confirm.png)；实际恢复后 written.txt 已不存在、原 fixture.txt 内容完整，恢复前备份文件实际存在且包含真实新增内容。未连接生产服务商或使用真实凭据。
- 原生 fork/Agent Hub/普通聊天/Git AI 四项默认忽略的官方 Runtime 烟测在包含普通目录快照的最终 0.1.2 集成源码重新实际全部通过（各 1 passed；官方 OMP 19.9.2、独立 localhost 测试模型和隔离配置），仅公共运行时元数据联网烟测未重复。真实 Windows 机器不同 DPI、中文输入法、商业模型和系统凭据库仍未验收。

### 0.1.2 第四版实际交付

[第四版 Windows 下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-b5d3f0dc) 对应 `b5d3f0dc8c6de0a37928f4d440a08ce80585116e`。实际 [Windows CI 53211477236](https://github.com/linzhelan/omp-studio-rust/actions/runs/53211477236) 和 [Linux CI 53211477262](https://github.com/linzhelan/omp-studio-rust/actions/runs/53211477262) 均完成全部五项门禁；Windows 116 passed / 5 ignored，Linux 123 passed / 5 ignored，0 failed。Windows 实际 MSI per-user 安装/版本/快捷方式、可见原生窗口启动/正常关闭、实际卸载与便携 ZIP payload 比对均成功。已核实实际发布 MSI 204656640 字节、ZIP 208302334 字节，下载的 SHA256SUMS 本身及其中两项摘要和官方 GitHub API 一致。旧 MSI 升级路径和物理设备 DPI/IME 仍待真实测试。


## 第五轮 0.1.3 集成验收（候选）

| 能力 | 实际验证与限制 |
|---|---|
| 原生节点分支 | 官方 OMP 19.9.2 / localhost 真实跨页选择 earlier assistant，子会话上下文包含早期而不包含后续消息、源日志未改变，用量独立；完整 fork 回归亦通过。 |
| MCP | 真实 native RPC get_state / get_available_commands、官方 MCP fixture；配置 list/reload/reconnect 不代表逐服务连接；当前会话显式刷新、原生 EOF 退出和同 UUID 重开 Rust adapter 已通过。实际 GPUI 点击确认后旧 PID 退出、新 PID 保持 native UUID，真实工具/prompt 显示，草稿保持，无模型或工具调用，未声称共享服务物理重启。 |
| Skills | 实际 GPUI 本地全局／项目安装、编辑、启停，实际官方 OMP 读取技能正文并通过 localhost 模型回复；修复跨范围预览、未保存草稿、高风险陈旧回调与无效元数据，真实本地 Git commit ancestry、stage/backup/恢复测试。远端非用户指定仓库安装/更新没有发起。 |
| 更新检测 | 默认关闭、明确 opt-in，启动持久化上次尝试、24h 节流、可手动取消、异渠道和未知 ancestry 不误报；GUI 隔离测试发现环境无法连接 GitHub，因此显示真实失败而非假成功。第四版真实官方资产手动下载验证保持有效。 |
| Windows | 加入旧 0.1.2 官方 MSI SHA256/大小校验及真实升级/卸载/合成数据保护验证；Hosted 窗口 resize 只在已观察真实原生窗口后读取实际 DPI 和尺寸，不能等价于实机多 DPI。CI 结果待发布后记录。 |
| 安全密钥 | [独立实验分支](https://github.com/linzhelan/omp-studio-rust/tree/phase5-vault-safety) 基于固定上游 v19.9.2，独立严格导入命令 27 项 Bun 测试、两包类型检查真实通过，Windows PE 交叉构建成功，尚未实际 Windows 系统凭据库验收，也未随 Studio 发行；GUI 不采集 API Key。 |

第五轮最终 Linux release 源码实测：`cargo fmt --check`、`cargo check --all-targets --locked --offline`、`cargo clippy --all-targets --locked --offline`、`cargo test --locked --offline`（135 passed / 7 ignored / 0 failed）、`cargo build --release --locked --offline` 均退出 0。实际 release 可执行文件 61,979,712 字节，SHA256 `4bb1fa68c038af722f8cd4343828455cdbb2b269dbda5da55b754f17330ddc51`。独立 Linux GPUI 软件 Vulkan 原生窗口启动并通过真正 WM_DELETE_WINDOW 正常关闭（exit 0，无 panic），[首次启动缺少 Runtime 的真实诊断画面](phase5-release-home.png) 刻意采用空白测试配置，不是 bundled Windows Runtime 缺失。0.1.3 实际整合测试二进制重新运行六项官方 OMP 19.9.2（指定消息节点、完整 fork、只对话、Git AI、MCP、Agent Hub）localhost 隔离实际协议烟测全部成功。Windows 发布门禁及实机升级需查看对应 release CI。

### 0.1.3 第五版实际交付

[第五版 Windows 下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-6291bbc1) 对应 `6291bbc1d7bad27641d1a9746a6a7be9ac200d19`。实际 [Windows CI 53215026915](https://github.com/linzhelan/omp-studio-rust/actions/runs/53215026915) 与 [Linux CI 53215026986](https://github.com/linzhelan/omp-studio-rust/actions/runs/53215026986) 全五项门禁成功，Windows 128 passed / 7 ignored，Linux 135 passed / 7 ignored，0 failed。Windows 真实安装、启动原生窗口、96 DPI 下 920×685 像素窗口响应、正常关闭和卸载；宿主工作区 1024×720，更大窗口尺寸跳过，未声称物理多 DPI 验证。经固定摘要核验实际安装 0.1.2 旧 MSI，再安装 0.1.3，确认旧产品不存在、本地合成配置保持、升级后卸载仍保留配置。发布 MSI 204779520 字节 SHA256 `094c4a7b6edeff08d560db9632c570966f4ac42c5fff2294f279de97c0db68d2`，ZIP 208436426 字节 SHA256 `abbdd8824a8b52f6d41bd32aa892bb822cd03e1f455edb3c90419778ea3d83b6`，独立下载的 SHA256SUMS 自身与两项条目均匹配官方 GitHub API。安全凭据独立实验 [Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53214837524) 已成功验证真实 Windows 系统凭据库隔离假槽及严格加密导入，但 GUI 仍未启用，首次共享密钥初始化与生命周期尚需解决。

- 第六轮 P0 原生问题修改 / 重答：支持选择真实用户消息节点，严格原生 fork 后仅在新会话 navigate_tree（不摘要），核验独立 UUID、问题文本与父叶节点，预填独立草稿并等待用户主动发送；普通重发明确只能追加。仅完整纯文本，图片/复杂前置节点安全拒绝。实际官方 OMP 确定性本地模型验证修改分支只发送正确前缀+新问题一次，原历史与用量隔离；实际 Linux GPUI 验收通过，Windows 实机待验。详见 [NATIVE-FORK.md](NATIVE-FORK.md)。

- 第六轮普通目录无需 Git：实际独立进程 PATH 无 Git，生产快照、+2/-2 Diff、恢复及备份通过，损坏/嵌套/可疑裸库安全拒绝；15 项快照测试通过。所有快照使用有界 Rust diff。实际 Linux GUI 在 PATH 无 Git 时完成真实审批、写入、审查、带备份恢复；Windows 待验收，详见 [PLAIN-NO-GIT.md](PLAIN-NO-GIT.md)。

- 第六轮修改问题 / 重答的实际 Linux GPUI 端到端验收通过：历史消息入口、原生节点确认、真实独立分支预填、模型请求计数不变，主动发送后只增加一次本地模型请求并验证前缀/被替换节点排除，源 native journal 字节、草稿及45 Token 保留，子新增15 Token。Windows 实机尚待测；[截图与证据](NATIVE-FORK.md#第六轮实际-gpui-端到端验收linux)。

### 第六轮实际验证

- Windows 原生 ConPTY 启动光标查询应答修复及真实 [Windows Server 2025 ConPTY CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53216026280) 通过（独立真实 Win32 child，实际 resize 12×70、UTF-16 中文输入/输出、ANSI 红色、文本选择、退出和重启两轮，1/1 passed）。PowerShell 宿主自身初始化失败的首轮试验如实记录，不将直接 Win32 测试等同于所有 PowerShell/CMD 或具体用户环境。见 [CONPTY.md](CONPTY.md)。
- 附件真实官方 OMP 19.9.2 localhost 图像/文件引用测试通过；1.9MB 原图生成显式确认候选 760835 bytes、JSONL 1014630 bytes，未超过官方建议 1MiB 物理记录，原生模型收到实际归一图片。在普通工具及无工具模式中实际大文件引用仅注入截断预览，不能保证全文。见 [ATTACHMENTS-SMOKE.md](ATTACHMENTS-SMOKE.md) 与 [实际 GPUI 截图](ATTACHMENTS-GUI-SMOKE.md)：取消未发送，确认候选后 text-only 模型明确阻止发送，切换视觉模型主动发送成功，1.1 MB 文本路径显式确认后实际截断预览；仅两次用户主动的 localhost 模型请求。
- 受验证独立 Runtime 管理：实际 Linux 394013200-byte 官方 OMP 19.9.2 managed slot 安装与隔离 version-only 诊断成功，源文件权限及不同 inode 核验通过；保留 bundled/前版、明确选用及回滚、阻止活动会话覆盖。新的 Windows package 采用固定官方 GitHub 下载地址、大小与 checksum 核验，无不可信 fallback；实际 Windows 官方 fixture 门禁已加入，详见 [RUNTIME-INSTALL.md](RUNTIME-INSTALL.md)。
- 安全凭据已在独立 [Windows 原生 vault](https://github.com/linzhelan/omp-studio-rust/actions/runs/53214837524) 和 [fresh bootstrap](https://github.com/linzhelan/omp-studio-rust/actions/runs/53216380041) CI 中验证严格加密导入、已有主密钥的空配置初始化、无/畸形 vault 拒绝（隔离临时 OS 槽，假密钥，34 项测试）。但 [生命周期审计](https://github.com/linzhelan/omp-studio-rust/actions/runs/53217118817) 证实普通 OMP 可在其他路径回退明文或解密，故实验性 Rust 安全 GUI 仍不启用，正式包继续使用官方固定 Runtime，不采集图形密钥。不将局部导入证明冒充常规运行全生命周期安全。

另一路径 [系统凭据库→环境变量的独立实验证明](https://github.com/linzhelan/omp-studio-rust/tree/phase7-env-vault-proof) 实际用 stock OMP 19.9.2 和合成密钥验证：模型确实取得该值，但 tool/bash、in-process extension、stdio MCP 子进程也取得同一值；即使使用目前完整仅对话启动参数，用户主动调用原生 bash 及 MCP test 仍可能传递该变量。因此未将 OS 凭据库注入环境的方案作为安全 GUI 录入，设置已明确两种模式的继承风险。实验不涉及真实凭据。[Windows 实际隔离临时通用凭据测试](https://github.com/linzhelan/omp-studio-rust/actions/runs/53218151514) 进一步证实 OS 凭据库保存和读取可成功，但同一 Windows 用户的另一进程只知道命名目标也能读取；不能将命名空间误称为应用级隔离。

第六轮最终 0.1.4 Linux 源码本地 `cargo fmt --check`、`cargo check --all-targets --locked --offline`、`cargo clippy --all-targets --locked --offline`、`cargo test --locked --offline`（149 passed / 9 ignored / 0 failed）、`cargo build --release --locked --offline` 均退出 0。实际 release 62,493,760 字节，SHA256 `a5a42f086bcefd8699eaf93a8d09f95efdce2358a3331dbe451ac45e8229a0cd`；[真实干净配置首页检测到官方 OMP 19.9.2](phase6-release-home.png)，Linux 软件 Vulkan 原生窗口正常打开和 WM_DELETE_WINDOW 关闭（exit 0，无 panic）。当前整合版七项真实官方 OMP localhost native adapter 测试（指定节点、完整分支、编辑问题分支、只对话、Git AI、MCP、Agent Hub）全部通过，未使用真实账号或商业服务。第六轮 Windows 自动构建及实际升级、Runtime fixture 需查看对应发布 CI。

最终固定校验版 Runtime 的实际官方源码测试：在第六轮 0.1.4 合并后的测试二进制上执行 `official_native_fixture_install_and_diagnose --ignored`，使用经固定 SHA256 核验的真实官方 Linux 394013200 字节 OMP 19.9.2，1 passed（33.68 s），隔离 Runtime --version 实际返回 `omp/19.9.2`，源文件身份和权限未变，新安装槽独立，临时文件按测试边界清理。 实际 Linux GPUI 在官方发行 API 403 限流时明确显示错误，使用已知校验固定版入口核验现有 375.8 MiB 官方文件、明确 data-only 安装、隔离实际版本查询后选用唯一新目录，再明确恢复原 bundled 路径；原文件及管理槽 SHA 一致，原 inode/权限不变，配置切换/上一设置持久化均核对，见 [固定版实机证据](RUNTIME-INSTALL.md)。固定版本不冒充最新发行。

### 0.1.4 第六版实际交付

[正式 Windows 预览下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-7707c991) 对应 `7707c9916bc7e72f0cb6f38852af804d6d52668a`；原始 Windows 运行在 MSI/窗口验证步骤无界等待，安全改为有界控制与独立截图 helper 后重跑（Rust 源码未改变）。实际 [Windows CI 53220946565](https://github.com/linzhelan/omp-studio-rust/actions/runs/53220946565) 和 [Linux CI 53220946512](https://github.com/linzhelan/omp-studio-rust/actions/runs/53220946512) 全五项门禁成功。Windows 141 passed/9 ignored、Linux149 passed/9 ignored，0 failed；实际官方 Windows Runtime 安装+隔离版本测试额外 1 passed（23.19s），真实原生窗口96 DPI下 920×685 和 980×700 两种尺寸响应、正常关闭、MSI卸载，1024×720宿主更大窗口跳过。实际已验证旧0.1.3 MSI安装、升级、旧产品不存在（卸载返回1605）、本地合成配置保留、升级版卸载不删除配置。GitHub 公共发行 API 限流403；发布 CI 真实链接可用，独立实际完整下载两份官方文件并流式计算 SHA256，全部与独立下载的清单一致：MSI 204935168 字节 `7ab2e734972edda57955df029bbf3ac21a2314f1c3d01b998b7cb00bfe1b9436`、ZIP 208601208 字节 `7b921759f1392e63c1694bf3ad68d5f3f9375b7fad7cbe2d7a1461747b5768d9`、清单188字节 `bd1ba0800c44629bf87875cd74aaf09a70ffc658e1ddafe718bbb7a3c49187f6`。未声称完成真机多 DPI、中文 IME、商业账号或安全图形密钥全生命周期。

- 第七轮账号入口：用户可在模型页直接跳到账号管理，按官方提供商清单确认选择并独立启动 `omp login <provider>`（Windows 原生独立 Console；Linux 支持已知系统终端，其他平台手动复制命令），不进入 Studio PTY，不捕获秘密或认证输出；实际账号以重新读取官方清单为准，确认单独凭据退出。官方未提供可验证安全的 GUI 密钥保存，存储回退限制保留。Linux synthetic 四项通过，Windows FFI 和测试 cross-target check 通过；真实 Windows Console synthetic test 已加入普通测试，待 CI。详见 [CREDENTIALS.md](CREDENTIALS.md)。

- 第七轮 Linux 真实 GPUI 合成账号验收通过：模型页到账号入口、指定提供商确认、在无支持系统终端时手动复制 exact login <provider> 而不启动 Studio PTY、确认后主动刷新及别名/类型/API Key 标签遮蔽。没有生产 OAuth 或实际凭据；[真实截图](CREDENTIALS.md#第七轮实际桌面账号验证linux纯本地-synthetic-runtime)。

第七轮真实 Linux GPUI 工作树验收：[截图与证据](WORKTREES-GUI-SMOKE.md)。隔离 Git 2.56.1 六个初始实际注册工作树，显示主/当前标记、HEAD/分支/路径；dirty / ignored / locked / 关联 Studio 会话真实拒绝；二次确认移除独立干净未使用的工作树，真实路径及登记消失、分支保留、原项目及旧分支、未发送草稿字节保持；另实际创建新工作树。文件 GUI [五张实测截图](FILE-MENU-GUI-SMOKE.md) 验证两处右键菜单、四次复制路径、引用/附件留在当前未发送草稿、未保存保护，未调用外部程序。后台提醒 [真实双会话](BACKGROUND-NOTICES.md) 实测 offscreen 审批铃铛、返回原生授权、再次切换后实际完成铃铛和已读清除，应用内提醒非系统通知。

## 第七轮 Windows 独立 Console 验证

[独立 Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53222754056) 实际合成 Console 测试 1 passed、0 failed：原生标准句柄、精确参数、临时工作目录、退出值均验证。此测试不涉及官方登录、真实 OAuth、用户密钥或生产服务；真实账号流程未测。最终 0.1.5 Linux/Windows 构建门禁及发行验收另行记录。

### 0.1.5 最终源码的 Linux 自动化与官方 Runtime 回归

在 0.1.5 版本号及首屏账号入口合入后的同一源码树，`cargo fmt --check`、`cargo check --all-targets --locked`、`cargo clippy --all-targets --locked`、`cargo test --locked` 均通过（168 passed、0 failed、9 ignored；Clippy 非阻断警告仍存在）。另外使用校验官方 OMP 19.9.2 和本地、独立 profile 测试模型，分别运行 7 个实际 adapter 集成测试：完整原生 fork、历史节点 fork、历史问题编辑分支、实际只读对话、Git AI 消息、MCP inventory/重连、子 Agent Hub，均 1 passed。独立 Runtime 安装/隔离诊断 fixture 首次因测试根目录未建立失败，建立测试目录后重跑成功（45.37 秒，官方二进制 SHA 核对、隔离版本诊断 omp/19.9.2）。没有运行生产服务。

最终同一源码 `cargo build --release --locked` 成功（Linux 本地 62,918,104 bytes，SHA256 `e77bd6f63dc640e5d12c116238dc43ccf711e020448d0528c80b1965cf08989e`）。独立合成 profile、GPUI 1280×850 真实原生窗口，官方 Runtime 检测为绿状态，首次工作台、设置和模型目录首屏真实点击切换，官方登录入口无需滚动；没有启动模型或登录流程，通过 WM_DELETE_WINDOW 正常退出 0。截图：[工作台](phase7-release-home.png)、[模型配置首屏](phase7-release-models.png)。Windows 完整发行验收已由下列发布 CI 实际通过。

### 0.1.5 实际 Windows 发布验收（8a63c1bf）

- [Windows CI 53223952291](https://github.com/linzhelan/omp-studio-rust/actions/runs/53223952291)，desktop 164820980965 及 publish-preview 164824302395 成功。Windows 156 passed / 0 failed / 10 ignored；另外 pinned runtime fixture 1 passed / 0 failed（36.92 秒，真实官方 OMP 19.9.2）。
- 真正安装 per-user MSI，六个文件与已验证的便携 ZIP 构建 payload 匹配，版本与快捷方式验证。原生 GPUI 窗口实际打开：hosted 96 DPI、PerMonitorV2 awareness=True、920×685 和 980×700 真实尺寸响应、正常退出；更大尺寸因工作区 1024×720 跳过，**不是物理多 DPI 实测**。卸载删除安装文件和快捷方式。
- 实际下载并校验上一版 0.1.4 MSI，安装后用新 0.1.5 MSI 完成替换、旧版不存在（1605），合成本地配置与卸载后配置保留。
- [Linux CI 53223952199](https://github.com/linzhelan/omp-studio-rust/actions/runs/53223952199) 五项门禁通过，168 passed / 0 failed / 9 ignored。
- [预览下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-8a63c1bf)。
- 正式 Release 的两份下载文件分别实际完整流式下载并独立计算 SHA256，与官方 manifest 一致：MSI 205070336 bytes，`9b05f7e345616fb98e9392f717e4e5d785942b06717e4387dd4cd9279fedf107`；ZIP 208744371 bytes，`538adcf60e8ea2070b5dac797dddd09f6b7cc9254027ebf77f31249b6e98ce28`；清单 188 bytes，`2bd0d47e6413fc508d31b01a9ff46d922254c42e7ca8d7e39d714c7e702f395c`。

## 第八轮开发

- 第八轮 P0 模型目录与手动模型管理：官方真实目录上下文/输出/推理档位/声明媒体/基础价目状态，区分本地配置与目录，未知不当作免费、失败诊断只显示存在；逐模型编辑与删除、原生可选参数不再伪造 Token 预算、并发指纹保护、保留 provider/auth/其它输入。实际已校验 OMP localhost discovery+exact model test、7项相关单测、实际 Linux GPUI 目录/连接/删除及默认与已连接会话保护通过；Windows 用户设备仍待验。详见 [MODEL-CATALOG.md](MODEL-CATALOG.md)。

### 第八轮 0.1.6 集成验证

- [原生会话恢复](RUNTIME-RECOVERY.md)：官方 19.9.2 实际同 UUID 原日志丢失可错误重建空上下文；修复后原生回环仅收到两次明确发送、实际 SIGKILL/重启、确认原 journal 身份、缺失与旧空历史拒绝；合成崩溃和真实原生分支回归通过。
- [真实插件清单 GUI](PLUGIN-CATALOG-GUI-SMOKE.md)：真实 GPUI 中进入或取消不启动查询、明确两次读取官方原生清单，筛选不重新启动，项目实际覆盖/禁用状态刷新准确、未执行扩展或输出合成敏感字段。
- [原生输入和独立窗口](COMPOSER-IME.md)：Windows hosted 的原生 Win32 合成按键和实际 Studio 窗口生命周期、Linux 集成真实窗口测试成功；普通状态正常发送、换行和补全，组合状态不发送，同 UUID 窗口复用、关闭重开、草稿隔离；仍无物理候选输入法和多 DPI 设备验收。
- [模型目录](MODEL-CATALOG.md) 与 [修改审查导航](REVIEW-NAVIGATION.md)：以实际隔离 GPUI、官方 Runtime、本地数据和精确配置/项目边界验证。
- [独立严格凭据 / 文件工具实验](https://github.com/linzhelan/omp-studio-rust/tree/phase9-strict-file-rpc)：实际 Linux 和 Windows 各 45 项测试通过，已存系统密钥库的合成 Key 完成真实回环流式回复和每次审批的受限文件读写，缺 vault 或越界失败；Shell/MCP 未获准启动，未声称同用户 OS 隔离。实际 packaged Windows PE 的无 vault 拒绝已验证，但正向完整发行二进制、可信 pin 和安全 GUI 仍待验证，不能将实验当作当前发布功能。

0.1.6 最终源码的 Linux 检查、Clippy、格式化、179 项常规测试（0 failed、14 ignored）通过；另外运行 12 个实际集成测试，均通过：原生完整/节点/编辑分支、只读对话、Git AI、MCP、Agent Hub、崩溃 journal 恢复、模型目录精确测试、真实插件 fixture parser、合成崩溃及独立 Runtime 安装/诊断。精确恢复仅 2 次明确 localhost 请求，模型 2 GET/1 POST/0 invalid，原生插件项目覆盖/禁用报告正确且未改变全局 lock。未向商业模型发请求。最终 Windows/Linux release build 和真实 Windows 软件包验收已由以下托管 CI 通过。

[实际 Windows 0.1.5 发布版性能](WINDOWS-PERFORMANCE.md)：经完整校验的发布 ZIP 在 hosted Windows Server 2025（4 vCPU/16 GiB）的一次实际测试，首个可见 HWND 216.9 ms（不等于完整渲染完成），前台/后台约 15 秒空闲样本，分别 0.615%/0.31% 单核、0.154%/0.077% 主机四核容量，约 52 MiB 工作集、12.8 MiB 私有工作集，正常退出 33.2 ms。仅代表该环境的空闲原生应用，不含模型或用户设备。

### 0.1.6 实际 Windows/Linux 发布验收（4a79a2c9）

- [Windows CI 53227833345](https://github.com/linzhelan/omp-studio-rust/actions/runs/53227833345)，desktop 164833573046、publish-preview 164835855413 成功。166 passed / 0 failed / 14 ignored，另官方独立 Runtime 安装诊断 1 passed（37.24 秒），官方 OMP 19.9.2。
- 真正 per-user MSI 安装、六个 payload 文件及快捷方式/版本核验、原生窗口实际启动。Hosted 96 DPI（仅一个设置）PerMonitorV2 awareness=True，920×685、980×700 两尺寸原生响应，通过正常关闭和卸载；更大尺寸因 1024×720 工作区跳过，不代表用户设备多 DPI。真实 0.1.5 → 0.1.6 升级，旧 MSI 被替换（1605），合成本地配置在升级与卸载后保留。
- [Linux CI 53227833529](https://github.com/linzhelan/omp-studio-rust/actions/runs/53227833529)，desktop 164833573836，五项门禁成功；179 passed / 0 failed / 14 ignored，release build 成功（1m31s）。本地最终 release 构建期间云执行器重置，未将未知本地 release 结果当成成功；真实 Linux GPUI 各功能截图与上述真实 Windows 安装版和 Linux CI 分别验收。
- 正式 [预览下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-4a79a2c9) 的两份官方文件实际全量流式下载并独立 SHA256 计算，与发布清单一致：MSI 205168640 bytes，`eb3b7746751c99962de29cc4564f4e667f86e81627c6297b2a811eb2821f37ce`；ZIP 208850426 bytes，`111744d298c439f2ede5af9624edd37ba88ce796a7633d65ec1fdab4341e2060`；清单 188 bytes，`b2c7e23334eb46740d4aafaf784f2ecc20e8d768bcf3306d858055cefc55accc`。

## 第九轮 0.1.7 集成成果

- [新手提示](FIRST-RUN.md)：真实 Linux GPUI 首次空配置、直达 Runtime/模型、未测试不冒充连接、明确项目选择、关闭/恢复及重启、建立首个会话后隐藏、920×685；未启动模型、原生配置字节不变。Hosted Rust 测试和编译通过，宿主自动化点击过程有 OCR/timing 缺口，不将之称为整项通过。
- [逐服务 MCP 诊断历史](MCP-DIAGNOSTIC-HISTORY.md)：实际官方 Runtime 同名全局/项目服务分别返回工具、失败阶段和实际 slow cancellation、旧定义拒绝，GUI 真实查询/取消/失效及跨作用域结果保留；不表示当前所有会话服务器一直在线。
- [终端选区到草稿](TERMINAL-QUOTE.md)：实际 GPUI 本地 sh 输出中 @ 和 U+202E，空选区、显式预览/取消、切换 tab / session / project 作废，确认只追加到对应独立草稿；10 个持久化检查始终 0 条已发送消息。未把输出自动送给模型。
- [独立严格 Runtime](https://github.com/linzhelan/omp-studio-rust/commit/d76d4f97852bc8235ade911dd1e08ac7236bf938)：实际 Windows/Linux 包装器经系统凭据库真实验收只向选定配置的本地模型发六个预期 POST、无其它代理尝试；批准受限文件读写及故障拒绝。仍需 Rust adapter 实际端到端和显式受控 GUI，当前发布不启用严格密钥录入。

最终 0.1.7 源码格式、全目标检查、Clippy 和 191 项常规测试（0 failed、15 ignored）通过；13 项实际集成测试全部单独通过：旧原生分支/对话/Git AI/MCP 会话/Agent Hub/真实 journal 恢复/模型目录/插件选择性解析/合成崩溃/官方 Runtime 安装与新增逐服务 MCP native diagnostic fixture（8.28 秒）。后者真实两个同名 scope、失败阶段、实际启动后取消、变更定义拒绝未启动、无未选中服务调用。Runtime 安装/诊断 42.20 秒。全部隔离 profile、本地合成模型/服务，无生产模型调用；最终 release 构建及真实 Windows MSI 验收已通过。

最终同一 0.1.7 Rust 源码 Linux `cargo build --release --locked` 本地成功（9m22s，二进制 63,586,952 bytes，SHA256 `a8fa3b4112ccb4edd3119b291b71bd9e5d24446f988c6b931cfd2dc44740ed57`）。新隔离合成 profile，1280×850 原生 GPUI 首次工作台及设置真实启动、官方 Runtime 检测绿状态、首屏新手提示、正常 WM_DELETE_WINDOW 退出 0；无模型或真实账号请求。[真实最终 Linux Release 原生首页](phase9-release-home.png)。

### 0.1.7 实际 Windows/Linux 发布验收（f7ac88eb）

- [Windows CI 53230178125](https://github.com/linzhelan/omp-studio-rust/actions/runs/53230178125)：desktop 164841189324 / publish-preview 164843301954 全部通过。Windows 177 passed / 0 failed / 15 ignored，另官方独立 Runtime 安装诊断 1 passed（27.60 秒）。
- 真正 per-user MSI 安装，六个 payload 文件、版本、快捷方式验证。实际 hosted Windows 原生 GPUI 窗口 96 DPI / PerMonitorV2 awareness=True，920×685、980×700 响应并正常关闭，卸载；工作区 1024×720 限制，较大尺寸跳过，不代表用户不同物理 DPI。实际旧 0.1.6 → 0.1.7 MSI 升级，验证旧版不存在（1605）、升级及卸载后合成配置保留。
- [Linux CI 53230178168](https://github.com/linzhelan/omp-studio-rust/actions/runs/53230178168) job 164841189761 成功：191 passed / 0 failed / 15 ignored，最终 release build 1m19s。另完整 Linux 本地 release 构建及真实 VM GPUI 窗口、13 项实际独立集成测试通过。
- 正式 [预览下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-f7ac88eb) 两份官方文件分别实际完整流式下载并独立 SHA256 验证与发布清单一致：MSI 205205504 bytes，`3b807c09d1a44e4fed6c39e4259d9c52cd9e5f7b7e58a783571ae2d49e61de6e`；ZIP 208887574 bytes，`b2a93018fe666f8ece3627509abb13498628c773cd5e4da95c8a6e326a3c3955`，清单 188 bytes，`e4e79788b134effba458d097d971b9b91a2b00184591faecde0f7801e4b360c0`。
- 独立真实严格 Windows Rust adapter E2E [CI 53230014323](https://github.com/linzhelan/omp-studio-rust/actions/runs/53230014323) 通过：实际经过验证的打包 PE 与系统凭据库、显式读写审批/拒绝、vault 撤回阻断、零其它外联尝试。GUI、发布 pin、真实用户凭据和能力范围还需单独实际验证，未默认开放。


### 第十轮 0.1.8

- [编辑器选区引用实机验收](EDITOR-QUOTE.md)：选中已保存或未保存的准确文字，显示本地预览、范围及来源；取消不改草稿，确认只追加当前已存在的目标会话草稿；不会自动发送、保存或创建会话。实机验证同/跨项目切换、无选择、未保存编辑、特殊字符及原有附件不变。
- [按作用域管理 marketplace 插件实机验收](PLUGIN-SCOPED-GUI-SMOKE.md)：两处同名记录的项目/全局标识准确；取消不写入；启停只改变指定 registry 与锁文件，陈旧配置拒绝执行，不执行扩展。npm 等未支持来源仍保持只读。
- 原生 Windows 桌面快捷键、终端焦点隔离、拖动分栏与缩放布局（hosted 单一 DPI）实际验证，见 [Windows 快捷键与布局记录](WINDOWS-SHORTCUTS.md)（物理 IME/多 DPI 尚未验证）。
- 独立安全 Runtime 的实际 Windows 与 Linux Rust adapter 验收，见 [凭据研究](CREDENTIALS.md)。这不是当前常规模式的安全密钥 GUI；新用户专用 OS 凭据初始化与受限图形对话正在单独验证。

0.1.8 最终候选 Linux 本地五项门禁全部通过：195 项常规测试，16 项默认忽略；随后 14 项实际官方 19.9.2 / 隔离 fixture 全部通过，包括明确写入测试完成标记的 marketplace 作用域变更和实际独立安装 Runtime 版本诊断。Linux release 实际原生 1280×850 窗口启动、设置点击与 WM_DELETE_WINDOW 正常退出，63,681,304 bytes，SHA256 `28596acae41a6252da0316cd9799d7d5c01702cf9f6549ea8fafaf4e66a1812c`；[首页](phase10-release-home.png)、[设置](phase10-release-settings.png)。Windows 主发布流程新增实际原生快捷键/布局与实际 scoped plugin adapter 作为回归门禁；实际发布验收如下。


### 0.1.8 实际 Windows/Linux 发布验收（a2922aa5）

- [Windows CI 53233611320](https://github.com/linzhelan/omp-studio-rust/actions/runs/53233611320)：desktop 164852230703、publish-preview 164854955778 全部成功，181 项常规测试、0 失败、17 默认忽略，另真实原生快捷键/布局 1 项（9.19s）、官方独立 Runtime 安装诊断 1 项（37.73s）及实编译 scoped plugin adapter 1 项（4.22s，明确完成标记）。
- 真实每用户 MSI 安装、文件版本和快捷方式验证、原生窗口 PerMonitorV2 awareness=True（hosted 单显示器，并非物理多 DPI）、正常关闭、卸载。实际 0.1.7 → 0.1.8 MSI 升级，旧版不存在（1605），新版本安装正常、旧本地合成 profile 保留，卸载后 profile 保留。
- [Linux CI 53233611331](https://github.com/linzhelan/omp-studio-rust/actions/runs/53233611331) job 164852230769 成功：195 项常规测试、0 失败、16 默认忽略，完整五项门禁；本地另完成 14 项实际官方 Runtime/合成 fixture。
- [后续独立严格编程能力设计](STRICT-CODING-CAPABILITIES.md) 记录受限工具与审批边界、拟议的文件搜索、精确编辑与显式恢复；设计不等于功能已交付，标准 Runtime 与本版安全入口不变。
- 正式 [预览下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-a2922aa5) 两份发行文件已实际完整流式下载，独立 SHA256 与发布清单一致：MSI 205250560 bytes，`3c630f8232826193c0525a1ae30ca4accea44b4cdd950ecfbe9792e39d247790`；ZIP 208938761 bytes，`25aa4a450f5633cbd92a851128a56c33657f98b08d794ab8e0906790ebbf0272`；清单 188 bytes，`7f09e78e7f38d8fff04bc412270f0e29b832ffe239f0b07531a4616c0e407f12`。


### 第十一轮 0.1.9：独立安全密钥实验预览

- 新版将可选专用安全模式与普通 OMP 明确分离。Windows x64 仅接受固定、逐字节验证的独立运行时。用户主动下载（约 400 MB，可取消）并独立确认安装，不自动启动或覆盖官方运行时。真实 Windows 下载取消与完整数据安装验收见 [专用下载](STRICT-DOWNLOAD.md)。
- 新用户的专属 OS 凭据库无需预置普通 OMP master key；专属目录访问权限及不可修改的已验证运行时租约实际 Windows 测试、密钥失效与异常配置阻断。明确端点配置、六种兼容预设仅填公开字段，无自动目录/模型请求。密钥遮蔽、禁止普通剪贴板/撤销、误填公开字段拒绝、实际加密存储、非秘密专用 ID 显式复制。
- [Windows 全流程真实原生 GUI](STRICT-GUI-V2-WINDOWS.md)（53239803159，实际 126.96s）。实际用户式直接下载、另行安装、配置审核、创建专属 OS vault、遮蔽录入、复制配置 ID、明确启动独立会话、SSE、空输出一次请求不自动重试、关联读审批、拒绝写入、完整内容与显式写审批、凭据丢失拒绝且无普通模式回退；使用真实已发布 Phase14 PE、受控合成模型及 runner vault。9 次预期本地 POST、零其它目录/代理尝试、stock 未改变、无合成明文凭据持久化。截屏与自动测试不可替代用户真机、多 DPI/IME 或生产商业模型验证。
- [独立原生运行时证据](STRICT-PHASE14-VERIFICATION.md) 包含原生 Windows/Linux、实际 Rust host、兼容端点、完整公开发行文件独立流式校验；优化受保护运行时身份核验不重复完整解码/散列，不降低首次完整 SHA 核验。实际性能只代表托管 runner 的合成流程。
- 可选安全模式当前仅允许受审批的文件 read/write，不是 OS 沙箱，不提供 Shell/MCP/Skills、附件、原生 OAuth 或严格模式快照恢复。保留普通工作台功能；更友好的专用配置选择器及精确代码修改/恢复为后续工作。用户指南：[安全模式快速开始](STRICT-QUICKSTART.md)。
- 最终主分支 Windows/Linux 五项门禁、真实生产程序入口与真实上一版安装升级、完整发行文件验证通过。


### 0.1.9 实际发布验收（f2dc085e）

- [Windows CI 53264991190](https://github.com/linzhelan/omp-studio-rust/actions/runs/53264991190)：desktop 164952298974、publish-preview 164956311743 均成功；207 项常规测试、0 失败、22 默认忽略，另实际快捷键/原生布局 1（8.53s）、官方独立 Runtime 1（36.72s）、原生插件作用域 1（4.17s，确切测试体完成标记）。完整五项门禁。
- 实际最终非测试生产 ZIP 程序进入 Runtime / 账号，显示 Windows x64 可选严格模式绿色审核状态，打开确切的独立 Runtime 安装初始窗口，未点击后续下载/安装/模型/密钥操作。真实 native 截图 [设置](screenshots/windows-019-production-strict-settings.png) 与 [初始面板](screenshots/windows-019-production-strict-entry.png)，[实际结果](screenshots/windows-019-production-strict-result.json)。96 DPI、精确进程出站阻断、观察到代理尝试为0、stock及dedicated预期槽计数均0、专属运行时及下载/配置目录未创建、原合成项目/随包官方 Runtime 不变，正常退出。实际生产程序 SHA256 E5215A0F4B1B1AB268096A0074CCEDE98D69788BD7327BDEB26A5F46E8F078EF，证据工件 ID18452837191，ZIP SHA256 032fea0260e8911d0c7526a2c519440a1ab36d23bffd1edf15d77bcf0f0c70b2。专用密钥配置与实际流式/审批完整路径由独立真实 GUI fixture 验证，生产 smoke 没有真实用户密钥或模型操作。
- 实际 Windows per-user MSI 安装、全部 payload、版本信息、快捷方式、原生 PerMonitorV2 awareness、正常关闭、卸载。实际从经过校验的 0.1.8 MSI 升级至 0.1.9，原本地合成配置保留，卸载后仍保留。托管单显示器 96 DPI，不宣称真实多显示器/物理 IME。
- [Linux CI 53264991253](https://github.com/linzhelan/omp-studio-rust/actions/runs/53264991253) job164952298964 成功：218 常规、0 失败、24 默认忽略，完整五项检查。另 [实际官方 Runtime 14/14](STOCK-NATIVE-FIXTURES.md) 确切 19.9.2 SHA，真实本地模型 RPC、审批、分支、Agent、Git、MCP、作用域插件和安装诊断；独立仅回环的网络与 PID namespace，完全隔离合成配置。
- [0.1.9 正式预览发布](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-f2dc085e) 两份完整发布文件均实际流式读取且独立 SHA256 与官方清单一致：MSI 205549568 bytes，86fe1a2094e03a841c28aa92622bda3b8512bf7c06cedd8519609611d119e0ed；ZIP 209250800 bytes，ee2c4ebee3606a64774814db0b8b7736c921a8431379df1409b68cea23c34b41；清单 188 bytes，9a38224e7f0ea5822fd391a72320d4c94a38e6c1c8540629ab33b0e77f3a5d1f。

### 0.1.10 开发证据（发布前候选）

- 专用配置选择器可在独立设置中明确浏览受保护的本地公开清单、查看身份后缀/参考日期、选择并审核精确项目和路由、通过既有系统凭据无需重新填写 API Key 打开独立严格会话。清单不读数据库内容、凭据或联网；手动输入保留。[独立真实 Windows 原生验收](STRICT-PROFILE-CHOOSER-UI-WINDOWS.md)，2027-01-02 托管原生测试 53266359750：4 项 GUI 绑定、1 项安装门禁、1 项完整真实窗口交互全通过。这是下一版集成候选贡献，非 0.1.9 已发行功能。
- 严格文件路径独立候选 [53266591296](https://github.com/linzhelan/omp-studio-rust/actions/runs/53266591296)：Windows/Linux 53 项各自通过并实际验证忽略规则、过期审批拒绝、原始 UTF-8 BOM/CRLF 字节及 SHA-256；没有生产启用、发行或新运行时审核。继续精确编辑和安全恢复后再独立审核。

- 合并候选 `b35c768e` [双平台五项 Cargo 验收](https://github.com/linzhelan/omp-studio-rust/actions/runs/53267387625)：Windows 214 通过/22 忽略，Linux 225 通过/24 忽略，0 失败；Clippy 有警告。合并后 [真实 Windows 原生选择器会话重开](https://github.com/linzhelan/omp-studio-rust/actions/runs/53267387662) 4+1 绑定/门禁与 1 项完整实测通过（167.65 秒）。后续正式发行验收见下节。

- 独立对话窗口 P0 输入增强：`@` 文件和文件夹搜索、键盘 Tab 补全、异步有界路径检索、过期 token/项目绑定防护，独立草稿和中文输入组合态保护，不自动发送。Windows 3 路径测试+原生 GPUI 1 项；Linux 4 路径测试+原生 GPUI 1 项通过，各自 `cargo check --all-targets --locked` 成功。真实测试、限制和操作：[POPOUT-REFERENCES.md](POPOUT-REFERENCES.md)，未进入 0.1.9 安装包。

- P0 服务商生命周期：完整目标配置及全文件版本逐项审核、明确确认保存/删除、正在使用/未知模型/默认/定时任务/原生终端及账号依赖保护、异步本地写入互斥、保留不相关配置和凭据引用、历史与收藏。真实双平台合并候选 [53269445280](https://github.com/linzhelan/omp-studio-rust/actions/runs/53269445280) 全五项 Cargo 验收成功；Windows 217/0/23 忽略，Linux 228/0/25 忽略，Provider 及 Popout 各 1 项真实 GPUI handler 测试双平台通过。无真实模型或密钥，非跨程序事务锁。见 [PROVIDER-LIFECYCLE.md](PROVIDER-LIFECYCLE.md)。

### 0.1.10 正式发布验收（617b0d47）

- [Windows 正式 CI 53270412404](https://github.com/linzhelan/omp-studio-rust/actions/runs/53270412404) desktop 164969491186 与 publish-preview 164972810097 均成功；五项 Cargo 门禁通过，217 passed/0 failed/23 ignored，实际 Windows 原生快捷键/ConPTY/布局 1/8.95s、独立官方 Runtime 1/37.63s、插件 scope 1/5.06s。 [Linux CI 53270412399](https://github.com/linzhelan/omp-studio-rust/actions/runs/53270412399) job164969491167 五项门禁成功，228 passed/0 failed/25 ignored，14 项官方固定 Runtime 实测全部通过（loopback-only）。
- Windows per-user MSI 实际安装/卸载和 ZIP payload，实际 0.1.9→0.1.10 MSI 替换而非并存安装、合成配置保留，升级版卸载后仍保留。单一 hosted 设备测试，不宣称物理多 DPI/实际用户 IME。
- 非测试打包程序 Runtime / 账号绿色可选入口、明确点击后实际初始原生对话框；未点击下载、录入密钥或连接模型。 [实际设置截图](screenshots/windows-0110-production-strict-settings.png)、[初始对话框](screenshots/windows-0110-production-strict-entry.png)、[结果 JSON](screenshots/windows-0110-production-strict-result.json)。实际程序 SHA256 E0319F8451F4D9AA24A608D02CF16742E70A8E3132172813441AB9D840D36FA5，证据 artifact18455341077 ZIP588269 bytes SHA256 920e7206580d39227eaeb3fa99d95dc16016db5aa7e35560005e916915165d49；零代理请求、普通及专属凭据槽0、出站阻止、无专用下载或配置自动创建、合成项目未变、正常退出；绿色入口由截图实际确认，英语 OCR 不支持中文验证。完整真实配置选择/重开由此前独立原生 fixture 证明。
- [0.1.10 正式预览与下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-617b0d47)：两份官方公开文件实际完整流式读取并独立校验，MSI205623296 bytes SHA25664fd2c43ac733f5449fe2d69b3c8c14bdeb98200cbcdb50acb9a93654a36a25e；ZIP209329819 bytes SHA256226898160753f5e58f243d33d22faf1087f9cde24097260b673824fc162f179c；SHA256SUMS188 bytes SHA25690c38505ce402f48960ba02cd85d25601efde11b623dd01b77c3534514476cec。严格 v3 编辑仍是独立实验，普通单文件重新应用和 MCP 新审核不在本次正式下载内。

### 0.1.11 功能（开发验收记录）

- 普通快照安全单文件重新应用：[双平台实际鼠标及磁盘验证](SNAPSHOT-REAPPLY.md)。
- MCP配置范围和服务完整定义审核，过时变更拒绝，不执行服务：[双平台真实验证](MCP-REVIEW.md)。
- Skills完整目录启用审核，不执行技能和不覆盖目标：[双平台真实验证](SKILL-ACTIVATION.md)。
- 对话/历史本地 Markdown 新文件导出（无覆盖、会话版本保护、不含草稿和图片数据）：[双平台真实验证](SESSION-MARKDOWN-EXPORT.md)。这些改动已随0.1.11发行，详见正式验收。

- 用户要求的极简主/独立对话输入区：只显示必要控件，次要功能按需；保持真实权限、附件、IME、引用和发送/停止/队列。最终 [实际 Windows/Linux 合并候选](https://github.com/linzhelan/omp-studio-rust/actions/runs/53276884191) 全五项检查通过：Windows 229/0/28，Linux 242/0/30；实际鼠标、原有输入与引用回归均通过。[六张真实 Windows 截图](COMPOSER-DESIGN.md) 已入库。正式安装验收见下节。

### 0.1.11 正式发布验收（d47743c8）

- [正式 Windows CI 53277670471](https://github.com/linzhelan/omp-studio-rust/actions/runs/53277670471) desktop164992863651 与 publish164995806685 均成功；五项 Cargo 门禁通过，229 passed/0 failed/28 ignored，实际 Windows 快捷键/ConPTY/布局1/8.51s、独立官方 Runtime1/22.59s、插件范围1/4.17s。 [正式 Linux CI 53277670495](https://github.com/linzhelan/omp-studio-rust/actions/runs/53277670495) job164992863876 五项门禁及242 passed/0 failed/30 ignored，14 项官方固定 Runtime 实测 loopback-only 全通过。
- 上述精简输入框、导出、快照重新应用、MCP及 Skills审核均以实际 Windows/Linux fixture 验收，真实[主与独立窗口六张截图](COMPOSER-DESIGN.md)。实际 per-user 0.1.11 MSI 安装卸载、ZIP 内容与从经过校验的0.1.10 MSI 升级替换旧版并保留合成本地配置、卸载后配置保留已验证。
- 实际非测试打包程序的绿色可选 v2 strict 入口：[设置截图](screenshots/windows-0111-production-strict-settings.png)、[初始验证窗口](screenshots/windows-0111-production-strict-entry.png)、[结果 JSON](screenshots/windows-0111-production-strict-result.json)。证据 artifact18457876204 SHA256 46b6bef15e4edfeaa37d2a7ab578fb0864fff09298f4b74ed55761fe9e3682f5；实际 exe SHA256 C8E7455B5BDDFD24928A7542D33D43B7AEA3DBD6CD7C6B24DB2B30306F39DD36，实际入口点击、正常退出、出站阻止、零 proxy/vault 数、无自动下载或配置创建、合成项目与固定 Runtime 不变。严格 v3 仍未启用；用户实际物理 DPI/IME/商业账号未实测。
- [0.1.11 正式预览与下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-d47743c8) 两个实际公开文件完整流式读取并独立 SHA256 匹配：MSI205725696 bytes SHA45ef90dcfff533cabc5ed1aee0beacdb804e1fe509b5094806e81150afd402e6；ZIP209441726 bytes SHAed91dc0994868a98eb2e8c3692840c4574e83153fbe0bee57f04aff9c12f3f77；SHA256SUMS188 bytes SHAd6369e5a1dc7f7080a5c6ef6a2ff722b9b01eac2baafd474ffa0395ef16456ed。

### 0.1.12 Windows 预览（已发布）

- [最终验收、安装包与校验](FINAL-RELEASE-GATE.md)；源提交 `bea1974b34e916a3fc2a55eb8dfb7a63f235b131`。双平台五项门禁、Linux 264/0/31、Windows 250/0/30、真实原生验收、Windows 安装卸载与 0.1.11 升级保留配置、发行文件完整下载及摘要全部通过。
- [真实原生复杂审批](APPROVAL-DIALOGS.md)：主窗口与独立窗口同一到达身份、独立草稿、显式表单/多选/取消、旧协议回退；Linux 真实窗口和精确本地 stdio 应答通过。
- [可选后台系统通知](SYSTEM-NOTIFICATIONS.md)：默认关闭、真实后台状态、不含敏感内容；Windows Shell API 接受/清除通过，不等于实际用户系统横幅展示。
- [宽目录分页](FILE-TREE-PAGING.md)、[可信外部 IDE](EXTERNAL-EDITOR.md)、[快照存储核对](SNAPSHOT-STORAGE.md)：整合编译及常规测试通过；可信编辑器需明确选择并核对程序、项目与普通文本文件，不执行项目命令。Windows 用户实际外部 IDE 调用未实测。
- 严格 v3 最后一次真实核验的编辑只读审查，真实 Windows 严格回归通过；没有独立认证逆操作，不提供严格模式恢复写入或重放，普通模式保留安全快照恢复。
- [候选性能及发行门禁](FINAL-RELEASE-GATE.md)：实际 Windows 性能、真实双平台原生测试和发布工件完整校验均通过；未覆盖物理多 DPI、真实用户中文 IME、macOS 完整运行及真实商业账户。

### 0.1.13 Windows 预览（已发布）

- [Agent Hub 真实生命周期与控制身份](AGENT-HUB-CONTROL-IDENTITY.md)：同一原生 ID 被新生命周期复用时旧按钮与旧回执不再误绑定；明确停止二次确认失效、请求超时结果未知及原生终态，不虚构独立暂停/重试。隔离状态模块 8/8。
- [MCP 诊断配置版本](MCP-DIAGNOSTIC-HISTORY.md)：配置变更、删除、恢复旧定义或核验失败不再复活旧成功；保留有界明确标记的历史，旧工具名不显示。隔离实际元数据模块 9/9。
- [严格精确编辑只读审核](STRICT-CODING-CAPABILITIES.md)：显式核对确认后比较经核验的原样转义旧/新 JSON 字符串；不解码隐藏字符、不再认领恢复授权。隔离收据模块 4/4。
- [普通模式非完整文本变更审查](SNAPSHOT-NONTEXT-REVIEW.md)：超限文件仅元数据、原有有界读入二进制仅摘要；不读取敏感路径、不提供恢复/备份、明确无法保证未观察到内容变化。隔离快照模块 22/22。
- [普通凭据偏好](CREDENTIALS.md)：确认绑定审核过的配置版本、目录/项目和凭据服务存在状态；配置变动拒绝陈旧确认，不改变上游明文回退边界。
- [最终发行验收](RELEASE-013-VERIFICATION.md)：本地五项门禁、Windows 260/0/31、Linux 274/0/31、两平台真实原生验收、Windows 可信外部编辑器隔离后端、严格 v3 已验证只读片段、实际安装卸载及 0.1.12→0.1.13 升级、完整公开下载 SHA256 全部通过。用户设备的真实 IDE GUI、IME、多 DPI、macOS、商业账号以及上游缺失协议仍不宣称完成。
