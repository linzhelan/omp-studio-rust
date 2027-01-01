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
- 本轮独立分支当前尚未跑完整 GPUI 无 Git 桌面交互或 Windows 实机；不将此测试宣称为最终 Windows 验收。
