# 凭据安全与 OMP 登录

本文记录以官方 OMP **v19.9.2** 为基准的安全边界。Studio 不实现自有密钥数据库，不通过设置表单读取 API Key，不把凭据写进模型配置、日志、命令行或常规 Studio 状态。

## 推荐操作

1. Windows 用户检查系统的 Windows 凭据管理器是否可用。其他平台检查对应钥匙串。
2. 打开「设置 → Runtime → 凭据安全」，查看本地加密偏好。此操作仅读取本地配置及相关环境变量是否覆盖，不启动 OMP、不会读取 API Key 或主密钥。
3. 如需开启 OMP 加密偏好，可在界面选择「开启加密偏好」并明确确认，仅保存官方 `auth.encrypt: true`；这不是实际加密的证明。
4. 从「设置 → 模型与服务商 → 登录内置服务商 / 管理账号」进入 Runtime / 账号；明确点读取登录服务商，再选对应服务商的「登录此服务商」或「添加 / 重新登录」。也可直接在 Runtime 页面选择提供商并开启官方登录。确认后只在独立系统终端中完成授权，不在 Studio 内置终端或会话中填写秘密。完成后主动刷新服务商及账号列表。账号选择、轮换、凭据写入及 OAuth 是 OMP 的职责。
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

## 第七轮独立原生登录入口与多账号

原生 v19.9.2 的 `get_login_providers` 返回登录提供商 ID、可用及 **是否存在认证来源**；后者可能是环境变量或其他来源，不能当作已存储 OAuth 账号或连接测试成功。`get_logout_accounts {providerId}` 为原生账号清单，每个凭据有独立整数 ID、存储提供商（可能与登录 alias 不同）、类型及账户标签。Studio 显示这些安全格式标识并在指定退出前重新核对实际存储来源、账号、类型和 ID；API Key 标签不显示原生原始值。登录同一账号可能替换该账号凭据，而不是必定添加另一个。

官方 [login.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/commands/login.ts) 支持 `omp login [provider]`。Studio 从用户明确查询的官方提供商清单选择可用的、精确的 provider ID，确认前后再次解析并校验 Runtime 绝对路径与项目身份，然后传固定参数，不构造可执行 shell 字符串。已有通用「选择提供商」入口也保留。独立进程从空临时工作目录启动而非当前项目；仍使用用户已配置的 OMP 全局配置、凭据代理、扩展及其自身安全机制。明确提示官方进程可能打开授权浏览器、访问提供商、解析配置中的凭据命令，且官方存储仍可能回退到明文。

- Windows 使用系统 `CreateProcessW` + `CREATE_NEW_CONSOLE`，独立可见 Console，绝对 exe 作为 applicationName、精确参数为独立进程命令行、`bInheritHandles=FALSE` 且不传入标准输入输出句柄。Studio 不连接该 Console 的 stdin/stdout/stderr，不读取或显示其中的登录 URL、设备验证码、OAuth 重定向、凭据或输出。原因不仅是 RPC secret input 不支持：官方 [oauth-terminal.ts](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/cli/oauth-terminal.ts) 也可能通过普通 readline 提示回显输入，因此不再以 Studio 内置 PTY 启动官方登录。
- Linux 仅尝试系统已安装且绝对路径的已知 GNOME Terminal / Konsole / xterm，参数单独传递，无 shell、无 stdout 捕获；启动器结束不代表账号登录完成。若未安装这些终端，或 macOS/其他平台暂未验证自动外部终端打开方式，可明确复制不含密钥的官方登录命令并在个人系统终端手动粘贴，不能粘贴到 Studio 对话。未实现 GUI 输入密钥或 OAuth 回调。
- 登录窗口进程退出（包括退出码 0）不是已登录、加密成功或远端撤销的证明。Studio 不自动刷新、重试、授权或终止原生登录窗口。取消等待并不取消外部认证；请在独立窗口中按 Ctrl+C/取消授权/关闭，在设置中确认窗口结束，然后主动刷新提供商及实际存储账号。退出失败、超时或手动复制命令同样要求核对。已有 Studio 会话可能需要重新连接。

