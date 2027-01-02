# 原生 Skills 启用审核

Studio 原生技能管理使用 OMP v19.9.2 原生全局或当前项目的 `skills/` 目录，并将 Studio 已关闭的技能放在同一范围的 `.studio-disabled-skills/` 中。既有本地安装、GitHub 来源记录、暂存更新/备份恢复、SKILL.md 预览与保存、关闭及卸载流程继续保留。

## 如何启用

在「设置 → Skills / 插件」选择全局或当前项目，找到关闭的技能：

1. 点击「检查并审核启用」。只在这次明确操作后，后台检查该目录全部可审核文件，显示实际目录名、作用域、原生技能名（过长时仅显示开头）、文件数量、总字节和 Unix 上有执行权限的文件数量。审核卡紧邻所选行；检查期间可取消审核结果。此时未移动目录、未启动 OMP 或执行技能。
2. 使用既有「预览」核对 SKILL.md，并从原目录自行核对所有附带脚本/文件及来源。指纹及计数不是内容安全认证，不提供恶意指令检测，不会显示任意脚本内容、参数或凭据，不证明目录没有秘密。如果不可信，请取消。
3. 明确点击「确认启用所审核目录」。再次检查同一个 profile、项目、作用域、原目录、目标目录、文件内容和支持的文件属性；变化时拒绝并要求重新审核。确认成功后将完整目录移动到该范围原生 `skills/<目录名>`。不执行任何脚本、不联网、不向模型发送消息。OMP 之后重新发现时可能读取技能指令，Agent 也可能按其权限使用工具，因此不要启用来源或内容不可信的技能。原有运行会话与其他来源的同名技能可能影响实际发现，启用目录不代表当前会话已经加载。关闭、原生插件和官方管理仍是独立流程。

## 检查与边界

- 仅审核选定关闭目录。完整树读取上限是 2,000 个文件/目录条目、64 MiB 文件内容、根目录 SKILL.md 4 MiB。根目录要求可移植的准确名称 `SKILL.md` 和有效原生元数据，`enabled: false` 必须由用户审查并编辑后才能启用。不会自动修改、删除不合规文件。
- 拒绝符号链接、Windows 重解析点、硬链接、特殊文件、不可移植文件名/大小写冲突及已知排除项（如 .env、.ssh、.git 等）而非读取其内容。普通文件的权限和内容在审核摘要中计算；使用 Unix 0777 模式位或 Windows 只读属性，**不**宣称验证 Windows ACL 或脚本能否安全运行。文件打开和读取采用额外的链接、身份、类型与大小检查，原生技能元数据从参与本次摘要的同一 SKILL.md 字节解析。摘要仅存于本次审核的内存，不新增凭据配置。
- 切换作用域或刷新取消旧审核；确认时若项目、profile 或 Runtime 已变化则拒绝；未保存的 SKILL.md 编辑须先处理。后台确认再次绑定源路径、目标路径和完整审核摘要。原生目录移动使用现有 OS 不覆盖操作（Windows MoveFileExW 不替换、Linux renameat2 RENAME_NOREPLACE、macOS renamex_np RENAME_EXCL），即使目标是空目录或在检查后出现也不覆盖，文件系统不支持时拒绝。其他同名目录与其他范围定义不修改。
- 之前由“审核后启用”立即改目录的内部路径已经拒绝所有未审核启用；仍允许关闭已经启用的技能。旧版 GitHub 来源摘要兼容；不改变来源记录或凭据数据库。
- 未持有跨进程整棵目录锁；无法保证在其他本地进程恰好于最后核对与移动间修改文件，或恶意替换祖先目录时隔离竞态。仅用于本地明确审核的技能；不能作为系统级沙箱、恶意代码检测、供应链签名或文件权限全面审计。已知排除项不是所有可能含秘密的文件。拒绝后请自行检查原生目录，不要为通过审核而随意删除资料。

## 实际验证

精确格式化源码 `48235dbf5bb7d0497df8f19609162c6abb14ef26`，树 `0faaa4e44d7e510473785138822c3e90d0387e77`；[Windows / Linux 分支专用 CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53273457094) 两平台全部成功。此次未推送 main 或发布版本。实际运行 `cargo fmt --check`、`cargo check --all-targets --locked`、`cargo clippy --all-targets --locked`、`cargo test --locked`、`cargo build --release --locked`。

| 平台 | 全部 Cargo 检查 | 普通测试 | 实际原生 GPUI handler fixture | Release 构建 |
| --- | --- | ---: | ---: | ---: |
| Linux [Job 164979391251](https://github.com/linzhelan/omp-studio-rust/actions/runs/53273457094/job/164979391251) | 通过 | 234 通过、28 忽略、0 失败 | 1 通过（5.41 秒） | 通过（71 秒） |
| Windows [Job 164979391761](https://github.com/linzhelan/omp-studio-rust/actions/runs/53273457094/job/164979391761) | 通过 | 222 通过、26 忽略、0 失败 | 1 通过（4.50 秒） | 通过（78 秒） |

- `skill_activation_review_requires_exact_tree_and_source_and_preserves_collisions`：未经审核的直接启用被拒绝；审核不移动目录、显示实际原生命令别名；伴随文件或 SKILL.md 名称改变后旧审核拒绝；其他项目即使同名同内容也不能替代所审核目录；目标已有内容或为空目录均不覆盖；明确新审核后移动成功，既有关闭操作仍可用。
- `skill_activation_rejects_excluded_and_hardlinked_files`：已知排除项和实际硬链接在两平台均被拒绝；Unix 还验证实际符号链接。清理这些**合成测试文件**后的审核成功，未实际启用。
- `settings::skill_activation_native_tests::actual_native_skill_activation_review`：启动真实 GPUI Studio 窗口，进入 Skills 设置，调用实际页面按钮的审核、取消与确认处理函数，并等待真实后台文件操作。项目和全局具有独立同名合成目录；检验首次审核不移动目录、切换作用域和取消作废审核、修改 companion.sh 或 SKILL.md 后旧审核失败、目标碰撞保留无关文件、刷新并明确重新确认后实际移动，所有原内容与全局同名目录保留。Runtime 路径刻意不存在、更新关闭，没有 Agent、账号数据库、真实用户凭据、外部请求或第三方技能下载/执行。此为实际原生桌面处理函数验收，并非物理鼠标、屏幕缩放、技能运行或实网验证；未生成截图。
- macOS 使用相同 Rust 条件编译接口；锁定的 [libc 0.2.192 源码](https://github.com/rust-lang/libc/blob/0.2.192/src/unix/bsd/apple/mod.rs) 确认 `renamex_np` / `RENAME_EXCL` API，未实际运行 macOS 构建或移动测试。
