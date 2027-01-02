# OMP 原生交互与审批面板

普通 OMP 模式的主对话和独立对话共用无脚本的原生 GPUI 表单组件。依据 [OMP v19.9.2 RPC 文档](https://github.com/can1357/oh-my-pi/blob/v19.9.2/docs/rpc.md#extension-ui-sub-protocol)，连接建立后请求 set_ask_dialog；旧版本可返回失败并继续 select/editor。原始 ask 工具的 form 不依赖此协商。

- confirm/select（包括计划审批）仅提交用户明确点选的原生值，选项说明/推荐/checkbox 仅作展示，不增加许可或记住许可。
- input/editor 使用本窗口草稿，中文输入法组合时不提交；secret 请求只能取消。
- ask 按原始问题顺序生成明确选择或自定义回答，不自动选推荐项；form 使用原有静态安全子集及约束校验，不加载网页、脚本或外部资源。
- 请求到达 token 保证已取消、已回复、新连接和同 ID 新请求的旧按钮不可用。取消不带 timedOut，不接受运行时默认值；运行时自身有超时时提示。
- 独立严格凭据模式的工具权限不变。

## 验收与恢复

原本地模块提交 01df20fe83125e68bae11a9d02a94245defcf4c1（文档 6c304bfde3dfef0ef65ef31f01dff99cb896676c）曾实际编译，常规 252 passed/0 failed/31 ignored，五项针对性测试通过。原 GUI fixture 编译成功但 Xvfb socket 无法监听、GPUI 初始化前失败，不计入实际 UI 验收。Windows 用户设备未验证。云环境重置后本源码从已保留的变更和测试记录重建，非原提交逐字节身份，必须重新 fmt/check/clippy/test 并验收。独立原生 fixture 默认忽略，必须用显式新的隔离目录和 Linux 显示运行，只访问自有 Python stdio，不使用真实模型、凭据、第三方工具或网络。
