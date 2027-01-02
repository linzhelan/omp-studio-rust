# 0.1.4 输入焦点的 CPU 与渲染频率

这是对 [上一轮空闲性能验证](PERFORMANCE.md) 中光标闪烁成本的进一步定位。**本轮没有修改生产 Rust 代码，也没有关闭光标、抢走焦点或限制输入/IME/流式更新。** 实测已区分空闲应用重复重绘和软件 GPU 对正常光标闪烁的渲染成本。

## 实际测试条件

- 0.1.4 最终 Linux release，源码基线 `378df5b7554412b938b03c6929a4f3f07f7d3125`；二进制 SHA-256 `a5a42f086bcefd8699eaf93a8d09f95efdce2358a3331dbe451ac45e8229a0cd`。GPUI 0.2.2，gpui-component 0.5.1，Linux 6.18.64 x86_64。
- 1180×770 的真实 X11/Xvfb 可见窗口，Mesa lavapipe/llvmpipe **软件 Vulkan**。没有硬件 GPU。复用 `scripts/gui-fixture.py` 生成的 100003 条合成消息内容，复制至新的独立 profile，并将项目路径移到独立测试目录；测试文件 `src/nested/sample.rs` 只有 16 字节（`fn fixture() {}\n`）。
- HOME、XDG、OMP profile、TMPDIR 全部隔离；不存在的 OMP 可执行文件、假模型 `local/test`、失败的 loopback 代理，不启动 OMP、不读取用户历史或密钥、不访问真实模型。测试进程均与 Xvfb、xdotool 同 shell/网络命名空间。
- 发送真实鼠标事件且截图确认页面和内容已渲染；每次操作后至少等待 6 秒（含截图后的 2 秒）再采样 16–20 秒。计数来自 Linux `/proc/<pid>/task/*/stat` 的 utime/stime 变化，累计存活线程 CPU，100% 是单个逻辑核满载。RSS 是当时值，不是峰值。共享宿主调度存在波动。
- 通过 X11 root window 获得键盘焦点实现同窗口失活；不是最小化或隐藏进程。真正的「窗口活动但无输入焦点」通过导航到没有打开文件的 Files、从 Home 返回 Chat 实现，**首次启动恢复会话会自动 focus prompt，故首次启动不可当作无光标对照**。编辑器通过打开合成文件后实际点击文本区获得焦点。

## 未插桩 CPU 对照

以下为同一 release、同一合成 profile、同一几何尺寸的连续实测。主线程和工作线程合计略受四舍五入影响。

| 状态（按观测顺序） | 单核 CPU | llvmpipe 工作线程合计 | RSS MiB |
|---|---:|---:|---:|
| Chat 恢复后已聚焦输入（20s） | 38.19% | 30.34% | 216.0 |
| Chat 点击输入、活动（20s） | 42.42% | 33.72% | 216.0 |
| Chat 保留页面但窗口失活（20s） | 1.15% | 0% | 216.0 |
| Chat 再次聚焦窗口（20s） | 56.81% | 40.72% | 216.0 |
| Files 活动、未打开编辑器（16s） | 2.56% | 0% | 220.3 |
| 16 字节文件编辑器聚焦（20s） | 55.47% | 44.62% | 220.6 |
| 同编辑器窗口失活（20s） | 2.55% | 0% | 220.4 |
| 同编辑器窗口再次聚焦（20s） | 98.87% | 87.12% | 219.8 |
| 离开编辑器进入 Home（20s） | 5.10% | 0% | 236.3 |
| 返回同 100003 条 Chat，窗口活动但无光标焦点（20s） | 2.70% | 0% | 238.1 |
| 再点击同 Chat 输入框（20s） | 55.78% | 37.19% | 224.1 |
| 再使同 Chat 窗口失活（20s） | 4.45% | 0% | 224.0 |

这不是「大量历史正在循环解析」：16 字节编辑器、未挂载聊天时也表现出明显焦点成本，而同一个 100003 条历史的活动窗口无输入焦点时只有 2.70%。从编辑器离开后未见 llvmpipe 工作者残留负载。共享宿主上的处理器用量数值有较大波动，尤其编辑器重新聚焦时；不要将最高或最低单样本当作稳定性能上限。

## 为什么不继续在应用层节流

代码审查使用该 release 锁定的 crates 源码：

