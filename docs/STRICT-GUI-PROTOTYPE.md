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
- 当前源文件格式检查通过。完整编译、单元与原生 Xvfb 点击验收将另行记录；不要把源代码原型或 Phase11 adapter 单独通过的宿主测试当作 GUI 生产启用证明。
