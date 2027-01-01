# 本地配置与在线目录的边界

Studio 默认设置页只读 OMP 原生配置文件，不运行 OMP 子进程、不执行项目/扩展发现、不主动查询模型提供商，也不解析模型配置中的 `!command` 凭据命令。

## 为什么默认不使用 `omp models`

经审计官方 OMP v19.9.2（固定 commit `7b1cdd452dae9650787ed1a42058ea1ee646d643`）：

- [models-cli.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/cli/models-cli.ts) 明确规定普通 ls/find 查询采用 `online-if-uncached`，缓存缺失时会调用网络进行发现。普通查询将 `setCommandConfigValuesEnabled(false)` 设为禁用，避免执行 `!command`；但这并不代表离线。强制 refresh 则允许刷新命令型凭据。
- [commands/models.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/commands/models.ts) 没有为该模型列表命令提供严格离线选项。Studio 不猜测或虚构离线标志。
- [providers.md](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/docs/providers.md) 记录了内置 Charm Hyper 提供商从其公开 models 端点动态发现模型。这意味着即使用户未填写对应 API key，某些内置目录发现也可能联系外部服务。未对该服务发起验证访问。
- [skill-list.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/cli/skill-list.ts) 初始化完整 OMP 设置、发现和扩展根；Studio 不在默认本地库存中执行这类命令。其他来源的技能可由用户主动启动 OMP 官方管理。
- 官方 `config path` 也调用 Settings.init；不需要为了显示本地路径而启动 OMP。

## 实际行为

- 默认模型页列出 `models.yml` / `models.yaml` 的原生自定义模型，标为本地配置，不宣称可用性/在线认证。这不会自动补全内置或发现型模型。
- 用户点击「在线查询目录」后，再次明确确认可能联系多个内置及已配置提供商。仅此时执行非 refresh 的 `omp models --json --no-extensions`；不会执行强制 refresh，也不会主动启用 `!command` 凭据解析。结果只留在当前 settings inventory，换项目/Runtime、刷新本地配置或写入配置后不复用旧的在线结果。失败继续显示本地配置。
- 真实连接测试/账号管理/MCP 测试是另外的用户主动操作。它们会启动 OMP Runtime；官方 [main.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/main.ts) 的 session 创建会触发后台模型目录刷新，[model-registry.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/config/model-registry.ts) 默认策略仍为 `online-if-uncached`。因此确认提示明确提示运行时可能刷新其他提供商目录；不能将无工具模式误认为进程网络隔离。

## 本地路径定位

参照 [dirs.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/utils/src/dirs.ts)：

- 默认 agent 配置根：`$HOME/.omp/agent`（Windows 使用 USERPROFILE），命名 profile：`$HOME/.omp/profiles/<profile>/agent`；`OMP_PROFILE` 优先于 `PI_PROFILE`。
- 支持继承的安全相对 `PI_CONFIG_DIR` 和默认 profile 的绝对 `PI_CODING_AGENT_DIR`。XDG 路径在该版本重定向数据/缓存，不改变 agent 配置目录。
- [env.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/utils/src/env.ts) 会从项目、agent、配置根及 HOME 的 dotenv 文件加载目录覆盖。因此 Studio 在本地检查这些文件是否含目录定位键，不执行或展开 dotenv、不显示值。发现定位覆盖、可疑文件或相对 agent override 时拒绝猜测目录。请将定位变量移至启动 Studio 的系统环境后重新打开。自定义运行时包装脚本自己重写路径不在当前本地解析支持范围。
- 用户可在 Runtime 设置看到计算出的本地配置目录。写配置及明确发起在线查询、模型/MCP 测试、技能更新前都会重新检查本地路径，避免使用陈旧 profile。

此修复不触发外部服务测试；官方协议、目录和行为结论来自固定版本源码审查。纯目录解析、dotenv 键与本地模型映射附单元测试，整应用构建及运行验证由集成流程完成。