**验证：** 校验官方 v19.9.2 二进制并在隔离、外部代理关闭的 profile 执行帮助命令：`login --help` 确认 positional provider，`auth --help` 只有 export/import/key，没有安全 secret 模式或可证明的 auth-status 查询。Linux 独立 Rust harness 四项 synthetic 测试通过（确认绑定路径/项目、argv 安全、已知终端 scope/退出观测、停止等待不伪装取消）；Windows GNU Rust 目标 `cargo check --all-targets` 通过真实 Win32 实现及测试代码。在完整 Windows CI 中新增普通测试，构建不涉及 OMP 或外部网络的小型 Console fixture，要求其 stdin/stdout/stderr 均通过 GetConsoleMode、记录精确 argv/cwd 并以 7 退出，验证独立窗口不继承 Studio 输出。此处不声称真实 Windows 窗口测试已通过，待 CI；不做真实 OAuth、不读取任何真实凭据或系统 vault。下文记录了 Linux GPUI 点击回归；真实 Windows Console 测试仍以 CI 为准。

### 第七轮实际桌面账号验证（Linux，纯本地 synthetic runtime）

真实集成 debug 构建 SHA-256 `70c47a711189ed7f5cee4806a53ee4f4e8c4cfbeb2f2b4cc50ece29447b43659`，独立 Xvfb 1280×900、临时 HOME/profile/项目、一个路径含空格的假 OMP，外部 HTTP 代理关闭。所有服务商和凭据标识均为合成数据，不访问任何生产授权服务；本机未安装已支持的独立 Linux 系统终端，验收的是明确的手动复制 fallback。

1. Settings → Models → 点击「登录内置服务商 / 管理账号」真实进入 Runtime / 账号，未自动运行账号 RPC。主动点击读取服务商后，合成目录分别正确呈现可登录、存在认证来源、不可用；不可用项没有登录按钮。
2. 点击指定的 synthetic Codex row「登录此服务商」，确认卡显示准确的 `openai-codex`，独立窗口、运行时联网及 OMP 可能明文回退的具体警告。不支持系统终端时只有「复制官方登录命令」而不是悄悄打开 Studio 内置终端。点击复制后没有启动任何 login 进程、没有 PTY、没有自动刷新账号；必须由用户确认外部窗口结束。测试把非秘密合成命令粘贴到不会执行命令的本地模型搜索框仅用于查看首尾，核验路径空格正确引用且末尾为 `login 'openai-codex'`；随后清除，未执行该命令。
3. 确认结束后仍无自动 RPC。主动重新读取提供商，点击 Codex 查看指定账号；界面真实显示两个合成凭据：OAuth #41（`example@invalid.test`）和 API Key #42（原始假 API-key 标签已遮蔽），均来自原生 `native-alias` 储存服务商。合成 runtime 日志仅版本检测、两次用户主动 `get_login_providers`、一次 `get_logout_accounts {providerId:openai-codex}`，且各 RPC cwd 均在隔离临时目录；**零 login、logout、prompt、生产 OAuth 请求**。

真实界面曝光一个小易用性改进：旧模型页登录入口位于自定义表单中部，需滚动；后续独立小修改将同一入口前置到模型目录首屏。截图对应本次实际验收构建，不声称新布局已经重新拍摄。

![从模型设置进入账号管理](screenshots/phase7-login-model-entry.png)

![指定提供商和独立系统终端确认](screenshots/phase7-login-provider-confirm.png)

![手动复制后等待用户明确完成或关闭](screenshots/phase7-login-copy-await.png)

![复制命令的实际安全本地文本检查，未执行](screenshots/phase7-login-copy-verify.png)

![账户标识、存储来源及 API Key 标签遮蔽](screenshots/phase7-login-account-rows.png)

### Windows 独立原生 Console 实际验证

