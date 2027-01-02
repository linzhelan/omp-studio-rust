# OMP Studio Rust 开发路线图

目标：Windows 优先、跨平台的 Rust + GPUI 原生 AI 编程工作台。以稳定、可用、低资源占用为先，保留现有代码及 MIT / OMP 许可证。所有功能状态以 [FEATURES.md](FEATURES.md) 和可复现测试为准；没有验证过的功能不标记为完成。

## 基线与取舍

- Rust 基线：`3d411c5`；原版参考：the-snowpear/omp-studio `2cd5449`。
- 当前应用已有官方 OMP JSONL RPC（`--mode rpc`）、GPUI/gpui-component、多个会话、流式展示、独立对话窗口、基础文件/Git/终端、历史和快照。原版的 `--mode studio-host` 是打补丁的独立协议，不能直接把其命令用于官方 RPC。优先用 OMP 公开能力，明确降级与不支持；不搬运整套 Electron 架构。
- 用户授权以 OMP 真正提供的审批为准；禁止自行自动同意、重放或绕过权限。没有可信协议证据的请求只能显示信息或在明确用户操作下取消，不伪造成功。
- 资源及账号数据保持本地，密钥不进入普通 Studio JSON、日志、截图、仓库或对话记录。使用 OMP 本身支持的登录/凭证机制。
- 代码恢复先比较已审核的当前内容、备份，再改动；并行任务或用户手动编辑时不声称能够准确归因 AI 修改。工作区以用户选择的项目为边界。
- 原版源码调研：`omp-patch/README.md`、`packages/studio-host`、`packages/studio-protocol`、`packages/client`、`packages/runtime-installer`。原版签名 Runtime 及 Host 握手与当前官方 RPC 区分开。保留既有原版及 OMP 许可证。

## 里程碑

### A. 审计与可重复构建
- [x] 确定两个仓库、基线版本和架构边界。
- [x] 审计各模块并建立功能表（基线状态不是验收通过）。
- [x] 建立完整的 Windows 构建门禁、便携包及可追溯产物（第二版 CI 全过，发布 SHA256 清单已核对）。
- [x] 建立自动化测试/本地烟测、确认工具链和依赖可复现，整理缺陷（官方 OMP 19.9.2 + 隔离本地模型）。

### B. P0 可靠 AI 编程
- [ ] OMP：自动发现/手动路径/诊断；验证官方 RPC 版本与结构，进程生命周期、异步消息、恢复、准确终态和请求 ID；安装更新必须校验可信版本摘要。
- [ ] 对话：Markdown、流式渲染、工具卡、审批与输入表单（只处理官方支持的形式）、错误和用量、停止/队列/历史/导出/引用、会话独立草稿、适当折叠与滚动性能。
- [ ] 输入：多行、快捷键与 IME、附件/图片/本地文件引用安全边界、检索、模型与思考设置、发送状态。
- [ ] 模型：图形化模型选择及兼容 OMP 原生配置、服务商/连接测试/登录/凭证安全。不能虚构不存在的 RPC。
- [ ] 项目/会话：统一层级侧栏、搜索收藏归档、独立状态和恢复、未读/审批提示、并行和独立窗口。
- [ ] 审查：每轮可追踪快照、真实新增/删除/修改及 Diff，审核后单文件/批量恢复、验证并备份、并行变更保护。

### C. P1 开发工具
- [ ] 文件树/搜索/预览/基础编辑、按需加载、路径及文件边界、未保存保护、Git 标识与发送到对话。
- [ ] Git：状态、差异、分支、暂存/取消、提交、日志/工作树、显式拉取/推送/获取、安全撤销。
- [ ] 终端：多标签、动态尺寸、ANSI/滚动/键盘/剪贴板/Unicode、重启、输出送到对话；保留 SSH/WSL 启动入口。
- [ ] Agent Hub：层级、活动/错误、详情和控制；仅使用 Runtime 支持的停止、暂停/恢复等操作。
- [ ] MCP/Skills：以真实 OMP 配置和能力为准，安全编辑、安装、日志/状态、启用/禁用、项目前/全局配置。
- [ ] 快照：按轮次、保存限制、清理、恢复前备份；不破坏已有用户改动。

