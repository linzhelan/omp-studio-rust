# 空闲性能实测 / Idle performance

## 环境与范围

这是一组本地真实桌面 A/B 验证，不是模拟渲染或无首帧的后台进程测试。

- A：Windows 第三预览同源码的 native Linux release，`282bbb9b733edd387455e0e51a40e5d623e7af84`（0.1.1）；B：phase4-integration 基线 `aa74ca14aeabf808dd6f2b8bd554c5ed4d32670b` 加本性能补丁 `8a2de989b123ccd845ca7293f11026dc667fb1aa`。**两个完整构建版本之间有其他 phase4 改动，不能将所有差值单独归功于本补丁。**
- Linux x86_64（AMD EPYC 7763），Xvfb X11 1440×900×24，lavapipe/llvmpipe **软件 Vulkan**，应用可见窗口 1180×770。两边均为 Rust `cargo build --release --locked --offline`。
- 每轮使用 `scripts/gui-fixture.py` 新建独立临时 profile，分别生成 123 / 100003 条合成消息。两组最后一页的内容相同（含约 2500 行长文本、合成图片和最后一条普通消息），每次只挂载 40 条。没有真实用户历史、模型、外联或模型调用；HTTP(S) 代理指向本地不可用端口。
- Xvfb、应用与 xdotool 在同一 shell 启动，映射及聚焦窗口后发送一次实际鼠标事件并等待 5 秒，用 ImageMagick 捕获窗口。两个版本实际首屏均有约 1970 个颜色，包含真实聊天尾部、图片和输入框，不统计黑屏或未首次画出的窗口。
- 采样每段 8 秒，以 Linux `/proc/<pid>/stat` 的 utime + stime 差值除以 CLK_TCK 和实际经过时间。**100% 指单个逻辑 CPU 核满载，不是整机百分比。** 每段也读取 RSS；它是当时驻留内存，不是最大值。线程样本以每个 task 的相同计数差得到。
- 六个状态连续观测：(1) 首个有效画面后首次 8 秒；(2) 不移动鼠标的第二段；(3) 点击输入框，保留真实光标焦点；(4) 点击静态内容区域，使输入框自然失焦；(5) 切换首页；(6) 返回聊天页面、不再次点击输入框。点击后等待 2–3 秒，再采样。不为性能强行抢走用户正在输入时的焦点。

## 结果

| 状态 | 123 条 A | 123 条 B | 100003 条 A | 100003 条 B |
|---|---:|---:|---:|---:|
| 可见聊天首次 8 秒 | 51.79% | 52.55% | 62.23% | 69.83% |
| 可见聊天后续 8 秒（输入焦点仍在） | 68.94% | 52.10% | 74.35% | 51.78% |
| 点击输入框保持焦点 | 60.86% | 45.98% | 53.30% | 46.22% |
| 点击静态区域自然失焦 | 16.72% | **0.87%** | 22.88% | **2.12%** |
| 首页 | 9.49% | 0.87% | 6.00% | 2.25% |
| 返回聊天（没有聚焦输入） | 19.34% | 1.12% | 17.37% | 2.87% |

| 内存（MiB RSS，当时值） | 123 条 A → B | 100003 条 A → B |
|---|---:|---:|
| Chat 后续稳态 | 144.7 → 135.7 | 190.0 → 182.1 |
| Chat 自然失焦 | 144.8 → 135.7 | 190.0 → 182.1 |
| 首页 | 145.1 → 136.3 | 222.0 → 215.4 |
| 返回聊天 | 145.3 → 136.7 | 222.2 → 215.7 |

### 解释和限制

- 自然失焦的空闲聊天由 16.72% 降至 0.87%、22.88% 降至 2.12%；B 对应线程中无 llvmpipe 工作者达到 0.5% 单核 CPU。目录/文档探测无可见变化时不再重绘，滚动校正不会对同一布局重复触发，导航时也正确释放已离开页面的输入焦点。
- 输入仍有焦点时，GPUI 项目使用的输入组件有每 500ms 闪烁的真实光标。B 的 focused CPU 仍约 46–52%，其中主要是 llvmpipe 软件渲染工作线程及 UI 布局；例如 123 条的明确输入焦点样本中主线程 9.9%、诸多 llvmpipe 线程各约 3.6–4.2%。不关闭光标、不抢焦点，也不将此状态伪装为低空闲 CPU。
- 不能声称每个样本都改善：100003 条的首次 8 秒样本波动较大（62.23% → 69.83%）。上表是单次 A/B 的原始样本，不是多次重复所得的置信区间。
- **这些数值不代表 Windows、macOS 或硬件 GPU**；未在原生 Windows 硬件上采样，也未测到真实外部模型流式运行时的 CPU。
- 大历史内存仍高于小历史：本地存储完整会话文本以保证搜索、复制及导出，页面挂载限制不是删历史。长消息预览额外限 96 行与 24 KiB；完整展开、复制、搜索和导出仍使用原内容。

