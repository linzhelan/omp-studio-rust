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

## 严格录入原型（未启用）

实验源代码见 [OMP v19.9.2 strict import](../experiments/omp-v19.9.2-vault-safety/README.md)。Studio 现在保留一个**独立、不可从生产设置进入**的 Rust 录入原型；正式界面仍然不采集 API Key。该原型并不声称密钥在所有后续 OMP 操作中都会保持加密。

- 生产固定二进制 SHA-256 清单留空、后续生命周期审核开关关闭，仅允许未来经审核批准的 Windows x64 二进制；不能使用运行时自报的版本、下载的摘要、用户配置或环境开关作为信任根。即使版本相同也不接受普通 OMP。启用需明确修改这两个源码门槛并审核实际入口。
- 在通过固定摘要校验后，独立临时 profile 先检查精确的版本输出，以及实验命令的畸形输入和合成字面密钥无 vault 拒绝标记；测试 profile 强制禁止实际 OS vault。缺少任何标记都不允许进入录入。Windows 保持二进制只读共享锁、防止普通替换，并要求子进程成功加入 kill-on-close Job Object 后才写 stdin。
- 原型的秘密控件使用独占、固定长度、可清零的内存缓冲，仅支持可打印 ASCII。无普通 InputState、撤销、复制、粘贴、输入法、显示明文或持久化。在明确确认目标 profile、服务商及可能替换一个现有 API Key 后，才分配录入缓冲；关闭或清除未提交录入会清零。提交一次后关闭窗口不能撤销已经发生的数据库写入。
- 仅从 stdin 发送严格 v1 JSON：一个 provider 和一个字面 API Key。不会把真实秘密放入命令行、环境变量、Studio 配置、会话或日志，不读取现有凭据。导入子进程使用环境白名单和中性临时工作目录，不执行项目工具，保留实际 OS 用户身份并显式传递选定的 OMP profile 路径；存在认证环境覆盖则拒绝，不因清理环境绕过禁用加密或 broker。捕获输出限长并在内存中清零，只认固定标记，不显示任何原始 stderr/stdout。异常或超时视为结果不明，不自动重试、回退、导出或迁移凭据。
- 这些限制是原型设计，不是内存攻击、同用户调试器、系统输入记录器、未受控进程或 OMP 后续凭据使用的安全沙箱。真实 Windows GUI 输入、进程约束、真实 OS vault 成败、已有凭据替换、长期无降级、打包签名与固定身份均需完成发布验证。没有经过这些门槛的现有正式运行时仍不启用 GUI 录入。

开发测试使用合成密钥和本机假可执行文件，覆盖精确 stdin JSON、固定摘要/协议标记检查、拒绝普通运行时、错误回显/超时/溢出、未启用生产入口和缓冲清零。可通过 Cargo 单元测试筛选 secure_import。不会在测试中运行真实 OMP 或访问用户凭据库。