### D. P2 统一设计及交付
- [ ] 主题浅色、主色 #2563EB、主面板白色、侧栏 #F6F8FB、统一 8px 圆角、线性图标和交互状态。
- [ ] 三栏工作台、底部终端、左右栏折叠/宽度拖动/布局保存；保留独立窗口。
- [ ] 首页真实项目/会话/运行/用量；分类设置、快捷键与持久化。
  - [x] 独立新手提示三步真实状态、精确设置导航、持久关闭与重新开启；纯状态测试通过，整合 GUI 验收待完成（[说明](FIRST-RUN.md)）。
- [ ] 异步 IO 和 Git、状态刷新、长对话/文件列表性能、退出清理、崩溃与多实例保护（SQLite 仅按实际需要）。
- [ ] Windows 版本信息、程序图标、便携包、安装引导、自动构建和下载链接；真实更新检查、完整性校验；Windows 优先。
- [ ] 实机烟测、自动化测试、真实截图和中文 README；无凭证时使用可控制的测试 Runtime 验证协议，不冒充真实付费模型验证。

## 门禁与测试凭证

```sh
cargo fmt --check
cargo check --all-targets
cargo clippy --all-targets
cargo test --locked
cargo build --release --locked
```

记录 OS / target、提交 SHA、测试命令及结果，区分构建通过、模拟/自动化测试通过、实机端到端通过。真实测试包括首次启动、打开项目、模型配置、真实/模拟 AI 消息和流式输出、读写/审查/恢复代码、多会话、Agent、MCP/Skills、终端、Git 提交、重启、多窗口及 Windows DPI。没有可用 Windows 桌面或模型账号时明确记录，不能以截图或构建结果代替实际操作。

每个重要模块独立提交，集成时持续更新此清单及功能表，所有已验证成果推送至本仓库；暂不复制 Web 工作台、浏览器/电脑操作、复杂浮窗、语音、完整远程 IDE 或原版迁移等非核心功能。

## 第一轮集成结果及后续顺序

已完成第一批模块实现并通过 Linux all-targets 编译检查：官方 RPC 加固、快照审查/恢复、原生三栏布局、文件/Git/PTY、OMP 原生配置中心、聊天表单及队列。真实官方 Runtime 的独立测试模型烟测通过；详见 FEATURES.md。Windows 构建发现 GPUI 包含自己的 DPI manifest，与应用资源冲突；已移除重复 manifest，待 CI 复验。

接下来：
1. 完成代码门禁、确认打包、发布可下载的 Windows **预览版**，补新版本实机截图。
2. 实机逐页和 Windows DPI/IME/ConPTY、安装卸载/重启回归。对无账号条件的流程使用隔离测试模型，明确隔离限制。
3. 完善 P0 缺口（真正安全的 GUI 密钥/多账号、模型探测、上下文和消息操作、长对话、审批表单/图片和附件体验）。
4. 完善 P1 缺口（多标签编辑、Git 操作、Agent 详情、MCP 真实连接日志、Skills/插件更新，快照审查细节）。
5. 继续压力测试、自动更新、安全数据保护及 UI 精修。不把集成预览当作最终验收。

### 第二轮交付与继续开发

