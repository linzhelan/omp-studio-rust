# 凭据安全与 OMP 登录

本文记录以官方 OMP **v19.9.2** 为基准的安全边界。Studio 不实现自有密钥数据库，不通过设置表单读取 API Key，不把凭据写进模型配置、日志、命令行或常规 Studio 状态。

## 推荐操作

1. Windows 用户检查系统的 Windows 凭据管理器是否可用。其他平台检查对应钥匙串。
2. 打开「设置 → Runtime → 凭据安全」，点击「检查加密偏好」。此操作仅执行 `omp config get auth.encrypt`，不会读取 API Key 或主密钥。
3. 如需开启 OMP 的加密偏好，可以在 OMP 官方终端执行 `omp config set auth.encrypt true`。这是 OMP 官方设置，不是 Studio 的安全功能，也不是实际加密的证明。
4. 使用「登录账号 / OAuth」完成官方登录。Studio 提供原生账号目录和指定凭据退出功能；账号选择、轮换、凭据写入及 OAuth 由 OMP 自身负责。
5. 自定义服务商配置只接受用户已经设置的环境变量**名称**。不得将真实密钥填入该输入框。使用工具的 OMP 会话启动的外部命令可能继承用户的环境变量，故只在信任运行时、全局配置、项目及其工具的环境下使用此方法。不要把这种环境变量方案理解为进程隔离。

## 为什么暂不提供 GUI 密钥保存

- 官方 RPC 的 `login` 明确拒绝 `secret: true` 的提示，要求使用官方终端。这不是普通文本控件加密码遮罩就能解决的协议问题。参考 [rpc-mode.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/modes/rpc/rpc-mode.ts) 的 `case "login"`。
- OMP 提供 `omp auth import -`，可以从 stdin 导入一个 API key 凭据。它会调用 `openLocalAuthCredentialStore` 合并凭据。但该导入命令不能保证加密成功才写入。[auth.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/commands/auth.ts)、[discover.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/ai/src/auth-broker/discover.ts)。
- `OMP_AUTH_ENCRYPT=1` 或 `auth.encrypt: true` 请求 OMP 使用 AES-256-GCM 加密凭据，主密钥正常情况下由操作系统凭据库持有。但 [sqlite-credential-store.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/ai/src/auth/sqlite-credential-store.ts) 的 `unlock` 仅在获得 cipher 时启用加密；`#seal` 在没有 cipher 时会返回未加密的 `data` 和 `salt: null`。此行为是明确的明文回退，哪怕用户已经请求加密。写入后检查、删除或重新加密也无法撤销先前明文落盘的事实，因此 Studio 不通过 GUI 采集并调用此导入接口。
- 另一种方案是用 Windows Credential Manager 储存 Studio 自有的通用凭据，再通过 `Command.env` 给 OMP 子进程注入密钥。但 [env.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/utils/src/env.ts) 的 `filterProcessEnv` 保留合法环境变量，`filterChildShellEnvInternal` 保留启动器所拥有的变量。运行工具的 OMP 可以将这些变量继承给后续命令；仅避免修改 Studio 主进程环境不等于避免子进程继承。Windows 通用凭据也不是同一用户下不同进程之间的访问控制屏障。为了避免产生假安全感，Studio 不实现这种注入。
- 不直接操作 OMP 私有 SQLite 数据库或主密钥，不编造 RPC，不自动导出全部凭据，不替换用户现有凭据。账号退出仅使用运行时官方的单一凭据 ID，并要求明确确认。

进一步完善 GUI 密钥录入的前提是 OMP 官方提供支持安全秘密提示的协议，或具备可验证、无明文回退的凭据写入模式与明确的凭据范围。即使如此，仍需在真实 Windows 环境验证凭据库不可用情况下的失败行为、账号替换、项目工具进程的环境和密钥隔离，才可启用。

## 验证范围

上述限制为指定发行版本官方源代码审计结论。Studio 本轮不新增密钥输入或存储代码，保留现有跨平台登录与环境变量入口。真实 Windows 凭据管理器和 OAuth 测试需实际环境及授权账号；不能将源码审计替代这些运行验证。
