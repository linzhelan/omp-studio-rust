# Windows ConPTY 真机烟测

## 发现与修复

本项目锁定的 `portable-pty 0.9.0` 在 Windows 的 `native_pty_system()` 使用实际 `ConPtySystem`。依赖的 `src/win/psuedocon.rs` 在 CreatePseudoConsole 调用中启用 cursor inheritance；Microsoft [CreatePseudoConsole](https://learn.microsoft.com/en-us/windows/console/createpseudoconsole) 文档说明此标志需要宿主异步回复光标查询，[创建伪控制台说明](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session) 也指出未回复便关闭可能死锁。上游在 [portable-pty 0.9.0 Windows issue #6783](https://github.com/wez/wezterm/issues/6783) 有对应的 CSI 6 n 现象。之前 Studio 只解析子进程输出而没有应答。

此分支在 Windows 先建立独立管道读/写线程、再启动实际子进程。初始屏幕为空，8 KiB 有界启动解析器只在第一次可见终端输出之前识别确切、完整的 CSI 6 n，忽略 OSC/DCS 等控制字符串和其他 CSI；通过单独的一次性控制通道优先应答固定起始坐标 CSI 1;1 R，不把任意输出转成输入，也不等待 GPUI poll。它并非完整终端设备查询实现。Unix 的实际 PTY 服务保留。此处理针对上述光标查询；不声称解决重负载输出下所有 Windows conhost 关闭/死锁问题。

## 真实 Windows ConPTY 测试

`workspace::tests::native_pty_windows_conpty_resize_unicode_colors_selection_and_restart` 仅 Windows 编译与执行，使用系统的 Windows PowerShell 5.1，即实际 console-subsystem 子进程。通过已有 `Terminal::omp` 明确本地 exe/参数启动和重启的路径运行合成 PowerShell（不是在运行 OMP），无需改变正常本地终端的用户 profile 策略。[PowerShell.exe 参数官方说明](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_powershell_exe?view=powershell-5.1)：`-NoProfile -NoLogo -NonInteractive -EncodedCommand`，内联 fixture 为 UTF-16LE 编码。测试只使用临时目录和固定脚本，不运行用户 shell profile、实际 OMP、SSH、WSL 或网络模型。

- 等待真实 PowerShell 通过伪控制台连接输出 READY，验证 resize 后的 **子进程实际 Console.WindowHeight/WindowWidth = 12×70**，而非仅断言 vt100 屏幕/portable-pty 缓存状态。[ResizePseudoConsole 官方文档](https://learn.microsoft.com/en-us/windows/console/resizepseudoconsole)。
- 用 Studio 终端输入通道发中文，子进程实际精确比较 Unicode 行；子脚本设 UTF-8 编码和 Win32 VT output 模式，输出 SGR31 红色中文。应用通过真实 ConPTY 输出解析获得 CJK 屏幕单元与红色 span（ConPTY 允许重新编码色值），再检查宽字符选择/复制；[Console VT sequences](https://learn.microsoft.com/en-us/windows/console/console-virtual-terminal-sequences)。
- 真实子进程退出码成功；用应用的 `Terminal::restart()` 重启同一受控命令、保留尺寸，重复验证。所有等待均设置截止时间。
- 有界 startup probe 与写通道优先顺序的 3 个纯 Rust 单元测试已在 Linux 独立测试执行：3 passed，0 failed。真实 Windows ConPTY 尚需下面的 hosted gate；不将 Linux 纯测试算作 Windows 验证。

独立 `phase6-windows-conpty` 分支的 `.github/workflows/windows-conpty.yml` 只触发该分支 push，runs-on windows-latest，contents read 权限、不发布、不运行打包/升级及真实模型，保留测试日志并在测试没有实际执行 1 项时失败。正式 Windows 主工作流现有默认 `cargo test --locked` 也会覆盖新增测试（合并后）。
