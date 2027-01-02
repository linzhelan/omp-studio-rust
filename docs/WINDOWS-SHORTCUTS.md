# Windows 快捷键与缩放布局实测

在 Windows 2025 GitHub hosted 原生运行器上，使用源码 `850305f8bcd21c2f043428869e4cbd2c269f40a1` 的正式 Studio 入口及全新隔离配置运行测试（空白合成项目、不连接模型、不发起 Agent 请求）。独立 [GitHub Actions #53230885934](https://github.com/linzhelan/omp-studio-rust/actions/runs/53230885934) 成功。格式检查、全部目标编译、正式 Studio 原生测试 1 项通过、0 失败、8.54 秒。

| 测试 | 实际结果 |
| --- | --- |
| Ctrl+N | 真正创建新的合成会话，保存会话数量 |
| Ctrl+K | 打开会话历史 |
| Ctrl+P | 打开文件名搜索 |
| Ctrl+Shift+F | 切换到全局内容搜索 |
| Ctrl+B、Ctrl+Shift+B | 折叠/展开左侧栏，隐藏/显示右侧栏 |
| Ctrl+J | 创建真实 ConPTY 终端与底部面板，焦点进入终端；返回工作台焦点后隐藏面板 |
| Ctrl+S | 真实编辑器的修改持久写入测试项目内的文件 |
| Ctrl+F、Esc | 实际编辑器内查找栏显示和关闭 |
| Ctrl+, | 打开设置 |
| 终端原始网格焦点 | Ctrl+B/J/N 不触发工作台折叠、新会话等；不抢占终端控制键 |
| 主输入框和终端输入法框 | 合成 marked UTF-16 中文/emoji 文本存在时，验证所列全局快捷键未离开页面、创建会话、折叠面板或更改 marked 内容 |

测试另外使用只属于测试进程的实际 Win32 HWND（查找窗口后验证 PID），投递 `WM_MOUSEMOVE`、`WM_LBUTTONDOWN`、按住鼠标移动、`WM_LBUTTONUP`，将真实左侧分隔条由默认 228 逻辑像素调整至 **288**；正式应用的 viewport 依次调用 native resize 1180→900→1180，缩窄后自动隐藏右侧且保留中间区域，扩大后正确恢复右侧，未覆盖已保存的用户宽度。最后在 Studio 中保存并从真实磁盘 Store 再读取，检查折叠状态、右侧偏好、终端可见偏好、首选左栏宽度和两个会话均持久化。

## 复现

专用工作流：`.github/workflows/windows-shortcut-probe.yml`；测试位于 `src/composer_native_tests.rs`，仅 Windows 编译、默认忽略。Windows hosted 独立测试目录环境：

```powershell
$root = Join-Path $env:RUNNER_TEMP ("omp-studio-shortcuts-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $root | Out-Null
$env:OMP_STUDIO_SHORTCUT_TEST_ROOT = $root
$env:OMP_STUDIO_HOME = Join-Path $root studio
$env:PI_CODING_AGENT_DIR = Join-Path $root agent
$env:OMP_CODING_AGENT_DIR = $env:PI_CODING_AGENT_DIR
cargo test --locked native_studio_shortcuts_layout_probe -- --ignored --nocapture
```

原始日志：

```text
Actual Studio Ctrl+N/K/P/B/Shift+B/J/S/F/Shift+F/, Esc; terminal raw focus and marked input; native resize + divider drag; persisted layout passed. Preferred left width=288
test composer_native_tests::native_studio_shortcuts_layout_probe ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 192 filtered out; finished in 8.54s
```

边界：本次未自动化 Ctrl+O 的 Windows 系统目录选择器；不宣称实际物理键盘、真实中文 IME 候选窗、不同监视器 DPI、右侧或底部手动拖动、卸载后重装或不同用户设备已验收。持久 Store 读取并不等于完整第二进程重启验证。之前的输入法/独立会话窗口测试记录见 [COMPOSER-IME.md](COMPOSER-IME.md)。本次没有改生产快捷键、布局实现或终端代码：所测路径原实现已经正常。
