# 独立严格凭据配置 GUI 原型（未启用）

此分支以 0.1.7 的现有 GPUI 设置页面为基础，将独立 Phase11 严格运行时 adapter 的真实 typed permits 接入一个独立桌面窗口。生产入口同时要求 `APPROVED_WINDOWS_X64` 中经审核的发行指纹 / 凭据生命周期及新的 `GUI_RELEASE_APPROVED`；当前两者均关闭。即使其它安装或用户配置存在相同版本的普通 OMP，也不执行普通导入、不迁移已有数据库、不启动密钥窗口。正式 Runtime → 凭据安全只显示准确的未启用说明；无未验证二进制路径或下载入口，不要求用户自行安装 Rust/Node/Bun。

## 真实原型流程

1. 明确当前本地项目，单独选择创建或打开已有 64 位专用配置 ID。只允许用户审核的自定义 provider/model、OpenAI Chat Completions HTTPS（或字面 loopback HTTP）地址、上下文/最大输出上限。非秘密临时字段无普通工作台持久化，URL 不得携带用户信息、密钥、查询参数或片段；审核显示 adapter 归一化后的准确 endpoint。无自动模型发现、OAuth、MCP 或默认联网行为。
2. 明确确认审核的模型/地址/项目后，后台调用已固定的专用 runtime adapter。新配置先 `Manager::plan_fresh`，显示完整目标和新专用 ID，再明确 `confirm_bootstrap` 创建独立加密配置；既有配置必须 `Manager::open_existing` 精确核对同一 ID、项目、原路线，不作默认迁移。普通 Studio Store、Agent、项目和模型设置完全不改动。
3. `Profile::review_import` 通过严格状态标记、固定二进制、独立 profile、OS vault 与封存存储核验后才进入下一次明确的密钥录入确认。失败或未批准时绝不渲染遮罩控件。确认后使用唯一 `ImportEntry`；输入由专用 focus 和 native KeyDown 处理，不使用 InputState、IME、剪贴板、复制粘贴、撤销历史、显示明文或普通 Studio 日志。仅接受单个可打印 ASCII 字节，Esc 清空，Backspace 删除；未提交时取消/窗口销毁释放并清零缓冲。
4. 明确提交一次后将独占缓冲移动至后台 worker，adapter 在任何秘密写入 stdin 前重复核验严格状态、路由与身份。只显示过滤后的固定成功/失败类别，不显示原始 child 输出、不把凭据带入命令行、环境、模型 YAML 或 Studio JSON。无法确认的写入不能盲目重试，关闭窗口不撤销已经发生的写入。已建立配置 ID 在可恢复页面中显示；成功后释放 profile lease，重新打开必须再审核相同配置；不会自动选择普通或严格模型，也不声称连接测试通过。
5. 此 adapter 当前可验证的模式 **只有** 项目内 read/write、逐次审批。无 shell、MCP、Skills、扩展、OAuth；未将 native capability list 中尚未被 host 实际实现的 readonly 模式冒充为可选。独立配置原型尚未接通普通 Studio 会话，未实现严格专用对话界面或发布安装管理。没有声称所有同用户进程、OS 输入记录器、调试器、RAM 或网络级隔离。

## 合成测试与待验收

- GUI release gate、64 位 ID、精确 route / model 参数校验、原生密钥事件过滤测试；adapter 阶段必须使唯一 permit/key buffer 可安全移至后台线程（不是为 Windows job handle / StrictSession 写不安全 Send）。
- `#[cfg(all(test,unix))]` helper 复用 Phase11 已有的本地 Python 合成 runtime 及固定哈希，仅测试二进制可用；无访问真实 OS vault 或模型 API。GUI test fixture 固定 route 和合成密钥，每次只允许匹配该合成密钥的字节，不接受任意真实 key。实际 profile、bootstrap、无秘密 status、严格 import、失败类别及 stdin-only 行为均走 adapter 的真实路径。关闭 GUI 测试窗口后核验准确合成 marker、普通 route 文件/manifest/DB 无合成 key，且不保存任何普通 Studio 设置。独立 test helper 不能向生产 pin 提供数据。
- 完整 Linux GPUI `cargo fmt --check`、`cargo check --all-targets --locked --offline` 已通过；以下另行记录真实原生窗口测试，不把原型或 adapter 单独的宿主测试当作生产启用证明。


## 实际 Linux 原生窗口合成验收

