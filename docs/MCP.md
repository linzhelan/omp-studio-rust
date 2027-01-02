# MCP 配置与连接诊断

以 OMP v19.9.2 为基准。Studio 原生设置管理 `.omp/mcp.json`（项目）和当前 OMP profile agent 目录中的 `mcp.json`（全局）。其他客户端或插件的 MCP 定义由 OMP 自身发现与管理，不假称 Studio 的原生列表覆盖全部来源。

## 单服务连接与工具列表

1. 选择作用域并审核服务配置。保存、导入后默认关闭；明确启用后才能测试。全局 `disabledServers` 优先于 `enabledServers` 与服务的 enabled 值；项目中的同名覆盖也必须考虑全局列表。
2. 点击某个服务的「连接测试」，确认所示服务、范围和目标。只有确认后才创建独立 OMP RPC 进程。
3. 独立进程用 `--no-tools --only-mcp <name> --no-session --no-extensions --no-skills --no-rules --no-context-files --no-lsp --no-ui`，避免启动其他 MCP 或运行 Agent 工具。全局测试使用独立临时目录与 `--untrusted-project`，项目测试保留选定项目的工作目录。
4. 官方 `get_available_commands` 必须宣告内置 `mcp` 命令，`/mcp list` 必须确认所选目标、范围及启用状态；再向该运行时发送 `/mcp test <name>`。在发送测试命令前重新核对原生配置是否发生变化。两次命令都要求 RPC 返回 `agentInvoked:false`。
5. OMP 官方实现连接实际目标、获取 `tools/list`、断开临时连接，结果含真实工具数量与名称。Studio 仅解析这些明确字段，不显示任意原始日志或认证错误，不执行任何 MCP tool。超时/取消/不支持格式都不会被描述为成功。

成功只证明该次临时连接成功，不代表其他会话仍在线。OMP RPC 启动需要已配置可用的模型，但此诊断不会向其发送消息。在没有可用模型、未声明 builtin 或连接失败时，保留按单服务打开 OMP 官方终端诊断的入口。OAuth、持久会话重连/运行日志仍由 OMP 官方界面负责。

## 当前 RPC 会话的真实能力与控制边界

MCP 页面将“当前会话能力”“原生配置”和“独立连接测试”分开显示。选项只读取已运行的当前 OMP RPC 会话；没有 Runtime 时不自动启动。明确刷新只发 `get_state` 和 `get_available_commands`，不会发送模型提示、执行 MCP 工具或启动另一个 OMP 进程。

- `get_state.dumpTools` 仅是当前 Agent **顶层**工具定义。Studio 保留符合 OMP 命名规则的 MCP 工具名，不保留或显示 schema、description、参数、系统提示或原始日志。OMP 默认 `tools.commands: true` 将很多 MCP 工具挂载给 bash/eval，这些不会出现在 dumpTools；空列表绝不是连接失败证明。
- 官方 `available_commands_update` / `get_available_commands` 中 `source: "mcp_prompt"` 的安全格式名称是真实注册的 MCP prompt 命令证据，不证明服务此时在线，也不暴露配置来源作用域。Studio 不把配置、提示和顶层工具名称猜测为 live PID、连接状态或完整实时工具列表。
- OMP v19.9.2 的 RPC / ACP 实现没有可靠的单服务启停、重连、完整连接日志接口。[MCP helper](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/slash-commands/helpers/mcp.ts) 中 `/mcp list` 仅列原生定义和有效 enabled 配置；`/mcp reload` 仅调用 `refreshCommands`，RPC [实现](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/modes/rpc/rpc-mode.ts) 传入的是命令元数据更新；`/mcp reconnect <name>` 返回需要 TUI 的说明。Studio 不把这些结果标记为成功重新连接。
- 需要原生 TUI 服务状态或单服务重连时，选择一个已审核的原生服务，明确确认“打开独立 TUI 服务管理”。不同于无工具的单服务测试终端，此独立 OMP 进程允许以 `--only-mcp <name>` 自动连接所选服务；不自动发送任何指令。先手动执行 `/mcp list` 核对来源与状态，再按需执行 `/mcp reconnect <name>` 或 `/mcp reload`。以 TUI 真正报告的结果为准；不是原 RPC 会话。共享 MCP daemon 的重连/重载可能影响其他会话，运行时启动也可能涉及提供商目录与配置凭据命令。

### 将新配置应用于当前会话

