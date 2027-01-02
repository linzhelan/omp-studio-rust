# 精简原生对话输入区

按用户参考的干净桌面对话体验，主工作台和独立对话窗口统一使用原生 GPUI / GPUI-component 输入区。默认仅保留一个浅色细边框圆角卡片、自动增长的多行无边框输入、底部单行「＋ / 实际权限 / 模型和思考强度 / 圆形蓝色发送按钮」。常态不再显示四个固定功能标签、额外粘贴按钮、长附件限制说明或键盘提示。两窗口使用共同的布局、颜色、原生可聚焦按钮和工具提示，狭窄窗口必要时允许控制换行，不裁切发送/停止。

- 「＋」在明确打开后才显示添加文本或图片、粘贴图片、@ 文件/文件夹、输入历史、对话查找、上下文及键盘/附件限制说明。主窗口已有拖入、粘贴、@ / / 原生补全、附件预览/压缩确认/大文件引用、进行中导入和实际超过限制的错误保留。独立窗口仍有独立草稿及原生 @ 文件和 Agent、/ 指令；“主窗口添加附件”显式打开对应主窗的添加菜单，不拷贝独立草稿、不自动选择文件或发送消息。
- 权限标签真实反映当前会话的“仅对话”“工具 · 每次询问”或“工具 · OMP 审批”；明确打开菜单再点击才能切换，沿用会话只读保护、运行、队列和待审批拒绝条件，策略在下次连接生效。没有变更默认权限，也没有绕过或隐藏原本的工具审批卡。
- 模型与思考强度合并为一个紧凑标签；长模型名称可查看完整工具提示，条件菜单包含原生模型目录搜索、明确“连接并获取模型”操作及按实际 OMP 支持等级显示的分段选择。模型变更沿用服务商写入保护和已连接原生目录校验；不会为了显示芯片自动连接或发送任务。
- AI 运行期间才出现当前“排队/转向”模式及明显的停止控制；发送图标仍可提交排队/转向请求，不把停止当作发送。定时发送、附件处理状态、原生队列和真实等待审批信息仍条件显示。Enter、Shift+Enter、Ctrl/Cmd+Enter、Tab 及既有 IME marked text 检查不变。给图标提供 tooltip，原生 GPUI Button 支持键盘焦点/Enter/Space；用户仍可直接在输入框按现有快捷键。无语音功能、无新依赖、无模型或权限自动变更。

## 实际截图

### 之前的历史 Linux 原生窗口（非本次同尺寸 Windows 基线）

既有 [COMPOSER-IME.md](COMPOSER-IME.md) 验收中拍摄的真实旧版主窗口和独立窗口，分别能看到常驻功能标签、两行附件说明及额外按钮/边框。本次没有重新编译旧版本，也不声称同一物理设备或尺寸的严格像素对照。0.1.10 Windows UI smoke artifact 18453969049 只拍到 Home，未冒充旧输入区截图。

![实际历史主窗口](composer-main-linux.png)
![实际历史独立窗口](composer-popout-linux.png)

### 本次之后：真实 Windows GPUI 窗口

使用空项目、缺失合成 Runtime 和完全隔离 profile，条件菜单通过实际本进程 HWND 的鼠标点击打开。主窗 936×689、独立窗口 656×696（实际 hosted 1024×720 工作区、DPI 96）。所有 PNG 来自前台确认为当前测试进程所有的真实窗口，未修改、拼接或生成设计稿；通用 capture helper 核验前台可见性、实际工作区边界与截图前后 HWND 一致。截图使用合成模型名和草稿，无真实密钥、模型、用户项目。

![精简后的主窗口](screenshots/composer-after-windows/main-composer.png)
![精简后的独立窗口](screenshots/composer-after-windows/popout-composer.png)
![主窗口模型与思考强度菜单](screenshots/composer-after-windows/main-model-menu.png)
![主窗口添加与更多](screenshots/composer-after-windows/main-more-menu.png)
![独立窗口模型与思考强度菜单](screenshots/composer-after-windows/popout-model-menu.png)
![独立窗口添加与更多](screenshots/composer-after-windows/popout-more-menu.png)