源代码 `241ed88cc2c7a520e18cc65c6c93772e5665e221`，独立 Cargo target 复制依赖缓存（不是共享 release target）。实际 Rust 1.101、Linux GPUI/X11、软件 Vulkan、900×840 原生窗口。测试二进制 SHA-256 `eebb095aeacde0c24e4bf766209f8d7ff5702ae66143b4a0c5bce77214ecb349`。Phase11 adapter 在正式产品路径的固定发布 pin 尚未批准，GUI_RELEASE_APPROVED 也为 false；下列窗口只通过编译期 `cfg(test,unix)` 合成公开入口打开，实际调用完全相同的 adapter Manager / BootstrapReview / ImportReview / ImportEntry 类型。

- `cargo test --locked --offline strict_gui -- --nocapture`：2 passed、1 ignored、0 failed（原生窗口为需显式运行的忽略测试）。
- 实际运行该忽略测试 `settings::strict_gui::tests::native_strict_gui_fixture`，通过 X11 真正的鼠标和键盘事件，正常 WM_DELETE_WINDOW 退出并由测试断言最终结果：1 passed、0 failed，221.22 秒。没有使用真实 OS vault、普通 OMP profile、商业模型或真实凭据。

完整已观察的原生交互：

1. 预置非秘密模拟 route，选择创建新专用配置；审核显示精确 endpoint、模型、项目、上下文、输出与限制。明确确认后 adapter 实际对指定合成可执行文件做固定 SHA 核验并只规划新 64 位 ID，尚无密钥字段和数据库写入。逐步截图：[新配置](screenshots/strict-gui-route.png)、[精确审核](screenshots/strict-gui-route-review.png)、[固定合成运行时规划](screenshots/strict-gui-pinned-plan.png)。
2. 点击确认创建，实际 adapter 调用合成 bootstrap 后执行严格无秘密 status，正确出现「合成严格状态标记通过 · 非真实 OS vault」和另一次单独确认；此时仍无 Key 控件。确认后才出现实际 GPUI 遮罩控件：[状态审核](screenshots/strict-gui-status-review.png)、[空遮罩](screenshots/strict-gui-empty-mask.png)。
3. 在遮罩字段原生输入一个非 fixture 字节，确认未进入缓冲；按 Ctrl+V、Ctrl+Z，字段仍空；键入合成固定密钥前缀，屏幕只有圆点。Ctrl+C、Ctrl+Z 后遮罩未改变；按 Esc 实际恢复为空，Backspace 删除一个字符。此阶段未读取剪贴板内容作额外实证（控件没有读写剪贴板方法，快捷键被过滤）。[遮罩截图](screenshots/strict-gui-mask.png)、[清空后](screenshots/strict-gui-cleared.png)。
4. 取消部分录入，页面提示未提交缓冲被清除；直接检查**仅合成 fixture** 的纯文本 agent.db 标记，仍仅为专用 ID，未发生 import。返回配置自动填入同一 ID 并选择「打开已有专用配置」，仍必须明确重新审核项目/模型/endpoint，adapter 再次通过身份与无秘密 status，本次遮罩为空。[取消](screenshots/strict-gui-cancelled.png)、[重新审核原 ID](screenshots/strict-gui-explicit-reopen.png)。
5. 只键入预定的合成 key，明确提交一次，实际 adapter 的合成子进程核对精确 stdin JSON、argv/env 无合成秘密、专用 provider 与严格参数后返回固定成功标记；UI 明确「合成导入成功（未访问真实 OS vault 或商业模型）」，不是连接测试。关闭前测试验证了 marker 的导入结果；正常关闭后 helper 断言只有一个成功导入 marker，非秘密 models/config YAML、manifest、合成 DB 均无合成秘密，GUI test log 也未出现合成 key。[实际合成成功](screenshots/strict-gui-synthetic-import.png)。
6. 成功后另行使用已知合成 runtime 的 vault-loss 场景（仅更改 disposable fixture 标记，非真实系统 vault）。显式重新审核相同 ID，实际 adapter 返回拒绝状态，界面以固定错误「严格能力或已存在的 OS vault 未核验；未发送密钥或提示」显示，不出现遮罩控件或自动回退，既有成功导入 marker 不变。[缺少严格 vault 拒绝](screenshots/strict-gui-vault-denied.png)。

这证明 GUI 状态流与掩码录入实际连接到严格 adapter 的合成协议路径，而不意味着真实 Windows GUI 密钥输入、正式 OS 凭据库生命周期、安装签名、正常模型请求或生产专用会话已验收。Windows 真实 bundled adapter 另见独立 Phase11 hosted run 53230014323；实验 runtime 是固定摘要的未签名实验发行，不能称为签名生产发行。正式界面依然不采集真实 API Key，普通 Studio Agent 无严格专用配置或凭据访问入口。安装/启用需确认精确实验发布资产、正式架构审核及另行运行证明。