第二版 Windows 已发布（[构建](https://github.com/linzhelan/omp-studio-rust/actions/runs/53202225579)、[下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-5908d27c)）。五项门禁和发布校验通过；默认设置离线读取修复已验证。实际 Windows 桌面安装、不同 DPI/IME 尚无验证环境。下一轮优先：真实消息图片、长聊天有界展示、原生指令/Agent 引用、展开式文件树、可审查的 Git AI 提交说明、设置安全边界；Windows 安装/卸载与 Linux 自动门禁继续完善。所有模块须通过新增测试和主分支集成验收，不伪造未支持的原生会话或凭据能力。

### 第三轮集成验收

0.1.1 已集成原生有界聊天（100003 条历史实际分页、搜索与原文定位）、图片独立预览、实际文件目录展开、原生输入补全、带明确确认的 Git AI 说明、本地加密偏好与 Skill 备份恢复。Linux 全目标/Clippy/102 项常规测试及两项实际官方 OMP 本地烟测通过，第三轮自动发布门禁继续进行。下一轮按原生协议严格补齐会话分支及 Agent Hub 子任务真实交互，完善安全和模型/权限/终端/文件操作细节，实际 Windows DPI/IME 仍需合适设备。不要将合成历史或 localhost fixture 当作生产服务商验证。

第三版 0.1.1 实际交付：[下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-282bbb9b)、[Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53207016838)；Windows hosted runner 确认实际安装、原生窗口启动和正常关闭、安装卸载、五项构建检查已成功。Linux 本地 release 58 MiB 已构建，新增 [Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53207016762) 全五项门禁亦成功。Windows 用户真机 DPI/IME 和旧版升级仍待验证。下一轮实质开发继续，不将预览版称作全部功能最终完成。

### 第四轮预览 0.1.2

完整原生会话分支、实际子 Agent 输出与父工具归属、13 分类设置和断点续传、普通目录安全快照、测量驱动的长消息/空闲优化均已合入独立集成分支；123 项常规测试通过，真实官方 OMP + localhost 的原生分支、Agent Hub、只对话、Git AI 烟测通过，实际普通非 Git 项目原生审批、写入、审查、备份恢复已验证。包含 ordinary-folder v2 的最终 Linux 本地五项门禁全部通过，并重新通过四项官方 OMP localhost 烟测；第四轮 hosted Windows/Linux 自动 release 门禁即将运行。尚需按实际 native entry 分支、安全 GUI 密钥存储、MCP 精确会话工具可观察性及后续 Windows 用户设备 DPI/IME 检验；不伪造 RPC 不支持的行为。

第四版 0.1.2 已公开发布（[下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-b5d3f0dc)），[Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53211477236) / [Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53211477262) 全部门禁通过；实际 Windows 原生窗口/安装卸载与官方发布摘要核验通过。第五轮将继续实际指定原生消息节点分支、MCP 当前会话状态与可靠控制、Skills 端到端、安全密钥和更新检测；仍不扩大至用户明确不开发的功能。


### 第五轮候选 0.1.3

原生节点历史分支、真实 MCP 能力查询/整会话正常重开、Skills 范围与元数据安全、自动版本检测已实际合并；继续通过完整门禁、实际 GUI 和 Windows MSI 升级验收后再发布。严格密钥导入仅独立实验，不替换官方 bundled Runtime。下一轮应以真实系统凭据管理器验证、GUI 密钥安全与模型连接（不写普通配置、不绕过安全确认）、Windows DPI/输入法、剩余高级消息操作和文件/终端体验为重点，不把未实测功能标成完全完成。

第五轮全部 Linux 本地构建门禁和六项隔离 native OMP adapter 烟测已通过；实际原生节点 fork、Skills、MCP、更新检测和 Linux 原生窗口关闭记录见功能表。开始 Windows release CI（含真实旧 MSI 升级验收）。第六轮独立开发正在推进严格凭据库、按原生节点重发/编辑分支、大图有界压缩与实际 Windows ConPTY。

第五版 0.1.3 已发布：[下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-6291bbc1)、[Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53215026915)、[Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53215026986)。旧版 0.1.2 MSI 实际升级保留配置、卸载及原生窗口成功，hosted 单一 96 DPI 窄屏实测成功，其余尺寸及用户真实 DPI/IME 未验。第六轮独立开发继续。

- [x] 第六轮：纯文本问题的原生独立分支修改 / 重答（fork 后仅在已验证子会话回到问题之前，预填独立草稿，不自动发送），普通重发明确区分追加；官方 OMP + localhost fixture 和节点验证单测通过。
- [x] 第六轮：Linux 真实 GPUI 历史消息入口、原生选择确认、独立草稿、显式发送、原历史及用量保留的点击回归。
- [ ] 第六轮：Windows 实机；图片/复杂 prelude 的安全原生草稿恢复。

第六轮新增真实 Windows ConPTY（中文输入输出、颜色、选区、尺寸及重启）验收、无 Git 普通目录快照实际 GUI、原生问题修改分支与大图附件实际 GUI/localhost 模型验证；独立版本 Runtime 已通过实际 Linux 官方二进制安装诊断，Windows 真实 fixture 门禁已加入；安全凭据仍处于实验，必须解决完整运行生命周期以后才开放 GUI 真密钥。

第六版 0.1.4 已发布：[下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-7707c991)、[Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53220946565)、[Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53220946512)。真实 Windows 旧版升级保留配置、2 种 compact 尺寸、独立官方 Runtime 安装诊断、全部五项门禁及两份完整下载文件校验已通过。第七轮继续安全官方登录交接、文件/工作树操作和后台提醒，不启用未通过完整凭据安全生命周期验收的方案。

- [x] 第七轮：官方登录按提供商 ID 明确确认，独立系统终端避免 Studio PTY 秘密回显，精确 Runtime 绑定、多账号状态与存储 alias、手动刷新；Linux synthetic 测试和 Windows FFI cross-target check 通过。
- [x] 第七轮：真实 [Windows 独立 Console synthetic test](https://github.com/linzhelan/omp-studio-rust/actions/runs/53222754056) CI 及 Linux GPUI 点击回归通过（没有生产登录）。
- [ ] 官方无明文回退凭据接口/安全 GUI 密钥提示、真实账号 OAuth、Windows 用户设备 DPI/IME 仍需继续验证。

- [x] 第七轮：真实 Git 工作树创建、打开、安全移除、保留分支及拒绝风险状态；文件右键菜单、附件/引用不自动发送和未保存保护；双会话后台审批/完成提醒；实际 Linux GPUI 本地验证。
- [x] 第七轮：Windows 原生文件定位、更新退出交接的合成 fixture 已通过，不自动执行安装包。
- [x] 第七轮：最终 0.1.5 Linux 五项门禁通过，168 项常规测试及 8 项实际官方 Runtime 集成 smoke；真实原生 Release 工作台/设置/模型页点击、截图、正常关闭通过。
- [x] 第七轮：0.1.5 Windows 五项门禁、真实 MSI 升级和 Runtime 验证；官方发行已发布，实际文件下载摘要见 FEATURES.md。

第七版 0.1.5 已正式发布：[下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-8a63c1bf)、[Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53223952291)、[Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53223952199)。第八轮继续真实原生会话文件绑定/安全重连、模型目录和管理、插件清单、输入组件/多窗口及修改审查精确定位；严格凭据工具模式仍为独立实验。

- [x] 第八轮：官方原生模型目录参数和价目详情、明确本地配置来源及目录部分失败；逐手动模型安全编辑/删除和默认/活动模型保护。实际官方 OMP localhost discovery 与精确模型连接测试通过。
- [x] 第八轮：Linux 实际 GPUI 模型目录/详情、精确连接测试、单模型删除、默认与已连接会话删除保护。
- [ ] Windows 真实商业提供商的模型可用性、能力及费用须按用户授权环境验证。

- [x] 第八轮：真实官方 OMP 原生 journal 身份、断线/进程崩溃恢复、缺失拒绝、无自动重放；实际原生历史分支回归。
- [x] 第八轮：真实 Linux GPUI 插件目录、显式确认/取消、作用域/覆盖与状态刷新，保留官方管理入口，不宣称 live load。
- [x] 第八轮：实际 Windows 合成原生按键 / Studio 独立窗口生命周期、实际 Linux GPUI，同 UUID 唯一窗口、草稿保持、组合状态不发送；物理 IME 仍待用户设备。
- [x] 第八轮：真实 Linux GPUI 修改审查精确当前新侧行定位、自动可见，外部变动/草稿/新忽略规则拒绝，不写盘。
- [x] 第八版 0.1.6 最终 Linux release 与 Windows 安装、升级和下载验证通过。
- [ ] 严格安全凭据发行二进制、受限工具范围与独立 profile 的 GUI 集成仍待完成.

- [x] Windows 0.1.5 已发布实际二进制的 [hosted 空闲与首个可见窗口基线](WINDOWS-PERFORMANCE.md)；启动完整渲染、复杂模型和用户设备仍待独立评估。

第八版 0.1.6 已正式发布：[下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-4a79a2c9)；[Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53227833345)、[Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53227833529) 完整门禁和真实安装升级通过。第九轮继续首启提示、MCP 精确诊断、终端选区引用与安全凭据体系。

- [x] 第九轮：真实新手提示、持久关闭/恢复、直接设置和本地项目入口，未测试模型准确提示。
- [x] 第九轮：逐服务配置身份与有界 MCP 诊断历史，实际原生本地工具/失败/取消与变更失效。
- [x] 第九轮：真实终端所选输出本地预览、确认只追加草稿，切屏身份保护、无自动发送。
- [x] 第九版 0.1.7 完整最终 Windows/Linux 构建、真实安装升级和完整下载发布验收。
- [ ] 独立严格凭据已在真实 Windows/Linux 打包运行时及 Windows Rust adapter 验证指定模型与受控工具，安全 GUI 仍需实际验证。

- [x] 第九版最终源 191 项常规测试、13 项真实独立 Runtime/合成 fixture 通过；完整发行验收仍待 Windows/Linux 构建。

第九版 0.1.7 已正式发布：[下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-f7ac88eb)、[Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53230178125)、[Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53230178168)。下一轮继续安全 GUI、文件选区引用、插件安全管理和真实快捷键验收。


- [x] 第十轮：真实 GPUI [代码选区引用](EDITOR-QUOTE.md)，当前真实选择、保存/未保存标签、确认后只追加当前草稿、无自动发送/保存/建会话，实际项目/会话切换与附件回归。
- [x] 第十轮：真实 GPUI [准确作用域 marketplace 插件](PLUGIN-SCOPED-GUI-SMOKE.md) 启停、取消与陈旧预览拒绝；未支持来源不得执行，另一作用域始终不变。
- [x] 第十轮：真实 Windows 原生快捷键、ConPTY 焦点、分栏拖动与窗口尺寸验收；物理 DPI 和真实中文 IME 未覆盖。
- [x] 第十轮：独立严格凭据 Windows/Linux 实际打包及宿主 E2E，通过加密、有限工具审批与凭据失效。
- [x] 第十轮：最终 Linux 本地五项门禁 195 常规 + 14 项实际 fixture，实际 release 窗口及正常退出。
- [x] 第十轮：0.1.8 主 Windows/Linux CI、安装、上一版升级、完整发布文件摘要。
- [ ] 新用户专属安全凭据初始化与受限 GUI 真实生命周期；未完成正式安全凭据交付。

第十版 0.1.8 已发布：[下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-a2922aa5)、[Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53233611320)、[Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53233611331)。下一轮以真正安全图形密钥和受限会话为优先，继续 [严格编程能力设计](STRICT-CODING-CAPABILITIES.md)，其拟议新工具未实现。


### 第十一轮 0.1.9

- [x] 独立固定原生 Phase14 Windows/Linux 实际打包测试、狭窄 OpenAI-compatible 专用路由、不自动重试、专用 OS vault、版本及原生工件公开独立核验。
- [x] Windows 实际独立运行时下载取消、另行安装、受保护目录及身份核验；真实 GUI 新用户创建、遮蔽输入、专用 ID、明确会话启动、流式读写审批、拒绝与失效阻断。
- [x] 仅对已审核 Windows x64 非测试生产配置采用明确安全模式门禁；实际 GUI fixture 仍隔离。
- [x] 第十一轮完整 Windows/Linux 主构建、生产二进制入口无自动动作验证、真实 MSI 从第十版升级、发行文件完整摘要核验。
- [x] 独立配置选择器图形开发与隔离 Windows 原生测试（在第十二轮完成整合发行）。
- [ ] 精确文件搜索/编辑、恢复、完整模型管理与真实用户设备验收（仍不扩展 Shell/MCP 作为所谓 OS 沙箱）。

第十一版 0.1.9 已发布：[下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-f2dc085e)、[实际 Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53264991190)、[Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53264991253)。后续优先专用配置选择器、严格模式精确文件操作/恢复，不扩展不具备真实凭据隔离的 shell。

### 第十二轮 0.1.10（已发布）

- [x] 专用配置选择器：明确点击、受保护公开清单、路由审核、无需重新填写密钥重开。通过 [Windows 原生测试](https://github.com/linzhelan/omp-studio-rust/actions/runs/53266359750)，[真实截图与证据](STRICT-PROFILE-CHOOSER-UI-WINDOWS.md)。
- [x] 专用配置选择器合并后 [Windows/Linux 五项 Cargo 验收](https://github.com/linzhelan/omp-studio-rust/actions/runs/53267387625) 及 [Windows 原生流程复验](https://github.com/linzhelan/omp-studio-rust/actions/runs/53267387662) 全部通过；0.1.10 预览已发布。
- [x] 独立严格文件路径候选：Windows/Linux 真实候选测试通过；仍未发布、未启用或替换已审核的 Phase 14 运行时。
- [ ] 精确单处文件编辑、新的明确工具审批、集成与发行验收；后续安全快照恢复。

- [x] 独立对话窗口项目文件/文件夹 `@` 补全、异步搜索及过期结果防护，[Windows/Linux 原生测试通过](POPOUT-REFERENCES.md)，[已通过合并双平台验收](https://github.com/linzhelan/omp-studio-rust/actions/runs/53269445280)。

- [x] 服务商图形编辑/删除明确审核、全配置版本保护和依赖/并发保护，[双平台完整与实际入口验收](PROVIDER-LIFECYCLE.md)。
- [x] 0.1.10 实际安装/卸载、从0.1.9升级和最终发布文件完整流式校验。[正式下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-617b0d47) · [Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53270412404) · [Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53270412399)。

### 第十三轮 0.1.11（已发布）

- [x] 安全单文件重新应用实现与双平台原生实测（[完整证据](SNAPSHOT-REAPPLY.md)）。
- [x] MCP 服务配置审核实现与双平台五项门禁及真实原生操作（[完整证据](MCP-REVIEW.md)）。
- [x] Skills 明确启用审核、完整安全目录核对及不覆盖移动、[双平台真实验证](SKILL-ACTIVATION.md)。
- [x] 明确本地 Markdown 对话导出、精确会话版本、无覆盖保护，[双平台实际验证](SESSION-MARKDOWN-EXPORT.md)。
- [x] 根据用户参考重新设计极简主/独立对话输入框，[双平台真实窗口验收](COMPOSER-DESIGN.md) 已完成。
- [x] 0.1.11 正式主分支完整 Windows/Linux、安装包、0.1.10 实际升级、发布文件完整流式校验。[正式下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-d47743c8) · [Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53277670471) · [Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53277670495)。
- [ ] 下一轮：独立严格 v3 精确编辑可复现运行时及独立生产选项审核；未通过前不改变当前生产 v2。

### 0.1.12 Windows 预览（已发布）

- [x] [最终完整门禁与发行](FINAL-RELEASE-GATE.md)：本地五项、同一精确 SHA 的 Windows/Linux 五项及原生验收、实际 MSI 安装卸载、0.1.11→0.1.12 升级与实际公开文件完整摘要均通过。
- [x] 复杂原生主/独立窗口审批、宽目录分页、可信外部 IDE、快照存储核对、可选系统通知、严格 v3 精确编辑及只读审查已纳入发布；Windows Shell API、严格编辑和入口、Linux 原生复杂表单与14项官方运行时验证均通过。Windows 实际外部 IDE GUI 待真实设备补验。
- [ ] 物理多 DPI、真实用户中文 IME、完整 macOS 运行及商业模型账号待实际设备/账号条件验收；严格模式认证逆操作暂无原生协议支持，不能绕过权限。此发行不声称实现或通过未获支持/未实测的全部扩展能力。

[正式下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-bea1974b) · [Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53299106397) · [Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53299106277)。

### 0.1.13 Windows 预览（已发布）

- [x] 依据真实原生协议，修复 Agent Hub 生命周期/旧回应绑定；MCP 诊断旧配置复活；普通凭据偏好陈旧审核；严格已验证编辑片段只读核对；普通大文件及二进制只读观察，保留原权限保护。
- [x] 完整集成及真实双平台验收、实际 Windows 可信编辑器隔离后端、从精确已发布 0.1.12 MSI 升级、发行工件独立完整校验。[完整证据](RELEASE-013-VERIFICATION.md) · [下载](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-0927200e)。
- [ ] 原生未提供的单独 Agent 暂停/复活/重试、MCP 单服务实时进程状态和严格认证逆操作仍不伪造；实际用户环境 IME/物理多 DPI/macOS、真实商业账号未实测，保持如实边界。