## 证据与限制


精确最终源码 `54be81c5b28d3c2faea0666a7e7fb07d2ba7e33e`、树 `27f480e5202e5140fca182c4ef569915a87fae79`，[最终独立 Windows/Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53276884191) 两平台全部成功。运行 `cargo fmt --check`、`cargo check --all-targets --locked`、`cargo clippy --all-targets --locked`、`cargo test --locked`、`cargo build --release --locked`。

| 平台 | 全部 Cargo 检查 | 普通测试 | 实际原生鼠标控制 | 原有 IME/@/独立草稿真实回归 | Release 构建 |
|---|---|---:|---:|---:|---:|
| Windows [164990309930](https://github.com/linzhelan/omp-studio-rust/actions/runs/53276884191/job/164990309930) | 通过 | 229 通过、28 忽略、0 失败 | 1 通过（20.33 秒） | 1 通过（8.03 秒） | 通过（83 秒） |
| Linux [164990309555](https://github.com/linzhelan/omp-studio-rust/actions/runs/53276884191/job/164990309555) | 通过 | 242 通过、30 忽略、0 失败 | 1 通过（14.81 秒） | 1 通过（8.51 秒） | 通过（79 秒） |

原生紧凑输入区夹具使用 GPUI 实际控件 prepaint bounds 标记（非坐标猜测），Windows 只向测试自身 HWND 投递真实鼠标点击，Linux 只向测试进程拥有且可见的 X11 窗口投递真实点击。验证默认四个控件从左至右在同一行且可见，主窗口模型和思考强度、权限明确切换及恢复、＋菜单互斥开关、真实发送图标拒绝 synthetic marked text；独立窗口共享实际思考强度、显示权限和＋菜单、追加 @ 引用、主窗口附件管理切换保留两份各自草稿。没有建立 Agent、发送对话、修改默认权限或访问真正服务。原有 native IME 测试再次验证 Enter/Shift+Enter/Tab、原生 @ 文件文件夹过期查询保护、独立窗口复用和重开草稿保持。

过程记录：源码初版 `b49c63e77bb1734b4bb57a8c1584512f772b7c3f` 的独立 [格式及编译验证](https://github.com/linzhelan/omp-studio-rust/actions/runs/53275325973) 两平台通过。随后首个完整测试 Windows 的格式、编译、Clippy 和普通测试通过，但实际截图安全辅助程序因初始窗口外边框超出 hosted monitor 工作区按设计拒绝抓取（退出码 4）；未保留或冒充截图。[首轮 Linux 完整测试](https://github.com/linzhelan/omp-studio-rust/actions/runs/53275901887/job/164987138368) 全绿。仅修正 **测试夹具** 的本进程窗口工作区定位、尺寸和验证，正式 UI 源码未改变。

本页六张原始 PNG 来自 [Windows 针对性截图与真实控制验收](https://github.com/linzhelan/omp-studio-rust/actions/runs/53276371355/job/164988658942)，精确源 `2e0b7332722ad1357a564f7bc56f8511041d5b74` 的正式 UI 及测试文件与最终完整源相同；native 1 项通过（19.93 秒），全部六次捕获经过真实窗口检查。artifact 18456548233，ZIP SHA-256 `bf5fac63914b022c4eba602313d019205ab93113e24cb8607eaeca5ff8cee64a`，原始截图提交 `d56dcdc0a4267872cfa0303c0067cd6e336b1f9b`。最终完整 Windows job 又在相同工作区与 DPI 实际通过鼠标/截图验收并重复生成六张原生截图（artifact 18456819636，SHA-256 `df31ad749a43f881ba4bce700a8da63eead06ba11ce59098b15a62211fdb60ef`）；保留本页本来已检查过的六张原图，避免重复存放。

这些是合成项目的真实桌面应用验收，不是实物键盘、真实中文候选窗、不同显示器 DPI、已授权商业模型、运行中任务/真实项目工具或附件上传的验收；忙碌/排队/停止的直接 Runtime 路径保持原有逻辑。没有新增权限默认、语音服务、凭据传输或额外依赖。未修改 main 或发布版本（由主集成任务独立负责）。
