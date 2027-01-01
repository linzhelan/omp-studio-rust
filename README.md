# OMP Studio · Rust

用中文操作的原生桌面编程工作台。界面使用 Rust 和 GPUI，AI 由 [oh-my-pi](https://github.com/can1357/oh-my-pi) 独立运行。参考 [OMP Studio](https://github.com/the-snowpear/omp-studio/tree/2cd5449)，沿用上游 MIT 许可。这是独立重写的早期版本。

![Rust 版工作台实机截图](docs/workbench.png)

## Windows 快速开始

1. 在 [Windows 构建](https://github.com/linzhelan/omp-studio-rust/actions/workflows/windows.yml) 中打开最近一次成功的任务，登录 GitHub 后，在页面底部下载 **OMP-Studio-Windows-x64**。
2. 解压到一个文件夹，双击 **omp-studio.exe**。请将同目录的 omp.exe 保留在原处。压缩包内含 OMP 19.9.2，未包含模型账号、付费额度或 Git。
3. 点击「打开文件夹」，选择一个你信任的项目。浏览文件和使用终端无需 AI 账号。Git 功能需要安装 [Git](https://git-scm.com/downloads/win)。
4. 已配置 OMP 的用户可以从「新建对话」开始。首次使用时，点击「设置 → 登录账号」。在终端右上角点击向上箭头查看服务商列表，输入对应序号，按回车并按提示授权。之后回到工作台新建对话。

启用工具的会话可以按 OMP 的配置执行命令、修改项目并连接外部服务。只想聊天时，在「设置」中选「仅对话」再新建会话。发送附件和提示会将内容交给所选模型。请勿附带密钥。

## 已实现的工作流程

- 从首页打开最近项目，查看近 7 天或 30 天的提问与 Token 用量。记录仅包括本应用创建的会话。
- 多个对话可同时运行。右上角的箭头可打开独立窗口。支持流式回复、Markdown、工具结果、确认与单选请求、思考强度、模型选择、停止、排队和单次延时发送。退出后定时任务取消，内容留在历史记录中。
- 添加小型文本或图片附件，合计小于 680 KB。搜索、归档会话，复制 Markdown 记录。Agent 中心可查看和停止子任务。
- 浏览、搜索、编辑文件。编辑前后检查外部改动，保存时保留旧版本。默认最多列出 500 个文件，内容搜索扫描前 500 个文件中小于 1 MB 的文本，编辑器限 2 MB。
- 查看 Git 差异、暂存与撤出、提交、浏览日志和创建工作树。建议直接打开仓库根目录。
- 多终端和对话分屏，支持系统 SSH 及 Windows WSL 终端。链接交给系统浏览器打开。

「设置 → 任务前代码快照」默认关闭。开启后，在 Git 项目中每次发送消息前会把已跟踪的文本保存在本机。点击消息旁的「代码快照」检查与当前代码不同的文件，选择历史内容载入编辑器，检查后再保存。已删除文件可复制历史内容。快照不含未跟踪文件、二进制文件和大于 2 MB 的文件，单次最多 5000 个文件或 32 MB。快照和备份不会自动清理。

![对话页实机截图，使用本地测试模型](docs/chat.png)

## 当前边界

尚未覆盖原版的自由拖拽停靠与布局恢复、按轮次回滚整个项目、远程文件和远程 Agent、内嵌浏览器及电脑操作、独立 Web 工作台、实时语音、完整审批表单、账号管理、MCP / 技能市场、平台代码评审与自动更新。使用官方 OMP 的 JSON RPC，未移植 Studio 专用运行时补丁。原版数据库不会自动导入。终端采用固定字符网格，复杂交互程序建议使用系统终端。

会话、编辑备份和最近连接信息以明文存储在系统本地数据目录下的 omp-studio-rust 中，具体路径见设置。OMP 自行管理其账号和会话。避免多个应用进程同时写同一份数据。可设置 OMP_STUDIO_HOME 指定独立数据目录。

## 开发与验证

使用当前稳定 Rust。Linux 需要 C/C++ 编译环境、pkg-config、OpenSSL、XCB、xkbcommon、Wayland 开发库、支持 Vulkan 的驱动和中文字体。Windows 使用 MSVC 工具链与 Windows SDK。

```sh
cargo test --locked
cargo run --locked -- /path/to/project
cargo build --release --locked
```

Windows 在项目根目录运行 scripts/package.ps1 可组装便携目录。脚本校验指定版本 OMP 的 SHA-256。compat/xattr 将 GPUI 间接依赖的旧版文件属性写入函数转接到 xattr 1.x，以兼容新版 libc。上游 OMP 的许可见 LICENSE-OMP。