对已运行的工具模式会话可明确二次确认“应用配置：重开整会话 Runtime”。程序检查 OMP 的 `isSettled:true`、同一会话 ID、无等待中的 RPC、任务、待审批、排队、定时发送、活动工具、项目快照或 Git/文件操作。保存草稿并请求既有保存流程后，通过关闭原 OMP stdin 发起正常退出，持续处理最后的完整 RPC 事件；不会强制终止，不会同时启动第二个 Runtime。

只有旧子进程已实际退出（成功状态、stdout 已结束、没有未完成交互/工具）、仍选择同一项目与会话、保存可用且配置未切换时，才启动同一原生会话 ID。运行时可能重新发现多个已启用服务、联系提供商及解析凭据命令；共享 daemon 不保证单服务进程一定重启。这是整个会话 Runtime 的重开，不是单服务 reconnect，也不是在线状态证明。如果未能确认完整退出或会话已改变则不自动重开；超过 15 秒仍安全等待，不主动 kill。取消自动重开只取消后续启动，不能恢复已关闭的 stdin。请在等待期间保留 Studio 窗口；应用自身的普通退出仍遵循既有关闭清理机制。

### 实际协议验证

新脚本 `scripts/mcp-session-smoke.py` 使用用户提供、SHA-256 校验的 pinned OMP、本地 stdio fixture、临时 HOME/profile/project、空凭据、本地 keyless 模型（不调用）及拒绝转发的 loopback proxy。fixture 遵循 initialize 协议，允许 OMP 的 server/discover 元数据协商回退，拒绝实际 tools/call 或 prompts/get。

已实际运行：OMP 19.9.2 返回顶层 `mcp__fixture_echo` 和 `fixture:hello` MCP prompt；三个 RPC slash 命令 `/mcp list`、`/mcp reload`、`/mcp reconnect fixture` 都返回 `agentInvoked:false`，预期配置/元数据/TUI-only 输出匹配，服务启动标记没有增加。stdin EOF 后等待进程成功退出，再按相同 session ID 重开，重新得到两项能力证据。没有调用模型或 MCP 工具，没有真实用户凭据或外部服务。脚本可另接编译后的 Rust 测试二进制测试 Studio Agent 适配器；Windows 和真实共享/远程 MCP daemon 影响需在授权的实际环境验证。

## JSON

- 导入只支持原生 `mcpServers` 针对 stdio、http 或 sse 的基础定义。拒绝覆盖同名服务、明文 env、认证字段、嵌入 URL 凭据及不支持字段；整批验证成功后才写入，全部强制关闭，不导入全局启用覆盖。用户需先检查任意自定义命令参数是否含秘密，程序无法可靠识别所有任意字符串中的密钥。
- 导出是连接骨架模板：保留名称、传输类型、命令或地址，清空 args/env，不复制 headers/OAuth/其他字段，所有服务关闭；新建本地文件且绝不覆盖。命令路径或 URL 路径自身仍可能有敏感信息，谨慎分享。它不是完整的认证备份。
- 现有配置检查遵循原生作用域，较高优先级的全局强制启用或禁用会显示明确说明。不能满足默认关闭保证时拒绝项目导入/保存，而不是错误报告禁用。

## 已验证

在隔离临时 Linux HOME 与 OMP profile（无真实用户凭据）运行官方 v19.9.2 CLI，配置一个永不联系的本地 keyless 模型、两个假 stdio MCP 服务：

- `get_available_commands` 返回 `mcp, builtin`；两个服务均未启动。
- `/mcp list` 的响应 `agentInvoked:false`，两个服务仍未启动。
- 项目和全局两种作用域分别执行 `/mcp test test`，响应 `agentInvoked:false`，返回 1 个真实工具 `smoke_tool`；目标服务启动标记存在，未选择服务标记不存在。
- 无默认模型的全新 profile 返回 OMP 原生缺少默认模型错误；已配置本地模型的 profile 不需显式传入 --model 即可诊断。
- 原生配置和 RPC 解析独立 Rust 测试通过；Windows 的真实服务进程退出、远程 OAuth 及 GPUI 整体交互需要集成验证。取消可停止诊断进程，但不能保证外部服务撤销已收到的请求，或独立脱离的子进程停止。

官方依据：[MCP 配置文档](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/docs/mcp-config.md)、[MCP builtin 实现](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/slash-commands/helpers/mcp.ts)、[RPC 协议](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/docs/rpc.md)。