## 实际截图

所有截图来自上述无凭据的合成 fixture，而不是示意图。每组最后一页的消息数、真实图片与输入框可见。

| 可见聊天返回（没有再次聚焦输入） | A | B |
|---|---|---|
| 123 条 | [验收前](performance/baseline-123-unfocused.png) | [验收后](performance/optimized-123-unfocused.png) |
| 100003 条 | [验收前](performance/baseline-100003-unfocused.png) | [验收后](performance/optimized-100003-unfocused.png) |

[100003 条优化版首次可见聊天](performance/optimized-100003-visible.png) · [滚动离开底部，显示长消息预览与展开按钮](performance/optimized-100003-scrolled.png)。

在 B 的 100003 条聊天中，实际滚轮向上后等待 3 秒，两张同窗口截图的逐像素差为 0（ImageMagick `compare -metric AE`），且出现“回到最新”控件；没有被重复校正强拉到底部。重新启动同一合成 fixture，实际点击 [更早消息](performance/optimized-100003-older.png)，显示 99924–99963；点击回到最新，恢复 99964–100003 及图片；点击长消息的展开按钮后 [原文继续显示](performance/optimized-100003-expanded.png)，读者位置没有强制回到尾部。

## 复现

先在具备 Rust、GPUI native 依赖与 Xvfb/xdotool/ImageMagick 的 Linux 测试机上分别构建 A/B 并保存两个 release 可执行文件。用全新的 fixture 路径运行（脚本拒绝覆盖既有路径）：

```sh
python3 scripts/gui-fixture.py /tmp/omp-perf-123 --messages 123
python3 scripts/gui-fixture.py /tmp/omp-perf-100003 --messages 100003
```

在同一 shell 中启动 Xvfb（如 `:89 -screen 0 1440x900x24`），设置 DISPLAY、软件 Vulkan ICD、独立 HOME/XDG/OMP_STUDIO_HOME 与本地失败代理，启动对应 release。用 xdotool 映射、聚焦窗口及发送鼠标事件；截图验证后再读取 /proc。核心采样逻辑如下（传入本次独立启动的 PID）：

```python
import os, time

def sample(pid):
    raw = open(f"/proc/{pid}/stat").read()
    fields = raw[raw.rfind(")") + 2:].split()
    ticks = int(fields[11]) + int(fields[12])
    rss_mib = int(fields[21]) * os.sysconf("SC_PAGE_SIZE") / 2**20
    return ticks, rss_mib

pid = 12345  # 改为本次被测进程
before, _ = sample(pid)
start = time.monotonic()
time.sleep(8)
after, rss = sample(pid)
cpu_one_core = (after - before) * 100 / os.sysconf("SC_CLK_TCK") / (time.monotonic() - start)
print(f"{cpu_one_core:.2f}% one-core; {rss:.1f} MiB RSS")
```

### 验证

- 性能补丁完整 release 构建通过，修改的 9 个 Rust 文件 `rustfmt --check` 与 `git diff --check` 通过。
- 独立 Rust transcript 单测 8/8；使用实际一层目录读取代码与 ignore 的独立 offline file-tree 单测 7/7。包括分页覆盖、读者离开尾部后的固定页、流式 layout 增长、相同位置校正去重、Unicode/行数双限、刷新未变化不重绘、实际变更/删除恢复、安全路径。
- 本次数字是 Linux 真实桌面运行证据，非性能 SLA。

### 最终整合 0.1.2 追加复测

使用第四版最终源码 b5d3f0dc 对应 Linux release（包含 ordinary-folder 快照与全部第四轮集成功能），新的 100003 条合成历史，实际窗口有 1971 个颜色，点击静态区域自然失焦后连续 8 秒：进程 CPU 1.75%（单个逻辑核为 100%），当时 RSS 181.1 MiB。仍是 Linux 软件 Vulkan 的一次可复现实测，不是 Windows 或硬件 GPU 性能保证。

### 0.1.4 输入焦点追加定位

[输入焦点 CPU 与实际呈现频率复验](FOCUS-PERFORMANCE.md)：同一 100003 条合成历史和 16 字节文件的真实软件 Vulkan GUI A/B。明确聚焦时的整表面呈现约 2Hz，无输入焦点/窗口失活时实测无持续上传；保留原光标、IME 与输入行为。未将软件 GPU 数据当作 Windows 硬件性能保证。
