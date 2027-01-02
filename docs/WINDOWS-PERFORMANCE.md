# Windows 发布版实测：启动、内存、空闲 CPU

## 对应版本与可复现方法

这是已发布 **0.1.5** 的原生 Windows x64 便携版实测，不是新版本构建产物，也不是运行时模拟器。GitHub Actions [独立回归 #53226784104](https://github.com/linzhelan/omp-studio-rust/actions/runs/53226784104) 成功。脚本在一次性 GitHub-hosted Windows 运行器中使用新建的隔离 Studio / OMP 配置目录，下载官方仓库固定 release ZIP；只有大小及 SHA-256 都匹配才解压执行实际 `omp-studio.exe`。

- 发布标签：[windows-preview-8a63c1bf](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-8a63c1bf)
- ZIP：208,744,371 字节
- SHA-256：`538adcf60e8ea2070b5dac797dddd09f6b7cc9254027ebf77f31249b6e98ce28`
- 环境：Windows Server 2025 Datacenter build 26100，GitHub runner 镜像 `20261213.340.1`，AMD EPYC 7763 虚拟处理器，4 逻辑 CPU，16,378.7 MiB RAM，1024×768 虚拟桌面。交互桌面 Session 2。
- 脚本：`scripts/windows-performance.ps1`，工作流：`.github/workflows/windows-performance.yml`。运行器命令：`./scripts/windows-performance.ps1 -Workspace "$env:RUNNER_TEMP"`。脚本拒绝在非 GitHub hosted runner 环境自动执行，测试结束删除自己创建的隔离目录。

## 实测结果（2027-01-02 一次运行）

| 指标 | 前台空闲（窗口可见） | 失去焦点空闲（窗口仍可见、未最小化） |
| --- | ---: | ---: |
| 测量时间 | 15.238 s | 15.134 s |
| 持续焦点及可见性检查 | 59 次 | 60 次 |
| Studio 进程 CPU 时间增量 | 0.093750 s | 0.046875 s |
| CPU 单逻辑核占用 | 0.615% | 0.310% |
| CPU 整台 VM 的 4 逻辑核容量占用 | 0.154% | 0.077% |
| 进程工作集 Working Set | 51.98 → 51.98 MiB | 51.96 → 51.83 MiB |
| 进程私有工作集 Private Working Set | 12.77 → 12.77 MiB | 12.70 → 12.57 MiB |
| 进程私有提交内存 Private Commit | 36.19 → 36.19 MiB | 35.29 → 35.23 MiB |

- 启动：从发出 Start-Process 到首次检测到进程拥有的可见、非最小化主窗口 **216.9 ms**。检查频率约每 25ms；该时间不保证首帧已绘制完毕，也不是用户可完成某个具体交互的延迟。
- 正常关闭：CloseMainWindow 到实际退出 **33.2 ms**；退出码 **0**。没有把强制终止视为成功。
- 应用启动稳定 5 秒后测量前台空闲；再创建测试拥有的另一个原生窗口取得焦点，稳定 5 秒后测量后台空闲。每约 250ms 检验实际 Win32 foreground HWND 与 Studio 主 HWND 的可见/非最小化状态。窗口若失焦/取得焦点不符合测量模式、异常退出、启动/正常关闭超时，测试失败。
- 计算方法：进程累计 `TotalProcessorTime` 增量除以实际单调时钟测量时长，单核占用再除以可见逻辑 CPU 数得到 VM 容量占用。工作集读取 Windows Process 工作集指标；私有工作集取 PerfProc `WorkingSetPrivate`，私有提交量取 `PrivateMemorySize64`。不是系统级内存差分，三种内存指标不互相混用。

## 边界

这些是一次空白配置、无运行 Agent、无真实项目文件操作、无模型请求的 **Studio 主进程** 指标。含打包 Runtime 本地检测，不包括用户实际执行 AI 模型或终端任务时的子进程用量，不衡量 GPU、VRAM、耗电、冷磁盘/杀毒引擎影响、业务负载、用户电脑或其它 Windows 缩放比例，也不是多个样本的统计均值。GitHub 运行器是虚拟机；无法从这些数据保证任意真实电脑上的同等时延或内存。

## 测量原始记录（已成功完成）

```text
VERIFIED release windows-preview-8a63c1bf bytes=208744371 sha256=538adcf60e8ea2070b5dac797dddd09f6b7cc9254027ebf77f31249b6e98ce28
HOST {"ram_mib":16378.7,"resolution":"{Width=1024, Height=768}","logical_processors":4,"build":"26100","os":"Microsoft Windows Server 2025 Datacenter","session":2,"image":"20261213.340.1","runner":"Windows","cpu":"AMD EPYC 7763 64-Core Processor                "}
VISIBLE {"startup_ms":216.9,"title":"OMP Studio","pid":3696,"hwnd":197068}
IDLE {"samples":59,"seconds":15.238,"memory_end":{"private_commit_mib":36.19,"private_ws_mib":12.77,"ws_mib":51.98},"cpu_seconds":0.09375,"cpu_percent_one_logical_core":0.615,"memory_start":{"private_commit_mib":36.19,"private_ws_mib":12.77,"ws_mib":51.98},"mode":"focused-visible","cpu_percent_host_logical_capacity":0.154}
IDLE {"samples":60,"seconds":15.134,"memory_end":{"private_commit_mib":35.23,"private_ws_mib":12.57,"ws_mib":51.83},"cpu_seconds":0.046875,"cpu_percent_one_logical_core":0.31,"memory_start":{"private_commit_mib":35.29,"private_ws_mib":12.7,"ws_mib":51.96},"mode":"unfocused-visible","cpu_percent_host_logical_capacity":0.077}
EXIT {"close_ms":33.2,"exit_code":0}
```


## 再验收：Windows 发布版 0.1.6

独立 [GitHub Actions #53229134752](https://github.com/linzhelan/omp-studio-rust/actions/runs/53229134752) 完整成功；同样使用全新隔离配置，实际执行官方发布 ZIP 内的原生应用。

- [windows-preview-4a79a2c9](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-4a79a2c9)
- ZIP：208,850,426 字节；SHA-256：`111744d298c439f2ede5af9624edd37ba88ce796a7633d65ec1fdab4341e2060`
- 新一次 VM：Windows Server 2025 Datacenter build 26100，镜像 `20261213.340.1`，AMD EPYC 7763，4 逻辑 CPU，16,378.7 MiB RAM，1024×768 虚拟桌面、交互 Session 2。记录的机器配置类别一致，但两次为独立分配的虚拟机和独立测量，不将差值直接解释成性能优化程度。
- 首次可见主 HWND：**184.0 ms**；正常关闭至退出码 0：**38.8 ms**。启动测量不是完整首帧渲染或业务准备完毕的延迟。

| 指标 | 前台空闲（窗口可见） | 失去焦点空闲（窗口仍可见、未最小化） |
| --- | ---: | ---: |
| 测量时间 | 15.136 s | 15.095 s |
| 持续焦点及可见性检查 | 59 次 | 60 次 |
| Studio 进程 CPU 时间增量 | 0.078125 s | 0.109375 s |
| CPU 单逻辑核占用 | 0.516% | 0.725% |
| CPU 整台 VM 的 4 逻辑核容量占用 | 0.129% | 0.181% |
| 进程工作集 Working Set | 52.09 → 52.05 MiB | 52.02 → 51.98 MiB |
| 进程私有工作集 Private Working Set | 12.86 → 12.82 MiB | 12.70 → 12.66 MiB |
| 进程私有提交内存 Private Commit | 36.51 → 36.51 MiB | 35.51 → 35.45 MiB |

两组测量之后（不污染空闲采样），测试最大化自己启动的 Studio 进程窗口，并用 Win32 验证 foreground HWND、截图矩形与显示器交集，只截实际应用窗口。实际默认工作台如下，内置 Runtime 已识别为 omp/19.9.2、没有项目、没有模型请求、所有任务为零。窗口截图为 1024×728 PNG，来自 [CI artifact](https://github.com/linzhelan/omp-studio-rust/actions/runs/53229134752/artifacts/18436984462)，ZIP 工件 SHA-256 `121322449bb1b549870ea68c75ebf8e6e80f69577a9c4b601c54974d4a8a048e` 已复核。

![真实发布版 0.1.6 默认工作台，Windows 原生窗口](windows-016-home.png)

0.1.6 的[精确复现脚本](https://github.com/linzhelan/omp-studio-rust/blob/adcf9c3a4d936956c569bf414594dc8f0bb6dc58/scripts/windows-performance.ps1) 与本次证据一同记录；当前发行主分支脚本仍为 0.1.5 的可复现基线。上述测量边界仍然适用。

```text
VERIFIED release windows-preview-4a79a2c9 bytes=208850426 sha256=111744d298c439f2ede5af9624edd37ba88ce796a7633d65ec1fdab4341e2060
HOST {"os":"Microsoft Windows Server 2025 Datacenter","build":"26100","session":2,"resolution":"{Width=1024, Height=768}","ram_mib":16378.7,"logical_processors":4,"cpu":"AMD EPYC 7763 64-Core Processor                ","runner":"Windows","image":"20261213.340.1"}
VISIBLE {"hwnd":197106,"title":"OMP Studio","pid":5028,"startup_ms":184.0}
IDLE {"seconds":15.136,"cpu_percent_one_logical_core":0.516,"memory_end":{"private_commit_mib":36.51,"private_ws_mib":12.82,"ws_mib":52.05},"cpu_seconds":0.078125,"cpu_percent_host_logical_capacity":0.129,"samples":59,"mode":"focused-visible","memory_start":{"private_commit_mib":36.51,"private_ws_mib":12.86,"ws_mib":52.09}}
IDLE {"seconds":15.095,"cpu_percent_one_logical_core":0.725,"memory_end":{"private_commit_mib":35.45,"private_ws_mib":12.66,"ws_mib":51.98},"cpu_seconds":0.109375,"cpu_percent_host_logical_capacity":0.181,"samples":60,"mode":"unfocused-visible","memory_start":{"private_commit_mib":35.51,"private_ws_mib":12.7,"ws_mib":52.02}}
SCREENSHOT own foreground window: {Width=1024, Height=728} bytes=50964
EXIT {"exit_code":0,"close_ms":38.8}
```

## 下一候选版：本地确切 ZIP 测量入口（尚未实机运行）

保留上述 0.1.5 固定发行版脚本以便复核历史数据。新入口 `scripts/windows-candidate-performance.ps1` 不下载、不安装、不发布，只接受最终构建已经生成的本地 ZIP、外部传入的字节数和 SHA-256、以及预期构建 EXE 的 SHA-256；校验同一个只读文件句柄并仅提取打包脚本定义的六个固定成员，确认实际执行的程序与构建 EXE 一致，并验证内置 OMP 当前固定版本。这个校验只绑定本次输入构建产物；如果调用方直接从本地文件计算预期 SHA，不是独立的发布来源证明。

仅当实际最终 Windows GitHub-hosted 一次性运行器可用、完整门禁已执行时，可以在打包之后单独运行这一候选脚本（**目前未接入自动发布门禁**，无需额外远端构建）。示例：

```powershell
$zip = Get-Item -LiteralPath release/OMP-Studio-Windows-x64.zip
$zipSha = (Get-FileHash -LiteralPath $zip.FullName -Algorithm SHA256).Hash
$exeSha = (Get-FileHash -LiteralPath dist/omp-studio.exe -Algorithm SHA256).Hash
./scripts/windows-candidate-performance.ps1 -Archive $zip.FullName `
    -ExpectedSize $zip.Length -ExpectedSha256 $zipSha -ExpectedAppSha256 $exeSha `
    -ResultPath (Join-Path $env:RUNNER_TEMP 'candidate-performance.json')
# Retain the JSON as a distinct evidence artifact; do not upload the fixture profile.
```

使用一次性空白配置、关闭更新/后台系统通知、清空继承环境并只保留必要系统变量，且验证针对两个提取 EXE 的本机出站防火墙阻断规则。此探针没有打开项目、配置模型、发送真实请求、安装 Runtime 或输入任何凭据。只在该一次性运行器工作；清理自己创建的测试进程、规则、隔离目录。不是用户电脑的沙箱，也不对任意恶意运行时作安全性证明。

JSON 记录精确 SHA、大小、构建提交/运行 ID、主机、首次可见且非最小化的本进程 HWND、实际 DPI、DPI awareness、前台/失焦空闲 CPU 与三种不同内存指标、WM_CLOSE 至实际退出码 0 的时长。首次可见窗口不保证完成首帧绘制；空闲统计只测 Studio 主进程，不是子进程总量，不证明真实 AI 工作负载、GPU 或用户硬件。每组空闲测量前至少稳定 5 秒、采样 15 秒过程中持续检查前景窗口和 Studio HWND 状态；焦点取不到或被其他窗口抢走时只记录 `inconclusive` 与原因，不填造 CPU/内存数据。只有 JSON 顶层 `status=measured` 且两个阶段均为 `measured` 才算完整性能采样；`inconclusive` 即使脚本正常结束也不是完整验收。启动、身份、正常关闭失败则记录失败，强制清理从来不计作正常关闭成功。

原有安装后 `scripts/windows-ui-smoke.ps1` 已按当前实际 HWND DPI 请求不同窗口尺寸、核对响应及记录截图；`native_studio_shortcuts_layout_probe` 则在真实 GPUI 窗口内验证拖拽、窄窗口压缩/恢复和快捷键、合成中文标记输入。两者均**没有**实际修改物理屏幕缩放、模拟第二台监视器、或验证实际中文输入法。候选性能记录也只报告本次监视器实际 DPI，不代替真实 Windows 多 DPI、物理输入法或硬件 GPU 检测。

目前本地静态检查 `python scripts/test-windows-candidate-performance-contract.py` 四项通过，验证打包成员、固定 Runtime pin、校验/隔离先于执行、正常关闭及不确定采样标记等约束。当前环境没有 PowerShell 或 Windows 桌面，因此脚本语法/实际 Win32、防火墙、采样和 JSON 证据仍待一次性 Windows 运行器验证；不存在候选版性能实测值。
