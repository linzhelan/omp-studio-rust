# 输入法、发送快捷键与独立会话窗口

## 输入边界

- 主窗口和独立对话窗口共享 GPUI 实际输入框与键绑定。普通 Enter / Ctrl+Enter / Cmd+Enter 发送，Shift+Enter 通过 GPUI 原有多行 Enter 插入换行，Tab 仅在可用补全时补全。
- GPUI 0.2.2 的 Windows 平台键盘处理会在输入处理器存在 marked text 时阻止正常 KeyDown action dispatch。应用再检查输入框实际 marked range；在 Windows 的活动、聚焦输入框，额外通过当前 UI 线程的 IMM32 上下文查询未提交的 composition string **长度**（不读取文字、不存储、不上传）。仅打开中文输入法而没有预编辑内容不会阻止正常发送。
- 主窗口所有实际提交入口（自定义 Enter/Ctrl+Enter/Cmd+Enter 键盘动作和发送按钮）最终经过同一个发送检查；独立窗口也一样。移除旧的通用 InputEvent 辅助 Enter 自动发送订阅，因为通用 GPUI Enter 可能先改动或清除 marked range 再发事件，不能据此发送。输入法组合阶段禁止发送、补全和 Shift+Enter 替换 marked text。组合提交后，普通键盘和换行恢复工作。
- 同一会话 UUID 只允许一个独立对话窗口。再次打开时激活已存在的窗口，不创建第二份同时编辑同一个独立草稿的视图；关闭后的非拥有窗口句柄在再次打开时清理，从持久化独立草稿初始化新窗口。不同会话仍可各自打开多个独立对话窗口。主窗口草稿和独立窗口草稿仍分离。

## 可复现实验

运行：
```sh
cargo run --locked --example composer_ime_probe
```

实验程序不是发布的应用入口，也不连接 OMP、账户、模型或项目。它打开两个真实 GPUI 窗口，使用与正式应用相同的键绑定与组合检查，为 InputState 通过 EntityInputHandler 合成 marked text `未提交🙂`（含 UTF-16 代理对）。验证 Enter、Ctrl+Enter、Shift+Enter、Tab 在组合中不发送、不补全、不清除或修改 marked 内容；用 GPUI 提交 `中文🙂` 后，测试普通换行、补全和发送次数。Windows 另外对当前测试进程独有的真实原生窗口 HWND 投递合成 WM_KEYDOWN / VK_RETURN，检查标记文本不被发送或修改；不向其他窗口投递。

此实验是**输入框/Win32 合成输入边界测试**，不代表实物键盘、微软拼音、第三方中文 IME、真实候选窗、系统输入法版本或不同 Windows DPI 的真机验收。没有用户配置和凭据。

Windows 独立 [CI #53224246059](https://github.com/linzhelan/omp-studio-rust/actions/runs/53224246059) 已完成成功：Windows 格式、编译、真实 GPUI example 构建及两窗口合成标记、真实进程 HWND 的 WM_KEYDOWN 输入边界测试全部通过。Linux 完整 all-target 检查此前通过；实际 Linux GUI 编译环境随后重新连接并被重建，不能声称本轮已完成 Linux 实机 GUI 交互。

额外的实际 Studio 主窗口验收是独立的 opt-in Rust test（不会包含在发布程序）：在新建、显式隔离的 `OMP_STUDIO_IME_TEST_ROOT`，且 `OMP_STUDIO_HOME`、`PI_CODING_AGENT_DIR` 均匹配专属测试目录时，运行 `cargo test --locked native_studio_submit_marked_input_probe -- --ignored --nocapture`。测试创建空项目、缺失的合成 Runtime 和两份不同草稿；直接调用正式 `Studio::submit`，再在正式输入框执行键动作，检查无消息、Agent 或标记文字改变；验证同一会话的独立窗口复用、关闭再打开及草稿隔离。该验收结果以单独 CI 记录为准。

后续收紧：测试正式主窗口通用 InputState secondary Enter 不会产生发送，同时正式独立对话窗口也通过真实 marked range 执行 Enter、Ctrl/Cmd+Enter、Shift+Enter、Tab，验证不改变未提交内容或历史。普通 Cmd+Enter 另外通过原生 GPUI example 的合成键动作验收。

### 最终 Windows 原生验收（源码 `9d858abadcb4a92418ea719092da20c780230306`）

[Windows CI #53225366774](https://github.com/linzhelan/omp-studio-rust/actions/runs/53225366774) 全部通过：格式、全部目标编译、真实 GPUI example 执行、正式 Studio 原生测试。

- 两个实际 Windows GPUI InputState 窗口都成功保留合成的 marked text：测试进程拥有的 HWND 收到真实投递的 Win32 WM_KEYDOWN/VK_RETURN 时没有发送；直接合成 Enter/Ctrl+Enter/Shift+Enter/Tab 不改变标记；提交后正常换行、补全、Enter/Ctrl/Cmd+Enter 发送均通过。
- 正式 Studio 测试（不是 example 仿造窗口）实际创建合成会话，验证直达 `submit`、Enter、Ctrl+Enter、Shift+Enter 以及通用 secondary Enter 事件不产生消息或 Agent；正式独立窗口实际 marked input 的 Enter/Ctrl/Cmd+Enter/Shift+Enter/Tab 不改变标记或发送历史。
- 正式独立窗口多次打开相同 UUID 时仅保留一份窗口。真实日志 `Existing popout activation: prior main active=true, reused active=true`，验证复用时原生焦点确实从主窗转到既存独立窗；关闭后重开得到不同窗口句柄，独立草稿与主草稿无覆盖。最终正式测试 1 项通过、0 失败、4.56 秒。
- 此处是 Windows Server 2025 hosted runner 的合成输入验收，不宣称已测试用户物理输入法键盘、真实候选交互、多 DPI 或用户设备。无模型/账号访问，未调用真实运行时。


### 最终 Linux 原生验收及测试夹具复验

重建 Linux 编译环境后，实际 GPUI 两窗口合成输入 example 在 Xvfb 中通过；集成源码的正式 Studio 测试通过（1 项、0 失败、7.49 秒）。测试夹具最初持有 `WindowHandle<Root>` 的可变借用并同步派发需重绘的合成键事件，触发测试夹具自身的借用冲突；已改用非持有 Root 借用的 `AnyWindowHandle`（提交 `32aebd129b174e0ce0615da155958e1d6e9e57b0`），生产代码无变动。该测试夹具修正之后，[Windows CI #53225985941](https://github.com/linzhelan/omp-studio-rust/actions/runs/53225985941) 亦全绿（格式、all-target 编译、实际 Windows GPUI example 和实际 Studio 输入/独立窗口测试）。

Linux 正式测试真实输出：

```text
Existing popout activation: prior main active=true, reused active=true
Actual Studio direct and keyboard marked-input rejection; duplicate window reuse, close/reopen and independent drafts passed
test result: ok. 1 passed; 0 failed; 192 filtered out; finished in 7.49s
```

以下是同一次真实 Studio 测试窗口的截图，合成空项目与隔离配置、缺失的测试 Runtime，无真实账号或模型操作。分别展示主窗口草稿和重用后的独立窗口独立草稿，不是设计稿，也不表示 Windows 物理输入法候选窗或不同 DPI 的验证。

![实际主窗口与主草稿](composer-main-linux.png)

![实际独立对话窗口与独立草稿](composer-popout-linux.png)
