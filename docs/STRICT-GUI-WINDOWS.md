# 实际已发布 Windows 严格 GUI 实验验收

## 第一轮 hosted 真实界面（未完成安装）

[实际 Windows hosted run 53233278528](https://github.com/linzhelan/omp-studio-rust/actions/runs/53233278528)，源 `ee8e702cf82e42dbdf1d921036d6d1731e9573fa`，编译及 3 条严格 GUI 测试、1 条安装门控测试均通过。通过已审核的非最新实验发行来源检查、精确下载并核验 394653184 字节 Windows PE SHA-256 `d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42`，真实 Windows GPUI 窗口使用 hosted 空白合成系统凭据槽；所有生产 GUI 门槛保持关闭。

- 实际窗口显示准确实验发行、文件、字节、摘要、源提交与未签名限制：[真实 Windows 安装首屏](screenshots/strict-win-install-before.png)。
- 原生 Win32 鼠标点击实际「检查已安装的专用运行时」，后台报告缺失：[真实缺失状态](screenshots/strict-win-install-missing.png)。
- 原生鼠标点击「选择已下载的 EXE」，真实 Windows 系统 Open 对话框出现，确认按钮的文字来自 Studio 的实际文件选择提示。[实际系统文件选择器](screenshots/strict-win-native-picker-first-attempt.png)。第一轮自动化 SendKeys 未将目标路径送入文件名编辑栏，等候安装确认状态超时；截图明确显示文件名仍空。此次**未发起独立文件复制或实际密钥录入**，不能把它称作 Windows GUI 全流程验收，也不能仅因自动化失败声称产品复制/密钥逻辑失败。
- 后续开发分支的测试脚本改为核验实际 owned 文件选择器、操作其真实 filename Edit/确认按钮，读回所选非秘密本地路径；使用实际 Win32 键盘事件输入合成密钥。此改动不改变产品安装/凭据 gate、原生 adapter 或用户普通 Runtime。
- 原有 Linux 真正合成 GPUI 完整遮罩与拒绝测试见 [原型记录](STRICT-GUI-PROTOTYPE.md)，实际已发布 Windows PE 的 adapter 安装与安全文件会话测试见 [独立 reviewed install E2E #53231601540](https://github.com/linzhelan/omp-studio-rust/actions/runs/53231601540)。三者须分别说明，生产 GUI 仍未启用。
