# Windows 安全退出与安装交接

> Studio 不会运行 MSI、不启动 Windows Installer、不关闭其他进程，也不会覆盖正在使用的程序。该功能用于帮助用户安全完成手动安装，不是后台自动升级器。

## 操作流程

1. 设置 → 关于与更新，主动检查官方发布，选择并完成 ZIP 或 MSI 下载与完整校验。原打开已校验目录、复制路径仍可用。
2. 在「退出准备检查」中处理未保存文件、待审批及正在运行任务、定时发送、全部连接的 OMP 会话、终端、未发送附件、其他 Studio 窗口以及未完成的后台操作。可断开明确空闲的 OMP 会话（历史保留）。**用户仍须自行确认其他独立 OMP 和 Studio 已退出**，应用不能可靠检测整个系统的外部进程。
3. Windows 用户可在已验证的 Studio 安装文件卡点击「准备已校验安装文件并安全退出」，明确确认后重新核对官方精确路径、大小和 SHA-256。Windows Shell 原生文件定位 API 请求 Explorer 选中完全相同的文件，**不会执行该文件**。如果失败，返回错误，仍可使用手动打开目录或复制路径。
4. 点击「保存工作台并读回验证」。复查安装文件后，通过现有唯一后台保存工作槽，原子保存并从实际配置文件读回逐字节比较。若写入或读回失败、资产改变、保存期间有新数据，不能继续正常退出。不要在这一步操作期间退出程序；应用拒绝此时的关闭请求。已有旧数据及 ZIP/MSI 不被删除。
5. 最后明确点击「正常退出 Studio（不执行安装包）」。再次检查所有阻塞条件（包括输入草稿变化、未保存的编辑、连接的 OMP、未完成作业、其他窗口、保存失败）；只有通过且本次保存证明仍有效才正常移除最后一个窗口。等待应用完全退出后，在 Explorer 双击 MSI，核对 Windows 发布者/签名；或将 ZIP 解压到新目录。不要立即覆盖已有程序。若下载文件在此后被修改，必须重新核验。

## 技术与安全边界

- Windows `SHParseDisplayName` 和 [`SHOpenFolderAndSelectItems`](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-shopenfolderandselectitems) 仅传入重新核验后精确绝对文件路径的 PIDL（非命令行、非 ShellExecute），采用独立工作线程 COM 初始化及配对释放。不会解析任意工具命令或启动 MSI/ZIP。
- 安装交接只使用本次官方发行元数据验证的 Studio Windows MSI/ZIP（不是 Runtime、任意本地文件或 URL）；每次定位和专用保存前重验受控路径、文件大小、SHA-256 和普通文件/目录；复用独立 Runtime 已实现的无跟随链接打开、文件身份复查，Windows 在定位期间持有禁止写入/删除共享的已校验文件句柄。文件系统后续修改无法被已退出应用持续防护。
- 使用现有原子写入（文件 fsync 后发布）以及实际读回比较。硬件掉电、第三方篡改、系统故障不在可保证范围内。设置记忆和会话草稿无须人为重建。
- 不在退出后启动辅助 EXE、脚本或 msiexec：无法对所有独立/跨用户 OMP、Studio 进程、退出与重新启动竞态、UAC 及安装器重启行为作可靠承诺，因此保留最终手动操作以减少损坏风险。普通窗口关闭流程保持原有行为，只有专用退出交接受更严格限制。

## 验收

测试采用临时隔离目录、合成无可执行内容的 MSI 样本和真实原子保存。验证精确文件定位入口拒绝替换路径、错误内容、取消、非 Studio 资产；验证保存结果包含准确的新草稿，错误目标不写入/不被覆盖。Windows CI 另外显式运行仅选中惰性样本的 Shell API 测试，不安装程序；API 成功不等同于用户设备上 Explorer 视觉验收。实际 CI 结果请以工作流记录为准。

### 第七轮实际结果（2027-01-02）

- Final source commit `b3fb036edc95f64fc26801cc8e1c04bfc74c0145`: Linux `cargo fmt --check`、`cargo check --all-targets --locked --offline`、`cargo test --locked --offline guarded_handoff` 均通过（2 项测试，0 失败）。本地使用既有原生 Linux 链接库；没有运行安装包。
- [Windows 实际 CI #53220778550](https://github.com/linzhelan/omp-studio-rust/actions/runs/53220778550) 成功。Windows 格式门禁、全部目标检查、2 项真实文件/原子数据保存测试均通过，包含选中文件期间确实拒绝写入及删除共享的断言。额外独立 Windows Shell 测试使用完全惰性的合成 MSI 文件，实际调用原生选中 API 并成功返回；文件内容未变。没有启动安装器、访问实际账号或用户设备。该 API 实测不代表完整 Windows GPUI 点击流程、Explorer 画面、UAC 安装选项或用户设备已经验收。真实 MSI 的安装升级仍由项目既有独立 Windows 安装验收负责。
