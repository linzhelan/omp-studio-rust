# 实际 bundled PE 到 Rust 严格 adapter 的专用托管验证准备

## 现状：尚未批准 artifact，尚未运行正向 bundled E2E

Phase9 禁用 adapter 完整 Studio [托管 CI run 53227434540](https://github.com/linzhelan/omp-studio-rust/actions/runs/53227434540) Linux/Windows 均已通过：Windows 实际 Studio 测试目标与两个 production gate 测试通过；Linux fmt、两个 gate 测试与两个真实本地合成进程测试通过。此处不会把这些 synthetic capability tests 当作真实 OS vault 或 bundled runtime 证明。

后续 OMP 实验产物已经实现正向 `auth studio-strict-status --require-encryption` 和 `ready.studioStrict` 协议。先前两轮实际打包正向测试虽然贯通 status、ready、SSE、文件审批和 vault loss，但关闭的本地 proxy 记录到外联尝试，`windows-positive` / `linux-positive` 最终失败；不能认可失败的 artifact 作为实际运行或适配器验证前提。本分支只提前写好受控 E2E，**没有填写测试 artifact pin，也没有自动启动该 E2E workflow**，等上游实际 packaged 正向验证（包括零外联尝试、精确 stdout/stderr capability marker）成功后再由维护者绑定确切 run/job/commit/asset digest。完全不改生产 pin `None`、没有 GUI 录入或发布包。

## Adapter E2E 的范围

- `src/rpc/strict_runtime.rs` 中的 test-only route 仅在 `cfg(all(test,windows))` 存在。必须是明确标明的 GitHub-hosted disposable runner，生成两个非秘密 localhost 模型/配置文件，`create_new`，固定 SHA-256 后允许这两个确切 fixture 文件；每次动作复核完整字节摘要。项目 dotenv、其它配置覆盖或未知文件名继续拒绝；正式 build 无此 field、写入、例外或 proxy injection。
- `src/rpc/strict_runtime_tests.rs` 中的 `actual_bundled_windows_adapter_read_write_and_vault_loss` 是 ignored hosted-only 实际 Rust adapter 测试。使用准确测试产物字节 pin（不批准 signed/lifecycle flags），实际 fresh bootstrap、状态核验、明确合成密钥录入、严格 import stdin、真实 ready/get_state、原生 SSE 文本、read/write 一次审批、deny 不写入、loss 在批准前删除 synthetic vault master 导致 write 拒绝与后续模型请求拒绝。没有用假 RPC ready 替代真实进程。
- `scripts/strict-adapter-bundled-hosted.ts` 不可在用户电脑或 self-hosted runner 使用。必须 `RUNNER_ENVIRONMENT=github-hosted`、`GITHUB_ACTIONS=true`、Windows、明确 disposable probe 标记；artifact 和 evidence 必须在 runner temp，实际 Studio 测试二进制及跟踪的测试 pin 在本 checkout，artifact 字节 SHA/大小、workflow run/commit、patch/upstream/Bun build evidence 全核验。未接受的 manifest、路径或 fingerprint 拒绝。
- 已核验的实验测试二进制可在全新临时 runner 中，以独立 provision profile、sterile HOME 和 stdin `auth key -` 初始化随机**合成** master；真实全局 OMP 测试槽必须在写之前确实为空，不能读取/改写/恢复任何非本次拥有的值。只在该已销毁 runner 中使用实际 Windows Credential Manager；最后只删除与本次随机 master 完全匹配的 owned slot，绝不删除未知值。Rust adapter 不读取 master，不将密钥放到环境或 argv，假模型 key 仅在测试源、stdin 和本地 fake server 存在。
- 真实 localhost SSE fixture 验证准确 model、Bearer 合成值、read/write tools、每条明确请求恰好一次、deny/失效无目标文件、后续拒绝；所有非 localhost HTTP proxy 请求均拒绝并计数，任何一次都使 test 失败。检查专用 fixture 文件确实不含 synthetic key/master。代理拒绝是测试验证手段，不是 OS 硬网络沙箱。
- Windows GNU `cargo check --all-targets` 小型真实 adapter / FrameDecoder harness 已通过上述 Windows-only 测试源码 typecheck；`cargo fmt --check`、`git diff --check` 通过。**没有运行 bundled test 或访问真实用户 vault，真实 positive 等待上游 egress 修复。**

## 接受测试产物之后（仅托管 runner）

维护者需在已确认成功的 upstream packaged run 中确认同一 artifact fingerprint，跟踪测试专用 evidence pin（包含 `sha`、`size`、`workflow`、`commit`、`patch`、`upstream`、`positiveJob` 七字段），加载确切 GitHub Actions artifact，不使用 latest、外部镜像或普通官方 Runtime。核验此 positiveJob 实际结论和日志。以 `cargo test --no-run --locked` 构建 Studio 测试二进制，并在全新限定 GitHub-hosted Windows workflow 上调用：

```powershell
# Hosted disposable Windows runner ONLY; no invocation on a normal Windows machine.
$env:STUDIO_DISPOSABLE_HOSTED_PROBE = '1'
bun --no-env-file scripts/strict-adapter-bundled-hosted.ts <exact-experimental-PE> <build-evidence.json> <Studio-test-exe> <tracked-test-only-positive-pin.json>
```

测试 artifact 的 hash 仅是本次测试用可信来源绑定，仍非已签名/认可的正式 package pin。正式 GUI、现有普通配置/CLI、用户凭据迁移、严格会话恢复的发布门禁仍关闭。
