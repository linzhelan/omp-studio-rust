# 后台会话的本机系统通知（Windows）

设置 → 常规 → 后台会话系统通知。默认关闭；只有受支持的 Windows 主窗口才允许开启。开启后，普通 OMP 会话在后台完成、异常中断或等待用户输入/审批时，可以通过 Windows Shell 提交本机通知。应用内提醒在所有平台和所有开关状态下仍然保留。

通知仅含固定的中文状态文字和应用名称，不包含项目路径、会话标题、消息、工具请求、模型信息或密钥。不启动外部命令、不注册远程推送服务、不联网。不会自动打开会话、自动审批、重试或执行工具。正在查看该会话的主聊天/独立聊天窗口时不重复发送系统通知；应用失去前台焦点时，主聊天也可视为后台。只有新的真实状态和仍存在的应用内提醒可进入发送队列；不会回放开启前的提醒或已等待用户操作的旧请求。后续真正的新完成轮次可以刷新并提醒同一个会话。待审批事项消失前去重，其他状态按 8 秒间隔合并，优先提示待输入。关闭开关后停止队列；已交给 Windows 的通知可能仍保留。程序完全退出后没有后台服务，也不会接收后续通知。

实现使用 `Shell_NotifyIconW` 的临时通知区域图标及 `NIF_INFO`，GPUI 主窗口拥有的 HWND 由 Windows 进程 ID 验证，后台工作线程一次仅提交一项、清理图标；不会阻塞 GUI。Windows 返回接受只表示 Shell API 成功，不保证用户实际看到横幅。勿扰、专注、系统通知设置、非交互桌面等可能阻止横幅；失败时仍可查阅应用内提醒。Linux/macOS 暂时仅保留应用内通知，不假装已发送系统通知。

## 验证

- 本次模块原提交源码本地格式检查、四项独立策略/应用内通知单元测试、Windows GNU 独立实际后端及原始窗口句柄类型检查均通过；原提交完整 Linux GPUI 测试构建通过，三项策略及一项配置兼容性测试通过。云工作区重置后从记录重建，须重新核对合并版本。
- 实际策略回归涵盖前台/独立窗口判断、待审批去重、关闭/开启后不回放、已读/移除行与限频合并；配置回归验证历史 JSON 默认关闭和持久化。
- 依赖使用已有锁定的 raw-window-handle 0.6.2 和 windows-sys 0.61.2。本机针对 Windows GNU 目标交叉编译实际通知后端，验证 Win32 API 类型/常量。
- Windows 原生交互桌面验收可单独运行：
  ```powershell
  cargo test --locked native_windows_notification_api_accepts_neutral_banner_and_removes_icon -- --ignored --nocapture
  ```
  此验收通过真实 GPUI HWND 调用系统通知 API，检查 Windows 接受与图标删除结果；不证明实际横幅可见。当前 Windows 原生验收尚未执行，不能据此声称实际投递成功。需要在后续 Windows 整体验收执行。

官方资料：

- [Shell_NotifyIconW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw)
- [NOTIFYICONDATAW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ns-shellapi-notifyicondataw)
- [Notification area](https://learn.microsoft.com/en-us/windows/win32/shell/notification-area)