- `gpui-component 0.5.1/src/input/blink_cursor.rs`：`INTERVAL = 500ms`，`PAUSE_DELAY = 300ms`；普通闪烁由离散 Timer 翻转可见性并 notify，而非每帧动画。键盘活动将光标保持可见、随后恢复闪烁。
- `src/input/state.rs`：观察 BlinkCursor；focus 时开始、blur 时停止，`show_cursor` 需要窗口活动和真实输入焦点；没有公开原生光标间隔或局部重绘选项。`src/input/element.rs` 实际绘制光标和 IME 输入处理器。不能为了 CPU 降低而把输入控件强制失焦、隐藏光标、延迟文本通知或停用 IME。
- `gpui 0.2.2/src/window.rs`：WindowInvalidator 只在 `DrawPhase::None` 设 dirty 并产生 Notify effect；paint 内的 notify 并不自动形成无限递归重绘。X11 的 request-frame callback 仅在 invalidator dirty 或强制渲染时 draw/present；另有输入后 1 秒的短期持续 presentation 延迟优化。
- Studio `src/main.rs` 的自适应空闲轮询只有可见数据发生变化时通知；`src/chat/transcript.rs` 对同一滚动校正位置去重。`go` 离开 Chat 时主动恢复工作台焦点，输入字段离开界面后本次也未测到残留 GPU 重绘。已有处理应保留。

正常的每 500ms 光标变化仍触发 GPUI 对当前场景的合成和全表面软件呈现，故 GPU 工作线程消耗 CPU。原生 Windows 硬件渲染会有不同成本。若今后确认 Windows 原生硬件亦有此问题，优先在上游渲染器研究 damage-aware 局部呈现、原生系统光标闪烁周期/无闪烁无障碍设置；需要真实 Windows 设备上采样和输入、IME、选择、粘贴、流式聊天、编辑器回归。现在没有足够依据安全地更改这些底层策略。

## 呈现请求独立复核

另一次完全隔离的同版本 GUI 测试，用临时 LD_PRELOAD 观察 shim 记录本机软件 WSI 的 `xcb_put_image`（以及如有的 `xcb_present_pixmap`）调用。shim 仅记录单调时钟、调用名、矩形尺寸及起点，原函数参数原样转交，不读取像素/输入/文件或改变光标；不将其加入生产进程。记录每段 10 秒的完整窗口上传调用，实际全部观察到的 PutImage 为 1184×770、原点 (0,0)，1184 为上传缓冲区对齐后的宽度。仅此软件 X11 路径，不是通用 GPU frame-counter。

| 状态 | 采样时长 | 整表面 PutImage 调用 | 频率 |
|---|---:|---:|---:|
| Chat 输入聚焦 | 10.01s | 18 | 1.80 Hz |
| Chat 窗口失活 | 10.00s | 0 | 0.00 Hz |
| Files 未打开编辑器 | 10.02s | 0 | 0.00 Hz |
| 16 字节文件编辑器聚焦 | 10.04s | 20 | 1.99 Hz |
| 编辑器窗口失活 | 10.01s | 0 | 0.00 Hz |

这直接验证了聚焦输入时仍是约 500ms 离散更新，而非应用的 60Hz 重绘循环；没有观察到失活或无输入焦点的持续上传。trace 插桩的 CPU 值不并入上面未插桩的 A/B 数据。由于窗口与驱动都为软件环境，不推断 Windows 或硬件 GPU 的 CPU 百分比，也没有做外部模型流式性能 SLA。

## 复现

- 用当前仓库的 `scripts/gui-fixture.py` 新建 100003 条合成消息 fixture，在独立 profile 和 Xvfb/软件 Vulkan 中启动 release（参考 [PERFORMANCE.md](PERFORMANCE.md)）。确保应用真正在前台展示，而非黑屏。不要使用真实用户 profile。
- 在同一窗口分别保留输入焦点、使窗口失活、从 Home 重新返回 Chat 不点击输入框，或打开上述 16 字节文件并点击文本区。每次切换等待至少 6 秒；使用本次**明确的合成应用 PID**运行：

```sh
python3 scripts/focus-cpu-sample.py "$STUDIO_PID" --seconds 20
```

该 Linux 采样脚本只读取指定同用户进程的 CPU/RSS 元数据，不读命令行、环境、内存或用户文件，不附加 debugger 或修改进程。用独立空转 Python 子进程和睡眠子进程验证，分别观察到约 42.35% 和 0.00% 单核 CPU（宿主调度限制下的 0.75 秒测试）。脚本采集进程 aggregate CPU 及存活线程归因；与历史样本累计 task 的方法有轻微口径差异。

- 可选的诊断插桩（只对上述新建合成测试进程，不在实际用户桌面或发布包中使用），适用于 Linux x86_64 Mesa XCB 软件上传路径：
 
```sh
cc -shared -fPIC -O2 -Wall -Wextra -o /tmp/focus-xcb-trace.so scripts/focus-xcb-trace.c -ldl
FOCUS_TRACE_PATH="$FIXTURE/frames.log" LD_PRELOAD=/tmp/focus-xcb-trace.so /path/to/omp-studio
```

必须保留独立 HOME / XDG / OMP_STUDIO_HOME / DISPLAY / software Vulkan 环境，使用新文件；此 trace 需要与单调时钟采样窗口对齐。观察 `put_image` 原点 (0,0) 的次数，检查尺寸是否为整表面，不要将所有驱动的 XCB 请求都解释为帧。

[原始 CPU 与 trace 采样汇总 JSON](performance/focus-0.1.4.json)。
