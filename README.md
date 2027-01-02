# OMP Studio · Rust

用中文操作的原生桌面编程工作台。界面使用 Rust 和 GPUI，AI 由 [oh-my-pi](https://github.com/can1357/oh-my-pi) 独立运行。参考 [OMP Studio](https://github.com/the-snowpear/omp-studio/tree/2cd5449)，沿用上游 MIT 许可。这是持续开发的原生重写预览版。当前进度和验证状态见 [更新记录](CHANGELOG.md)、[功能完成表](docs/FEATURES.md) 与 [路线图](docs/ROADMAP.md)。

![原生 GPUI 工作台实机截图（Linux 测试桌面）](docs/workbench.png)

## Windows 预览下载与安全提示

OMP 19.9.2 的模型目录命令在缓存不存在时可能自动向提供商查询。首个预览（windows-preview-d5c23e10）的模型设置页使用该命令；建议先使用无真实密钥的测试配置，不配置真实账号或密钥。第二版 [windows-preview-5908d27c](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-5908d27c) 已修复：默认设置 inventory 纯本地、无 OMP 子进程、无自动模型/插件查询，主动模型目录查询需二次明确确认。请使用已经过验收的新版本取代首版，修复已保留。0.1.8 Windows/Linux 五项构建检查、hosted Windows 实际安装、原生窗口、正常关闭、卸载、旧版升级、独立官方 Runtime 安装诊断均成功。真正启动 OMP 会话仍可能触发其原生目录/凭据逻辑，勿将不可信项目、服务或凭据配置交给工具权限会话。

## Windows 快速开始

1. 第十二版 **0.1.10 Windows 预览已发布**：[MSI 安装版](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-617b0d47/OMP-Studio-Windows-x64.msi)、[ZIP 免安装版](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-617b0d47/OMP-Studio-Windows-x64.zip)、[SHA256SUMS](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-617b0d47/SHA256SUMS.txt)。实际 Windows 安装/卸载、0.1.9 → 0.1.10 升级保留数据、生产程序入口及完整发布文件校验均通过。无需自行安装 Rust、Node.js 或 Bun；安装前保存文件并结束旧任务。详情见 [Windows 发布列表](https://github.com/linzhelan/omp-studio-rust/releases)。
2. 下载便携 ZIP 后解压到一个文件夹，或运行发布的 MSI 安装程序，双击 **omp-studio.exe**。请将同目录的 omp.exe 保留在原处。压缩包内含 OMP 19.9.2，未包含模型账号、付费额度或 Git。
3. 点击「打开文件夹」，选择一个你信任的项目。浏览文件和使用终端无需 AI 账号。Git 功能需要安装 [Git](https://git-scm.com/downloads/win)。
4. 已配置 OMP 的用户可以从「新建对话」开始。首次使用时，点击「设置 → 模型与服务商 → 登录内置服务商 / 管理账号」。在 Runtime / 账号页主动读取官方服务商，选择具体提供商并确认后，Studio 交由独立控制台或系统终端处理官方登录，不捕获登录输入输出；平台不支持时可复制官方命令手动运行。完成后明确刷新官方账号清单，随后新建对话。官方存储仍可能回退明文。

缺少或需要更新独立 OMP 时，可在「设置 → Runtime」检查官方稳定发行、下载并校验、明确安装到新版本目录，再单独确认选用与诊断；旧路径和随 Studio 的 Runtime 保留，支持恢复上一设置。更新时可从「设置 → 关于与更新」主动检查官方发行、继续下载并校验，再确认打开文件所在目录；第五版起可自愿开启每日官方发行元数据检测，默认关闭，不自动下载安装；先正常退出 Studio / OMP 后手动安装或解压，不需要终端命令。详细见 [更新与安全安装交接](docs/UPDATING.md)。

启用工具的会话默认使用 OMP 原生「每次询问」审批；可显式选择遵循已有 OMP 权限设置。工具可能执行命令、修改项目并连接外部服务。只想聊天时，在「设置」中选「仅对话」再新建会话。 仅对话不等同于秘密隔离，主动调用原生 shell/MCP 等指令仍可能启动子进程；环境变量凭据可能被继承，只使用完全可信的配置。发送附件和提示会将内容交给所选模型。请勿附带密钥。

## 独立安全凭据配置（0.1.9 起可选实验模式）

Windows x64 的 0.1.9 新增可选的[独立安全密钥模式](docs/STRICT-QUICKSTART.md)，从程序内下载固定专用引擎、另行确认安装，使用专用系统凭据库与逐次批准的受限对话；不自动迁移普通 OMP 的配置，也不是操作系统级沙箱。实际 Windows 新用户完整流程已通过隔离合成验收，正式生产程序入口与安装升级验收已通过。见 [实机验收截图](docs/STRICT-GUI-V2-WINDOWS.md) 与 [0.1.10 实际生产程序安全设置入口](docs/screenshots/windows-0110-production-strict-settings.png)。

0.1.10 增强：独立专用配置可在图形界面浏览，并逐项核对路由后无需重新输入密钥打开会话。此功能已通过独立及合并后真实 Windows 原生测试、双平台五项 Cargo 验收，并随 0.1.10 预览提供。参见[真实测试与截图](docs/STRICT-PROFILE-CHOOSER-UI-WINDOWS.md)。

独立对话窗口的 `@` 文件与文件夹补全也已通过 Windows/Linux 原生窗口测试，0.1.10 无需切回主窗口完成引用。详见[使用与双平台验证](docs/POPOUT-REFERENCES.md)。

模型与服务商配置新增保存及删除审核，显示依赖情况，保护正在使用的会话和默认模型，并拒绝过时配置；真实 Windows/Linux 双平台验收已通过，详见[实际操作与验收](docs/PROVIDER-LIFECYCLE.md)。

## 下一版 0.1.11：精简输入区（待正式安装包验收）

按用户参考将主工作台和独立对话窗口统一为极简白色卡片，默认仅保留输入框、＋、真实权限、模型/思考强度和发送；次要功能移入菜单，附件、审批和实际队列仍按需显示。原生 Windows 与 Linux 完整验收通过，[六张真实 Windows 界面截图与操作说明](docs/COMPOSER-DESIGN.md)。

![新版实际主对话输入框](docs/screenshots/composer-after-windows/main-composer.png)

## 已实现的工作流程

- 从首页打开最近项目，查看近 7 天或 30 天的提问与 Token 用量。记录仅包括本应用创建的会话。
- 多个对话可同时运行，支持官方 OMP 完整原生分支与按真实历史消息节点分支（原历史保持、费用不重复计入）。纯文本历史问题可在独立修改/重答分支预填原问题，修改后由用户主动发送，不自动调用模型。Enter 发送，Shift+Enter 换行（Windows 中文输入法仍需实机验收）。右上角的箭头可打开独立窗口。支持流式回复、Markdown、工具结果、确认与单选请求、思考强度、模型选择、停止、排队和单次延时发送。退出后定时任务取消，内容留在历史记录中。
- 添加小型文本或图片附件，合计小于 680 KB，较大文件使用项目路径引用。图片消息支持有界后台缩略图和放大预览，不自动加载外部图片链接。会话每页最多挂载 40 条记录，支持搜索定位原文，复制 Markdown 记录。Agent 中心可查看和停止子任务。
- 浏览、搜索、编辑文件。左右工作台共用可按需展开与折叠的真实目录树；编辑前后检查外部改动，保存时保留旧版本。全项目文件及文本搜索采用有界扫描，编辑器限 2 MB。
- 编辑器选区可经本地预览确认后引用到当前已有会话的草稿，支持未保存选区与已保存代码区分。保留原草稿/附件，不会自动发送、保存文件或创建会话；见 [选区引用实机记录](docs/EDITOR-QUOTE.md)。
- 已安装 marketplace 插件支持项目/全局准确范围的启用、禁用及明确确认；不执行扩展或自动重启会话。未支持的来源仅显示，详情见 [插件实机记录](docs/PLUGIN-SCOPED-GUI-SMOKE.md)。
- 查看 Git 差异、暂存与撤出、提交、浏览日志和创建工作树。AI 提交说明先预览真实暂存差异，再明确确认发送至所选模型；不会自动提交或推送。建议直接打开仓库根目录。
- 多终端和对话分屏，支持系统 SSH 及 Windows WSL 终端。链接交给系统浏览器打开。

「设置 → 任务前代码快照」开启后，经安全确认的 Git 仓库或普通目录在 AI 任务前后记录有界文本清单（普通目录无需安装 Git，Git 仓库仍需要 Git；所有快照差异使用原生 Rust 计算），包含受支持的已跟踪和未忽略文件。可审查新增、修改、删除和行级差异，按文件或批量恢复已审核状态，先比较当前内容并创建备份；发现并行任务或用户改动冲突则拒绝自动恢复。快照排除敏感凭证、二进制和大于 2 MB 的文件；普通目录更保守地排除隐藏目录、忽略规则和链接，5000 文件、32 MB 文本限制，并设存储清理边界。外部编辑无法可靠判定来源，建议恢复前确认 Diff。

![原生 GPUI 对话页实机截图，官方 OMP 与本地测试模型](docs/chat.png)

![官方 OMP 原生写入权限确认（实际程序）](docs/approval.png)

![本轮新增文件的真实左右 Diff，恢复前已确认](docs/review.png)

![多标签编辑器的实际窗口](docs/editor-tabs.png)

![本地 MCP 连接测试实机结果](docs/mcp-test.png)

![模型连接测试实机结果](docs/model-test.png)

![实际发布检测窗口](docs/update.png)

![原生模型服务商设置](docs/models.png)

![终端真实命令输出](docs/terminal.png)

![原生设置中心和真实布局偏好](docs/settings-center.png)

![实际窄窗口设置](docs/settings-narrow.png)

![原生会话分支的实际确认](docs/native-fork.png)

![真实普通目录代码快照与左右差异](docs/plain-folder-review.png)

![实际更新取消后继续下载](docs/update-resume.png)

第五轮原生 GUI 验收：

- [原生消息节点历史分页、分支和父子会话验证](docs/PHASE5-ENTRY-FORK-GUI-SMOKE.md)
- [实际 MCP 会话能力和重连](docs/MCP.md)
- [Skills 范围保护和实际原生技能调用](docs/SKILLS-SMOKE.md)
- [自动更新检测的真实持久化和网络失败状态](docs/UPDATE-WATCH.md)

![选择较早的原生消息节点分页](docs/screenshots/phase5-entry-fork/07-older-page.png)

![MCP 当前会话实际工具与 prompt](docs/screenshots/phase5-mcp-inventory.png)

![实际 OMP 原生技能加载及聊天回复](docs/skills-smoke/gui-native-skill.png)

![版本检测重启后节流（网络失败测试）](docs/update-watch-restart-throttled.png)

第六轮实际界面与协议验收：

- [无 Git 的普通目录真实写入、审查及恢复](docs/PLAIN-NO-GIT.md)
- [原生问题修改 / 重答历史分支](docs/NATIVE-FORK.md)
- [附件原生协议及大图实际 GUI 验收](docs/ATTACHMENTS-GUI-SMOKE.md)
- [独立 Runtime 管理](docs/RUNTIME-INSTALL.md)
- [真实 Windows ConPTY 验证](docs/CONPTY.md)

![没有 Git 的普通目录真实代码修改审查](docs/screenshots/phase6-no-git/diff.png)

![真实原生修改分支独立预填草稿](docs/screenshots/phase6-message-edit-draft.png)

![大图片原始和候选压缩内容的真实界面](docs/screenshots/attachments/03-preview.png)

![固定官方 Runtime 已校验安装并显式选用](docs/runtime-pinned-selected.png)

第七轮实机验收：

- [后台审批和任务完成提醒](docs/BACKGROUND-NOTICES.md)
- [文件树右键菜单及未保存数据保护](docs/FILE-MENU-GUI-SMOKE.md)
- [结构化 Git 工作树真实 GUI 验收](docs/WORKTREES-GUI-SMOKE.md)
- [安全 Windows 安装交接](docs/WINDOWS-HANDOFF.md)
- [焦点性能实际测量](docs/FOCUS-PERFORMANCE.md)

![两会话后台任务完成的实际提醒](docs/screenshots/background-notices/completed.png)

![聊天文件侧栏的实际右键菜单](docs/file-menu-smoke/03-sidebar-menu.png)

![真实原生 Git 工作树确认操作](docs/screenshots/worktrees/14-clean-confirm.png)

![官方提供商登录的明确确认（合成账号测试）](docs/screenshots/phase7-login-provider-confirm.png)




[性能实测数据和截图](docs/PERFORMANCE.md)（合成历史，Linux 软件 Vulkan，不代表 Windows 的硬件性能）。

![原生工作台加载 100003 条合成历史及展开的实际目录树](docs/transcript-100k.png)

![原生搜索定位独立的第 3 条历史记录](docs/transcript-search.png)

![原生独立对话窗和安全图片占位](docs/transcript-popout.png)

![Git AI 提交说明的实际暂存差异预览](docs/git-ai-preview.png)

![实际 OMP 与本地测试模型生成的 Git 说明建议](docs/git-ai-suggested.png)

## 当前边界

本轮新增 OMP 原生模型服务商（环境变量凭证、原生 OAuth）、MCP/Skills 配置管理、三栏拖动布局与恢复、项目会话分组、Git 常用操作及快照回滚。图形化安全密钥库、指定原生消息节点分支、全部消息操作、真实多服务商和 Windows DPI/IME 实机验收仍未完成；原生完整会话分支已实现，更新支持取消、断点续传、完整校验与手动安装交接，不自动执行安装。使用官方 OMP JSON RPC，未移植 Studio 专用运行时补丁；不复制 Web、远程 IDE、浏览器、语音和复杂浮窗。详见功能表。

会话（含受限的内嵌图像）、编辑备份和最近连接信息以明文存储在系统本地数据目录下的 omp-studio-rust 中，具体路径见设置。OMP 自行管理其账号和会话。应用启动时使用 OS 文件锁防止多个进程同时写入同一份数据。可设置 OMP_STUDIO_HOME 指定独立数据目录。

## 开发与验证

使用当前稳定 Rust。Linux 需要 C/C++ 编译环境、pkg-config、OpenSSL、XCB、xkbcommon、Wayland 开发库、支持 Vulkan 的驱动和中文字体。Windows 使用 MSVC 工具链与 Windows SDK。

```sh
cargo fmt --check
cargo check --all-targets --locked
cargo clippy --all-targets --locked
cargo test --locked
cargo run --locked -- /path/to/project
cargo build --release --locked
```

Windows 在项目根目录运行 scripts/package.ps1 可组装便携目录。脚本校验指定版本 OMP 的 SHA-256。compat/xattr 将 GPUI 间接依赖的旧版文件属性写入函数转接到 xattr 1.x，以兼容新版 libc。上游 OMP 的许可见 LICENSE-OMP。

官方 OMP 隔离烟测（不会使用用户模型密钥）：

```sh
python3 scripts/rpc-smoke.py /path/to/omp
```

### 第七轮实际原生界面（0.1.5）

![工作台实际 Linux Release 界面](docs/phase7-release-home.png)

![模型设置与首屏账号管理入口](docs/phase7-release-models.png)

以上为真实构建的 GPUI 截图，非设计稿。0.1.5 Linux 与 Windows 五项门禁已通过（Linux 168、Windows 156 项常规测试），另有 Linux 8 项实际官方 Runtime 集成 smoke 和 Windows 官方 Runtime 独立安装诊断。实际原生 Windows 窗口 PerMonitorV2 awareness 已核验，真实 hosted 单一 96 DPI 下两种尺寸响应及 MSI 旧版升级/卸载均通过。Windows 用户设备的多物理 DPI/输入法及真实账号仍需实测。

### 第八轮 0.1.6 真实验收

- [原生会话崩溃恢复](docs/RUNTIME-RECOVERY.md)（官方 OMP 实测，无错误上下文自动重发）
- [模型设置目录与精确单模型管理](docs/MODEL-CATALOG.md)
- [原生插件目录实际截图](docs/PLUGIN-CATALOG-GUI-SMOKE.md)
- [真实修改审查定位与保护](docs/REVIEW-NAVIGATION.md)
- [真实原生输入与独立窗口测试](docs/COMPOSER-IME.md)

![实际 GPUI 主窗口草稿](docs/composer-main-linux.png)

![实际 GPUI 独立窗口草稿](docs/composer-popout-linux.png)

0.1.6 已通过完整 Windows/Linux 构建门禁及真实 MSI 安装、升级、卸载，并完成两份官方发行下载 SHA256 验证。真实账号和用户设备验收仍未完成；实验性严格凭据 Runtime 不随本版自动安装。

[Windows 0.1.5 发布版实测性能与复现脚本](docs/WINDOWS-PERFORMANCE.md)：4 vCPU hosted 单次实测首个可见窗口约 217 ms（并非完整渲染耗时），空闲工作集约 52 MiB；无 AI 模型运行，不能等同于用户设备或复杂任务性能。

### 0.1.6 Windows 发布版真实原生首页

![Windows 原生工作台实际 0.1.6](docs/windows-016-home.png)

[实际 Windows 性能复测](docs/WINDOWS-PERFORMANCE.md)：精确校验的正式下载版在独立 hosted VM 首个可见窗口 184 ms、约 52 MiB 空闲工作集（不含模型请求；不等于最终帧渲染或用户设备性能）。

### 第九轮 0.1.7 实际原生体验

- [首页首次使用提示与真实截图](docs/FIRST-RUN.md)
- [MCP 单服务诊断实际原生界面](docs/MCP-DIAGNOSTIC-GUI-SMOKE.md)
- [真实终端选区引用到当前 AI 草稿](docs/TERMINAL-QUOTE.md)

![实际新手提示](docs/screenshots/phase9-first-run-local-fresh.png)

![实际终端选区预览](docs/terminal-quote-smoke/07-preview.png)

![实际 MCP 项目作用域诊断](docs/screenshots/mcp-history/10-project-success.png)

以上真实 GPUI 测试不涉及商业模型账号、真实密钥或收费请求；上方 0.1.7 已实际发布并完成构建、安装、升级、下载校验。

![实际 0.1.7 Linux Release 原生首页](docs/phase9-release-home.png)
