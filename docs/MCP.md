# MCP 配置与连接诊断

以 OMP v19.9.2 为基准。Studio 原生设置管理 `.omp/mcp.json`（项目）和当前 OMP profile agent 目录中的 `mcp.json`（全局）。其他客户端或插件的 MCP 定义由 OMP 自身发现与管理，不假称 Studio 的原生列表覆盖全部来源。

## 单服务连接与工具列表

1. 选择作用域并审核服务配置。保存、导入后默认关闭；明确启用后才能测试。全局 `disabledServers` 优先于 `enabledServers` 与服务的 enabled 值；项目中的同名覆盖也必须考虑全局列表。
2. 点击某个服务的「连接测试」，确认所示服务、范围和目标。只有确认后才创建独立 OMP RPC 进程。
3. 独立进程用 `--no-tools --only-mcp <name> --no-session --no-extensions --no-skills --no-rules --no-context-files --no-lsp --no-ui`，避免启动其他 MCP 或运行 Agent 工具。全局测试使用独立临时目录与 `--untrusted-project`，项目测试保留选定项目的工作目录。
4. 官方 `get_available_commands` 必须宣告内置 `mcp` 命令，`/mcp list` 必须确认所选目标、范围及启用状态；再向该运行时发送 `/mcp test <name>`。在发送测试命令前重新核对原生配置是否发生变化。两次命令都要求 RPC 返回 `agentInvoked:false`。
5. OMP 官方实现连接实际目标、获取 `tools/list`、断开临时连接，结果含真实工具数量与名称。Studio 仅解析这些明确字段，不显示任意原始日志或认证错误，不执行任何 MCP tool。超时/取消/不支持格式都不会被描述为成功。

成功只证明该次临时连接成功，不代表其他会话仍在线。OMP RPC 启动需要已配置可用的模型，但此诊断不会向其发送消息。在没有可用模型、未声明 builtin 或连接失败时，保留按单服务打开 OMP 官方终端诊断的入口。OAuth、持久会话重连/运行日志仍由 OMP 官方界面负责。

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