## 第五轮真实桌面验收（Linux）

使用独立 Xvfb 桌面、空白 Studio 数据目录、只含假 stdio MCP 服务的 OMP profile 和一个闭环本地模型地址。OMP v19.9.2 二进制校验 SHA-256 为 `736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f`，所有 HTTP 代理指向关闭的本地端口，不使用真实用户凭据或模型请求。以下为实际 GPUI 画面，不是设计稿。

1. 从会话菜单主动点击「连接 OMP（准备分支）」建立运行时连接，不发送模型提示。进入设置中的 MCP 页面。初始顶层工具为 0，显式点击「刷新会话能力（只读）」后真实显示 `mcp__fixture_echo` 和 `/fixture:hello`。刷新没有增加 MCP 服务启动次数。
2. 点击「应用配置：重开整会话 Runtime」，阅读明确提示并点击确认。旧 OMP PID 88 已退出且不再存在，随后新 PID 227 以同一 UUID `36b7631c-ebe3-40db-96d4-982d608fcd54` 启动。界面显示原进程已正常退出，并再次取得工具与 prompt 元数据。
3. 持久化 Studio 会话保留相同 UUID、草稿 `Draft stays intact` 与 0 Token 使用；本地 fixture 的意外方法/工具调用标记未出现。MCP 服务启动计数仍为 3，因此这里只验证 **整个 OMP 会话重开**，不声称底层单服务物理重启或共享 daemon 状态。实际 pinned OMP idle `get_state` 验证 `isSettled=true`、`hasPendingAsyncWork=false`、`isStreaming=false`、`isCompacting=false`；更新后的 Rust Agent 重开测试也通过。这份 GUI 验收对应严格空闲 guard 的综合 debug 构建，Windows 实机仍需要另行复测。

![真实 MCP 能力刷新](screenshots/phase5-mcp-inventory.png)

![整会话重开确认](screenshots/phase5-mcp-confirm.png)

![同一会话重开后的真实能力](screenshots/phase5-mcp-reopened.png)

### 最终 0.1.3 保存保护正常流程复测

使用最终综合 debug 二进制（SHA-256 `eb68c35b5e6966ded350030e244de4c69aab33f8741c9f69c286112aae719076`）及新隔离测试目录，打开重开确认卡后返回会话，将草稿由 `Before save guard` 实际键入替换为 `Edited draft must persist before restart`。以 5 ms 间隔检查持久化文件及旧进程，确认 3.339 秒时文件已含新草稿，旧 OMP PID 98 仍在运行。返回 MCP 页面再确认重开，旧 PID 98 消失，新 PID 247 使用同一会话 UUID `04b1a0fc-75ca-4a2b-95cd-5ac6d14d81a8`；持久化草稿正确、0 Token、未触发意外工具或服务方法。此次验证了新增保存保护的正常流程及实际先保存后重开顺序，但未命中异步保存尚未完成的瞬态提示，不声称已覆盖该竞态分支。


## 0.1.14 可选 Runtime 扩展

默认官方 OMP 19.9.2 不改变。用户可以明确选择单独编译、独立校验摘要的 Studio Runtime 开发版；它不是上游官方签名版，也不属于严格模式。设置显示原生管理器的真实会话连接观察与上次 Host 报告，不能用 PID 或工具数量推导在线状态。只有已核验的单个已配置、已连接、独占 stdio 链路支持明确审核后二次确认断开，原生审核一次性且过期、拒绝共享或忙碌状态。操作仅影响当前连接，不修改配置、不主动连接、启动、重启、执行工具或强制杀进程。详见 [Runtime 扩展](../runtime-extension/README.md)。

### 0.1.14 发行与验收（2027-01-03）

已发布 [Windows 预览版 0.1.14](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-d5760405)，对应源码 `d57604052be639eec2538e1b2be6f79c766051fe`。安装包和便携包都保留官方 OMP 默认 Runtime；可选开发版独立下载，不会自动安装或覆盖官方文件。

- [Windows x64 MSI 安装包](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-d5760405/OMP-Studio-Windows-x64.msi)
- [Windows x64 便携版](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-d5760405/OMP-Studio-Windows-x64.zip)
- [Windows x64 可选 Runtime](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-d5760405/OMP-Studio-Optional-Runtime-Windows-x64.zip)
- [Linux x64 可选 Runtime](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-d5760405/OMP-Studio-Optional-Runtime-Linux-x64.zip)
- [SHA-256 校验清单](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-d5760405/SHA256SUMS.txt)