[Windows 托管 CI 53222754056](https://github.com/linzhelan/omp-studio-rust/actions/runs/53222754056) 源提交 `a11049117e196ee84b6a442ffc34a47d10532dfa`，job `164817105664` 实际通过 `windows_real_separate_console_has_no_inherited_output_and_exact_args`（1 passed、0 failed、1.08 秒，含测试日志工件）。小型合成程序核对三个 Console 标准句柄、独立 argv/cwd 及退出值；不运行官方登录、不访问生产 OAuth 或真实凭据。验证原生进程边界，不证明官方凭据存储安全。

最终 0.1.5 Linux release 原生点击验收已实际截图：[模型配置首屏的账号入口](phase7-release-models.png)。使用隔离空配置，无联网登录、无真实凭据。

## 独立 Phase11 严格 Runtime：真实打包与 Windows Rust 适配器验收

此处记录独立的实验性分支和制品，不是官方 OMP 发行，也不意味着当前 Studio 自动安装、替换或接受真实 GUI 密钥。

- [实验性严格 Runtime 独立非最新预览](https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase11)：[实际 Windows/Linux 打包验收](https://github.com/linzhelan/omp-studio-rust/actions/runs/53229361748)，两平台通过隔离系统凭据库、明确指定 OpenAI-completions 模型、真实流式响应、受限逐次批准文件读写/拒绝、历史恢复、凭据失效停止；六次预期测试模型 POST，零其他代理尝试或目录发现请求。
- [实际 Windows Rust adapter E2E](https://github.com/linzhelan/omp-studio-rust/actions/runs/53230014323/job/164840638540)：真实打包 PE，Windows 托管一次性系统凭据库，真实加密导入、精确 profile/session/readiness、流式模型与文件读写逐次审批、拒绝及凭据失效拒绝下一请求，1/1 通过（139.20 秒）；三项普通 gate/route 测试通过。合成密钥未明文落盘或进入工具环境。
- 已对公开发行文件及所有证据实际完整下载并独立验证 SHA256。Windows PE 394653184 bytes，`d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42`；Linux ELF 394193424 bytes，`7dfe7b2926f53361c09a27634784dd732dcd1afc2b62f10951a64dec6b8a4f27`；发行 SHA256SUMS 651 bytes，`58a71ecacbe1ab0a2999c8391574a189609415f0a997f53ab1b64f89a79518ba`。发行附有确切源码补丁、配方、许可证/第三方 notices 与 CI 溯源记录。**这些是未签名的实验性字节，不是安全沙箱或操作系统隔离证明。**
- 安全模式只允许已明确配置的 OpenAI-completions 端点，限制真实文件读写及逐次授权，Shell/MCP/扩展不受该模式支持，不能冒充完整 OMP 工具面。当前严格 profile 要求可验证的现有 OS vault key；新用户专属 vault 建立、独立 GUI 配置和实际受限对话工作流仍在验收中。普通官方 Runtime 不会被静默替换、旧配置/数据库不会自动迁移。不要把实验性 exe 覆盖现有 stock OMP 或对真实账号随意尝试。

- [Linux Rust adapter + 已发布 ELF 实际验收](STRICT-LINUX-BUNDLED-ADAPTER-E2E.md)：[hosted CI 53232206614](https://github.com/linzhelan/omp-studio-rust/actions/runs/53232206614/job/164847667853)，1 项实际 Native（65.91 秒）及 8 项常规/合成测试通过。首次权限安全拒绝后仅修复 Unix 子进程私有 umask，未放宽验证；此 Linux 验收不开放生产 pin 或 GUI。

在受保护图形化工作流实际通过发布门禁前，应用不开放正式密钥录入。真实商业账户和用户设备尚未测试。

### 后续硬化边界（第十版发布时）

已发 Phase11 独立实验仅限隔离合成 fixture；**不建议作为独立生产 Runtime 或用于真实 API Key**。静态审查发现上游支持模型级 API / base URL / transport 覆盖，原严格 profile 的 provider 级 route 检查未完整覆盖这些组合，部分非 OpenAI 原生 transport 可能绕过全局 fetch 校验。普通 Studio 图形入口从未启用，未证明现有用户发生泄漏，也不宣称已确认利用。新的专属 vault v2 实际 Windows/Linux native 与 Windows adapter 已在隔离测试通过，尚未发布；正在重新验证加固后的唯一路由、禁止替代 transport、拒绝异常配置与真实图形流程。不要手工覆盖 stock 二进制或迁移现有凭据。严格模式后续受限编程的 [设计与验收门禁](STRICT-CODING-CAPABILITIES.md) 是待实现事项。


### 普通模式加密偏好确认的版本绑定

从设置页读取后的确认只适用于当时的完整配置版本、项目与配置目录、本地或外部凭据服务存在状态；其后即使只是增加注释、改变无关字段、同路径创建或删除文件，都会要求刷新并重新审核。后台写入前再次核对精确文件内容和环境覆盖，再使用原有有界原子保存。版本指纹仅内存使用，不显示、不保存、不迁移、读取或证明凭据数据库内容；外部服务只比较存在/未知状态，不连接或解析其 URL。此项防止过期审核，不改变 OMP 的明文回退边界。
