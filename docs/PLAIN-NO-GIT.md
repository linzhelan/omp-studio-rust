# 普通目录快照不要求预装 Git（第六轮）

## 安全边界
- 正常 Git 可执行文件存在时，仍要求原来的真实 `rev-parse` 结果，绝不把损坏、权限不足、超时或非仓库根目录当成普通目录。
- 仅当尝试启动 Git 返回操作系统明确的 NotFound 时，使用严格文件系统证明：canonical 根、所有祖先无 .git（含损坏标记）、拒绝可疑裸库 metadata（含缺 HEAD 的 objects + refs/config 特征）、拒绝根目录和所有嵌套仓库。任何权限/不确定路径等错误仍失败关闭；原有目录身份、ignore、链接/硬链接、凭据排除、限额和恢复检查不变。
- Git 仓库仍须使用 Git 枚举工作树；普通目录可在没有 Git 的新机器上记录和恢复受支持文本。
- 快照所有文本差异改由 Rust `similar` 2.7.0（Cargo.lock pinned registry checksum）计算，不再把快照文本额外写到临时文件给 Git 进程。LF 行边界、CRLF和末尾无换行符标记均保留；单文件合计 150,000 行/750 ms、整次统计 8 s 上限，超时拒绝展示近似统计，恢复始终使用完整已验证快照，不凭 Diff 推断可恢复性。

## 实际验证（Linux）
- cargo fmt --check、cargo check --all-targets --locked --offline 均通过。
- `cargo test --locked --offline timeline::snapshot::tests -- --nocapture`：**15 passed / 0 failed**。
- 实际通过子进程运行生产快照/审查/恢复入口，PATH 为隔离空目录，明确核验启动 Git 返回 NotFound。对修改、新增、删除真实磁盘文件计算 +2/-2、读取带正确增删行的 patch、恢复全部三文件并得到真实 backup，排除 .env；恢复后内容逐字节核验。实际缺 Git 环境中，损坏 .git、可疑裸库 objects/refs、嵌套仓库均拒绝。
- CRLF、末尾无换行符、差异上限及已经超时的结果拒绝测试通过；旧 Git 与普通项目全部 12 项快照回归通过。
- 新 Rust 差异依赖 similar 2.7.0 的实际 Apache-2.0 许可随 Windows MSI 和 ZIP 一起交付（LICENSE-SIMILAR），不修改 Studio / OMP 原有许可证。
- 本轮独立分支当前尚未跑完整 GPUI 无 Git 桌面交互或 Windows 实机；不将此测试宣称为最终 Windows 验收。

### 第六轮综合 GUI 实测

新的 Linux GPUI debug 综合源码（远端集成 5143e2e3f7255c53b69c90f241ab1451be8a84c3）中，实际 Studio 进程 PATH 指向仅含 shell 和基本工具的隔离目录，确认没有 Git；空白本地 profile、真实官方 OMP 19.9.2（已核验 SHA）及 localhost 受控模型。开启代码快照、工具模式每次询问，真实点击发送 SMOKE_WRITE → [原生单次写入批准](screenshots/phase6-no-git/approval.png) → OMP 实际创建 37 字节 written.txt → 点击本轮代码快照，[原生 Rust 行级左右差异 +1/-0](screenshots/phase6-no-git/diff.png) → [再次确认恢复](screenshots/phase6-no-git/confirm.png) → [恢复完成](screenshots/phase6-no-git/restored.png)。真实 written.txt 已删除，原 fixture.txt 和 .env 字节内容不变，snapshot-recovery 251 字节实际备份包含写入文本、且没有合成敏感 .env 内容；普通快照文件同样不含该内容。原生窗口正常关闭。测试没有真实账号或付费模型。Windows 实机无 Git 桌面流程仍需独立验证。