启用需先完成任务、正常断开现有 OMP 会话，解压可选 Runtime 到独立目录（Linux 为解压的二进制赋予执行权限），在设置的 oh-my-pi Runtime 页面填写「运行时完整路径（留空自动查找）」并点击「保存并检查」。准备一个普通会话，在 MCP 页面刷新「当前会话 MCP 能力」。仅满足单连接断开条件时提供审核及确认按钮；恢复默认使用留空后再次保存检查。可选版本未经上游官方签名，只用于明确选择的普通模式。

实际验收： [Windows](https://github.com/linzhelan/omp-studio-rust/actions/runs/53323496309) 265 项测试、[Linux](https://github.com/linzhelan/omp-studio-rust/actions/runs/53323496392) 279 项测试通过，各有 31 项默认忽略的环境相关测试；实际隔离 stock 兼容、可选 Runtime 原生状态/审核/断开 Rust 适配器与正常临时目录清理均通过。Linux 14/14 官方 Runtime fixtures 通过。Windows 真实 MSI 安装/卸载及从 0.1.13 升级保留本地资料通过。未用真实账户或外部 MCP 服务；本次新增界面并未单独完成 Windows 人工点击验收。最终 Windows hosted 性能测试首个可见窗口 91.6 ms（非首帧），工作集约 52.4 MiB；非前台阶段未获得有效焦点控制，结果不完整。

[发行发布验收](https://github.com/linzhelan/omp-studio-rust/actions/runs/53325400902) 核对上述精确 CI 产物、两个可选 Runtime 的 manifest、二进制摘要、许可及原生测试证明后发布。公开下载五个文件后重新计算完整 SHA-256，全部与清单及发行日志相符。

## 0.1.15 发行与验收（2027-01-03）

已发布 [Windows 预览版 0.1.15](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-22f3f697)，对应精确源码 `22f3f697b6f4aa052ca3db585adb8f383d192435`。普通安装器默认仍使用官方 OMP；改进后的独立可选开发版标识为 studio.2。

- [Windows MSI](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-22f3f697/OMP-Studio-Windows-x64.msi) / [便携版](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-22f3f697/OMP-Studio-Windows-x64.zip)
- [Windows 可选 Runtime](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-22f3f697/OMP-Studio-Optional-Runtime-Windows-x64.zip) / [Linux 可选 Runtime](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-22f3f697/OMP-Studio-Optional-Runtime-Linux-x64.zip)
- [SHA-256 校验清单](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-22f3f697/SHA256SUMS.txt)

正常结束现有会话后，将独立 Runtime 解压到另一个文件夹；Windows 选择其中的 `omp-studio-runtime-19.9.2-studio.2-win32-x64.exe`，Linux 对独立二进制赋予执行权限。在设置的 oh-my-pi Runtime 页面填写完整路径，保存并检查，连接一个普通会话后刷新 MCP 能力。支持原生管理器仍掌握的未连接配置经用户确认后连接、独占 stdio 的确认重启/断开；不支持共享、挂载、远程 HTTP/SSE、认证/环境覆盖或已被原生管理器遗忘的配置快捷控制。默认官方运行时无扩展时保留原来的能力与整会话正常重开。细节见 [Runtime 扩展](../runtime-extension/README.md)。

[Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53334816375) 275 项和 [Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53334816369) 289 项默认测试通过，0 失败，各 31 项默认忽略；另行执行实际原生 fixture。两平台可选 Runtime 单服务连接、重启、断开、Rust 适配器、临时目录清理均通过，官方 Runtime 兼容降级通过。Linux 实际原生历史鼠标操作见 [时光回溯](TIME-TRAVEL-HISTORY.md)，14/14 官方隔离 fixtures 通过；Windows MSI 安装卸载及 0.1.14 升级保留资料通过。没有真实模型、账户或外部服务参与测试，未单独执行 Windows 的新历史界面鼠标测试。

[发布验收](https://github.com/linzhelan/omp-studio-rust/actions/runs/53338169762) 的第二次尝试成功（第一次 GitHub API 网络超时，未进行发布）。发布前核对两平台精确成功测试、产物、完整归档哈希、原生 manifest 和真实测试证明。公开五个文件均完整下载并再次核对 SHA-256（与发布日志和校验清单一致）。
