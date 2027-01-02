# 专用实验运行时验证安装界面

独立严格凭据配置原型现采用 [已公开实验发行](https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase11) 的已审核 Windows x64 固定安装 pin。此发行未签名；固定 SHA-256 核验不是代码签名或永久安全证明。保持 adapter 的 GUI_ENABLE 与独立 GUI_RELEASE_APPROVED 关闭，严格密钥录入和会话不对正式用户开放。普通 OMP 与主程序更新完全独立；Linux 等非审核平台显示不可用。

## 用户主动的安装准备

- 设置 → Runtime / 账号 → 凭据安全中，只有 `reviewed_runtime_release` 返回已审核 Windows x64 资产时才显示独立安装入口。窗口列出准确发行标签、文件名、大小（字节及 MiB）、SHA-256、源提交；没有任意执行路径、自动下载、调低系统安全提示或开发环境安装指令。
- 点击检查，后台只读检查专用目录实际文件身份。状态区分缺失、固定摘要已核验、路径/文件拒绝。缺失才能选择安装源文件；对于拒绝或不匹配的现有文件，不自动覆盖、删除、移动或回退。
- 用户可以主动打开固定官方实验发行页自行下载，再通过原生文件选择器选择已下载 EXE。独立确认展示本地选择文件及专用目标，不将用户文件名当作身份依据；只有明确确认后才调用 adapter 后台 `Manager::install_verified`。原生选择器不可用则没有选择和写入，不提供任意路径执行替代。
- 安装 adapter 已核验专用文件大小和 SHA，原子/安全复制至 `strict-managed-v1/runtime/omp-windows-x64.exe`；已有完全匹配资产仅报告已存在，不执行或改动原文件。GUI 在 adapter 返回后再次只读 `installed_state`，失败或未确认不自动重试。整个安装不启动任何 OMP/模型，不读取或触碰密钥与 OS vault，不更改普通 Studio Runtime 设置。
- 只有实际已核验安装 **且** 两个正式 GUI 门槛以后经审核开启，才出现继续审核专用模型和凭据的入口。此入口依旧要求选定的本地项目，且随后 adapter 重新验证固定运行时、精确路线、独立 profile、严格状态/现有 OS vault，才允许独占遮罩录入。当前阶段用户不能通过成功安装自行解锁密钥 UI；不承诺尚未完成的新用户每 profile vault 初始化。

## 验证状态

在独立 Linux GPUI 源码与 target 中已实际通过 `cargo fmt --check`、`cargo check --all-targets --locked --offline`、新增 1 条安装阶段选择门控测试、原有 2 条严格 GUI 状态/输入测试。固定 Windows 发行安装的实际 adapter 端到端测试另在独立 hosted Windows 分支；本地 Linux 不允许生产安装，尚未在此阶段声称 Windows 实际 GUI 安装/真实 OS vault 输入通过。此前真实 Linux 合成 GPUI 完整遮罩录入证据见 [原型报告](STRICT-GUI-PROTOTYPE.md)。生产 GUI 保持关闭。
