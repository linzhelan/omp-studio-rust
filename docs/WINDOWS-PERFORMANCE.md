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
