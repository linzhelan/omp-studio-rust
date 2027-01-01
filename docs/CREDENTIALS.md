# 凭据安全与 OMP 登录

本文记录以官方 OMP **v19.9.2** 为基准的安全边界。Studio 不实现自有密钥数据库，不通过设置表单读取 API Key，不把凭据写进模型配置、日志、命令行或常规 Studio 状态。

## 推荐操作

1. Windows 用户检查系统的 Windows 凭据管理器是否可用。其他平台检查对应钥匙串。
2. 打开「设置 → Runtime → 凭据安全」，查看本地加密偏好。此操作仅读取本地配置及相关环境变量是否覆盖，不启动 OMP、不会读取 API Key 或主密钥。
3. 如需开启 OMP 加密偏好，可在界面选择「开启加密偏好」并明确确认，仅保存官方 `auth.encrypt: true`；这不是实际加密的证明。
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

## 本地凭据偏好面板

Studio 的 Runtime 设置现可直接显示本地加密**偏好**及来源，无需启动 OMP。按固定版本官方 `openLocalAuthCredentialStore` 的规则：非空的启动环境 `OMP_AUTH_ENCRYPT` 优先（采用官方精确布尔值解析）；其次选择 `config.yml` 或 `config.yaml`，接受嵌套 `auth.encrypt` 和旧的字面点键（嵌套优先）；未设置则为自动模式。若 dotenv 中可能声明相关环境变量，Studio 仅检查键是否存在，不解析其值，且在没有明确继承环境覆盖时将偏好标为未知。若本地配置或环境显示存在 auth broker，则仅报告存在/可能存在，不读取或显示其地址、令牌或账号，不发起连接。

用户可以明确二次确认，仅将 OMP 主配置的 `auth.encrypt` 设为布尔值 true（保留其他配置字段，但 YAML 格式和注释会重排）。存在环境或 dotenv 覆盖时不提供假有效的写入；Studio 不提供关闭加密入口，不接触 SQLite、OS keyring、认证导出或既有凭据。保存此偏好不迁移既有凭据，不证明 OS vault 可用，也不证明任何一行凭据已加密。在官方 OMP 中主动登录前，界面另行提示其运行时可能刷新模型目录、解析凭据命令及发生明文回退。

## 其他桥接为什么尚不采用

官方 [auth broker / gateway 文档](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/docs/auth-broker-gateway.md) 明确说明普通 broker 客户端的快照能获得存储 API Key 和 OAuth access token，而且 broker 本身打开 OMP 的本地凭据 SQLite store。其 gateway 可把提供商 token 留在网关一侧，但需运营者管理独立 broker、安全传输与访问令牌；不是一个无需独立信任边界的安全 GUI 录入模式。另一个看似可行的自有 keyring + `!command` 读取器会将真实密钥输出到 stdout。OMP 执行工具的同用户进程也可能调用该读取器；不能把该方法声称为只有模型进程能取得密钥。Studio 仍未实现可验证 fail-closed 的图形化密钥采集。
