# 更新记录

## 0.1.3 · [第五版 Windows 预览](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-6291bbc1)

- 会话菜单新增按真实 OMP 历史节点分页、选择并创建原生分支，可保留早期上下文而不继承后续消息；选定节点身份、源日志和分支统计均核验。
- MCP 设置可读取已运行会话实际暴露的工具与 prompt 名称，也可明确确认后优雅结束整个空闲 Runtime，再重开同一会话。不会把配置状态误称为连接在线。
- Skills 安装、启停、编辑与恢复区分全局／项目范围，阻止跨范围旧预览或未保存稿误操作；检测符合实际 OMP 的 Skill 元数据。
- 关于与更新新增自愿开启的每日版本检测，仅查询官方发行元数据，不自动下载、安装或启动 OMP；历史或异渠道检测不误报升级。
- Windows 实际完成 0.1.2 → 0.1.3 MSI 升级，旧版本移除、本地测试配置保留、卸载仍保留配置；原生窗口在 hosted 96 DPI 下实测 920×685 像素正常响应并退出。更大尺寸因宿主屏幕限制跳过；物理设备 DPI/IME 与商业模型仍需独立验收。
- 密钥存储研究已在独立实验分支进行。官方 Runtime 仍可能在系统密钥库不可用时回退明文，因此本版不开放图形密钥录入，不能将实验性加密机制称为已交付。

## 0.1.2 · [第四版 Windows 预览](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-b5d3f0dc)

- 对话菜单支持创建真实 OMP 会话分支。原对话保留，分支继承原生上下文并独立统计；不会把旧的费用再次计入。
- Agent 中心可显示实际子 Agent 的实时文本、父子关系、完成/停止记录；补充要求、停止任务等操作通过原生 OMP。
- 设置中心改为 13 个实际分类，窄窗口自动适配；可保存启动恢复与布局偏好。
- Windows/Linux 全五项门禁通过，实际 Windows 安装、启动、正常关闭、卸载成功；仍未测试用户真机 DPI/IME 和旧 MSI 升级。
- 更新加入取消、进度、摘要绑定的断点续传、重新校验和明确的安装交接。不自动执行安装软件。
- 修复普通只对话模式在非 Git 项目因快照而无法发送的问题；默认工具快照保留安全限制。经确认的普通非 Git 项目也支持有界文本快照、审核和带备份恢复（仍需 Git 程序）。
- 限制长消息预览行数，减少未变化的文件探测与滚动重绘。完整历史、搜索、展开与复制保留。Linux 软件 Vulkan 的 [实际性能对照](docs/PERFORMANCE.md) 更接近低空闲负载，但不代表 Windows 硬件跑分。

## 0.1.1 · [第三版 Windows 预览](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-282bbb9b)

- 主对话和独立窗口分页，实际打开 100003 条历史并搜索定位原文。
- 图片后台解码、真实缩略图与放大预览，默认不加载外部图片链接。
- 原生指令和文件/Agent 引用补全，真实可展开文件树。
- Git AI 提交说明：预览真实暂存差异，确认后发送，建议只能手动填入。
- 本地凭据加密偏好提示和 Skills 安全上版恢复。
- Windows 自动构建实际安装、启动原生窗口、正常关闭、卸载成功，Windows/Linux 五项自动门禁通过。

## 0.1.0 · [第二版 Windows 预览](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-5908d27c)

- 三栏工作台、多个文件编辑标签、安全恢复、左右 Diff、真实模型或 MCP 连接测试、附件与多会话。
- 修复设置页默认读取时可能自动联网的问题，默认纯本地读取；主动在线查询需要确认。
- 首版 `windows-preview-d5c23e10` 不再建议使用。

预览版不是全部功能最终验收。实测范围与当前限制请看 [功能表](docs/FEATURES.md) 和 [路线图](docs/ROADMAP.md)。
