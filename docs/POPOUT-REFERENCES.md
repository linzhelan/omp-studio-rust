# 独立对话窗口项目路径补全

独立对话窗口（Popout）此前只支持原生 OMP 指令及本会话 Agent 引用，文件引用必须回到主窗口。此次沿用同一套经过边界校验的项目引用和 GPUI 输入替换机制，不涉及 OMP RPC、密钥或普通 Agent 生命周期的改动。

## 使用

- 在独立窗口的输入框中键入 `@文件名`、`@文件夹名`，包含空格的部分路径可以输入 `@"部分路径`。使用「查找项目文件 / 文件夹」查询；无匹配的原生 Agent 时，按 Tab 也可启动文件搜索。
- 查询在 GPUI 后台任务运行，单窗口最多一个并发搜索；只展示 12 条有序候选，缩小关键词可以再次查询。查询使用现有项目忽略规则及文件/目录路径匹配，上限 100,000 个条目、120 个搜索结果（独立窗口显示更少）。
- 点击具体结果只替换当前光标处的 @ token；没有匹配原生 Agent 时，查询完成后 Tab 可填入首项。原生 Agent/指令补全保留优先级。此操作不会发送消息，不会连接模型，也不会读取或传输完整文件。
- 搜索结果绑定当前独立草稿的精确 token、会话 UUID 与项目；输入变化时旧结果失效，选择时再次核验普通项目路径、文件类型和安全边界。中文输入法标记态、文本选区和输入长度仍由现有 GPUI 替换机制检查。提交真正的消息时，现有 OMP 引用校验仍照常运行。

## 实际测试（2027-01-02）

[Hosted Windows / Linux 双平台运行 53267918946](https://github.com/linzhelan/omp-studio-rust/actions/runs/53267918946)，源提交 `5fe9fb3748b3f388e8a90e83a83bc1cb0629ab34`，CI 对源码运行 rustfmt 后编译。此次提交采用该 CI 产生且已核验 SHA-256 的格式化源文件（GitHub artifact 18453835963，ZIP SHA-256 `6ad6980530978936e965bf10aa89d7c94b00c0a83ef77183b8b4f51832b66d4f`；另两个文件仅有 Windows checkout 的 CRLF 换行差异）。

| 实际检查 | Windows hosted | Linux Ubuntu 24.04 hosted |
|---|---:|---:|
| `cargo check --all-targets --locked` | 通过 | 通过 |
| `cargo test --locked chat::references::tests` | 3/3 | 4/4 |
| 原生 GPUI 窗口、输入框、编辑及 Tab 操作 | 1/1，8.69s | 1/1，15.47s（Xvfb 软件 Vulkan） |

原生测试使用独立合成项目及不存在的 Runtime，实际输入中文及英文文件名，触发独立窗口 Tab handler 启动搜索、再次 Tab 插入 `@"./native-ref-target.txt"`，改变查询时验证旧结果不会替换新 token，实际补全含空格的文件夹 `@"./native folder/"`。同时检查主窗口草稿未改、独立草稿已保存、未创建 Agent、无历史消息被发送；保留原有合成输入法组合态按键保护和独立窗口去重/关闭重开验证。

早期试验 [53267846804](https://github.com/linzhelan/omp-studio-rust/actions/runs/53267846804) Windows 通过，Linux 因 hosted Vulkan ICD 文件名不匹配出现 `NoSupportedDeviceFound`。后续运行按实际安装文件选择 ICD 后通过，不将早期失败视为成功。以上为真实原生应用测试中的 GPUI 合成按键，不等同物理 Windows 中文 IME、多 DPI 设备或真实外部鼠标点击测试；未调用任何付费模型。本次不把路径补全当作完整文件传输或自动执行。
