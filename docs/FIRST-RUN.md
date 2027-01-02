# 首页首次使用提示

面向首次打开 Studio、尚无历史会话的用户，首页增加可选「开始使用 · 三步准备」原生提示；不创建会话、不自动安装 Runtime、不自动联系模型服务、不自动登录或填入凭据。

- **运行引擎**：沿用启动时已有的本地版本检测结果，区分检测中、找不到、已通过本地检测；该成功状态不表示模型服务可用。按钮直接进入 Runtime / 账号。Windows 完整安装包已含固定 OMP；其他平台或已有安装可选择本机路径。
- **打开项目**：只表示当前实际存在的本地项目目录，按钮调用原来的系统选择文件夹流程。
- **配置 AI 模型**：未选择工作台默认模型（OMP 可能已有自身默认值）、已选择但当前无成功实测、测试未成功或本次曾实际返回成功。只读现有内存中精确匹配模型键、项目与 Runtime 的用户确认测试结果；目录查询（即便成功）不使模型勾选成功，不读取密钥或额外启动子进程。当前配置变化后应重新验证。实际模型测试必须按原流程单独确认，可能计费。
- 首页原「配置模型」按钮修复为直接导航「模型与服务商」；新手卡的三个入口使用已有真实页面/系统对话框，不增加重复功能。
- 点击「不再提示」持久化个人工作台偏好，不修改 OMP 配置。仍无历史会话时可在设置 → 常规重新开启。历史会话（含归档/删除记录）均视为已有使用经验，避免升级后向已有用户强制弹出提示。旧 JSON 缺少字段时从默认值迁移。
- 读取模型测试结果时新增项目切换保护；异步测试结果不能归属到已经切换的项目。

## 验证

独立 Rust 1.101.0 执行 `rustc --edition 2024 --test src/onboarding.rs`，3 个语义测试通过（新手提示显示/隐藏、运行时重新检测状态、选择模型不等于连接成功）；全部修改的 Rust 源文件 `rustfmt --check` 通过。完整 Studio 的旧 JSON/dismissal 回读测试也已在实际 hosted 与本地集成通过。以下记录与纯逻辑测试分开的真实桌面验收。


## 实际 Linux 原生 GPUI 验收

应用为 0.1.6 与本功能合入的独立 Linux debug 集成（本地集成 commit `553efde4278b9e1860d483dd8d0f1881a1319265`，二进制 SHA-256 `ada8d88dc4f4d9e6ac20bdfdc8be1e576a0e057fc4e1c839577d1cad114d5262`；该集成完整测试 183 passed / 14 ignored / 0 failed）。真实官方 OMP v19.9.2 Linux x64，固定 394013200 bytes，SHA-256 `736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f`。1440×1000 Linux Xvfb，软件 Vulkan，独立空白 Studio/OMP 配置和真实本地临时目录，仅有一个合成服务商与手动模型；全部外部 HTTP 代理指向关闭的 loopback 端口，无真实账号、API Key、模型请求或商业计费。

逐步真实点击结果：

1. 首次 Home 无项目、无会话、无工作台默认模型，运行引擎本地版本检测已通过，另外两项未标记完成。点击「运行引擎设置」直接打开真实 Runtime / 账号页面；返回 Home 点击「配置与测试」直达模型与服务商页面，出现本地定义 `my-fixture/manual-only`、未连接验证。未自动查询目录或发起模型测试。
2. 在原生 Models 页面选择「设为默认」，实际持久化模型键为 `my-fixture/manual-only`；返回 Home 显示「已选择 · 当前无实测结果」与目录可见/已选择不代表连接成功，第三项不是绿勾。
3. 点击「不再提示」后持久化 `onboarding_dismissed=true`，Home 卡片消失；通过真实 WM_DELETE_WINDOW 正常退出（exit 0）并重新启动，卡片仍隐藏。设置 → 常规的「首页新手提示」实际显示关闭，切换为已开启后持久化 `false`；回 Home 卡片重新显示，原模型选择保留。
4. 点击指南的「选择项目」原生按钮。隔离 Linux 环境未提供系统文件选择器，因此工作台实际显示原有路径回退表单，而非声称已选中目录。填写合成项目绝对路径并点击打开，实际持久化新项目；回 Home 项目项显示「已选文件夹」及绿勾，模型仍是未实测状态。以真实窗口 920×685 复查，三步提示和按钮可见（Linux 软件 Vulkan，仅验证此尺寸，不代表 Windows 高 DPI）。
5. 创建第一条空对话（不发送提示），实际使用已选默认模型，保存记录的消息列表为空；回 Home 三步提示不再显示。再正常退出重启，保留项目、默认模型与空会话，提示仍不出现，最终正常关闭 exit 0。全流程合成 HTTP 服务 GET=0、POST=0；models.yml 字节完全不变，确认未隐式查询/发送模型请求。

在独立 hosted Ubuntu 开发分支 CI 的两次运行（[53228433491](https://github.com/linzhelan/omp-studio-rust/actions/runs/53228433491)、[53228903413](https://github.com/linzhelan/omp-studio-rust/actions/runs/53228903413)）均实际通过 fmt、4 条新手引导测试（含旧 JSON 迁移/关闭偏好序列化回读）、debug 编译及固定 OMP 下载校验。实际 hosted GUI 第一轮成功打开 Runtime 页面但 OCR 未识别蓝底白色按钮，第二轮修正后通过 Runtime/Models 导航及已选择未实测的状态，但自动化即时鼠标点击未观察到持久关闭，流程未完成。因此不称 hosted GUI 全流程通过；本地真实原生交互的关闭/重启/重新开启全过程有另行观察、持久化与截图验证。临时 hosted 工作流仅开发分支，未合并为主发布门禁。

### 真正的原生截图

- [首次使用三步提示](screenshots/phase9-first-run-local-fresh.png)
- [实际 Runtime 导航（hosted 原生）](screenshots/phase9-first-run-runtime.png)
- [实际模型配置与服务商](screenshots/phase9-first-run-model-settings.png)
- [已选默认模型、明确当前无实测结果](screenshots/phase9-first-run-selected-not-tested.png)
- [关闭提示、正常重启后仍隐藏](screenshots/phase9-first-run-dismissed-restart.png)
- [常规设置中重新开启](screenshots/phase9-first-run-reenable.png)
- [系统文件选择器缺失时的原生回退](screenshots/phase9-first-run-folder-fallback.png)
- [实际项目已打开，模型仍未实测](screenshots/phase9-first-run-project.png)
- [920×685 实际原生窗口](screenshots/phase9-first-run-compact.png)
- [首个空对话，默认模型真实选择](screenshots/phase9-first-run-first-chat.png)
- [已有会话后重启不再显示指导](screenshots/phase9-first-run-existing-restart.png)

此次刻意不批准连接测试、登录或商业模型请求，因此没有用该 GUI 流程宣称模型测试成功徽标的端到端触发；真实连接测试另见 [模型目录与测试](MODEL-CATALOG.md)。也未验证 Windows 实机高 DPI 或真实账号。
