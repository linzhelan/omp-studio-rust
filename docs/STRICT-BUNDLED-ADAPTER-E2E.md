# 实际 bundled PE 到 Rust 严格 adapter 的专用托管验证

## 早期准备阶段（历史记录；最终验收见下方）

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

## Phase11 显式 endpoint 与自动验收门禁

已将宿主改为 Phase11 runtime 所需的明确 OpenAI-completions base URL/model（见 [专用 adapter](STRICT-MANAGED-ADAPTER.md)），严格检查实际 state API 与精确规范化 URL。host-owned route 文件由实际 managed 代码生成，测试 fixture 不再额外放宽模型/配置 overlay。production pin 永远保持 None，未接 GUI。

`strict-bundled-adapter-e2e.yml` 已准备：仅独立 `phase11-strict-adapter-e2e` 分支的测试 pin 文件变更或手动触发。缺少 pin 直接失败，不访问 fixture vault。正式测试 pin 必须在实际同 run Windows-positive 与 Linux-positive 均成功后才填入，并严格验证 CI run 完整绿色、commit/branch、双方 positive job ID 和 artifact ID/name/ZIP digest/未过期，随后精确下载并校验实际 PE fingerprint、manifest 及 patch/upstream provenance。pin 的 12 字段：`sha,size,workflow,commit,patch,upstream,positiveJob,linuxPositiveJob,artifactId,artifactDigest,artifactName,branch`；仅是本次测试使用的未签名实验 artifact 来源，不是正式签名发布 pin。

Actual Windows Studio 测试目标通过 cargo `--locked` 构建，先验证 3 个常规 gate/endpoint tests，再执行真实 hosted vault 子进程。没有真实用户凭据访问或发布动作。

### Phase11 实际 native packaged 正向通过，开始宿主测试

已独立核验 [run 53229361748](https://github.com/linzhelan/omp-studio-rust/actions/runs/53229361748)，源码提交 `798ec2505c4da92381bef82c838e3a9551330c8e`，Windows [positive job](https://github.com/linzhelan/omp-studio-rust/actions/runs/53229361748/job/164839645258)、Linux [positive job](https://github.com/linzhelan/omp-studio-rust/actions/runs/53229361748/job/164839228542) 及完整 run 均成功。真实 Windows PE 和 Linux ELF 测试报告六次显式 localhost POST、零其它 proxy 尝试/模型目录发现请求、精确 status/CLI markers、原生单次文件审批、history 与 vault 失效；新会话 journal parent 已存在、文件自身尚未创建。Windows 测试 PE 394653184 字节 SHA-256 `d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42`，实验 artifact ID 18437862014。已在 `experiments/strict-adapter/verified-test-artifact.json` 固定**本次仅测试**来源（含 exact archive SHA 与两侧正向 job），触发宿主端到端独立运行。此 unsigned experimental CI artifact 不声称已签名，也未更改生产 pin。是否通过 Rust 实际 bundled adapter 须以新 workflow 结果为准。

### Phase11 Windows Rust adapter + bundled PE：实际通过

[独立 hosted Windows run 53230014323 / job 164840638540](https://github.com/linzhelan/omp-studio-rust/actions/runs/53230014323/job/164840638540) 完整绿色。测试 source commit `8f3e0c4efdf6b10811bfd53a4070029ddd67c154`。GitHub 下载的 exact upstream artifact archive SHA-256 `fed471a05750a4e0c93030c13c9b6f50013c462503b6fe442f36903d4f654574`，实际 PE byte fingerprint 同上；不是替换后的模拟进程。真实 Windows Studio 测试二进制编译成功，3 个 gate/endpoint 常规测试通过，1 个 hosted-only test 分开实际执行并通过（139.20 s）。实际 OS Credential Manager 为空时才初始化本次随机 synthetic master，执行 bootstrap/status、encrypted import、ready/profile/session/tools、localhost SSE、read/write 逐次批准和拒绝；撤销本次拥有的 OS vault master 后，等待中的文件写入和后续 inference 均拒绝。假 key 未明文持久化，fixture 无错误/额外模型请求、无 blocked external proxy 尝试。Bun wrapper 结束时输出 `BUNDLED ADAPTER E2E VERIFIED: real Windows PE, strict managed Rust adapter, SSE, read/write single approvals, deny, vault loss and no persisted synthetic key.` 历史测试日志 artifact ID 18438081929，archive SHA-256 `7237d647548d08b79aefc90f8716707073b3809e04a003f81bb352cc618ec926`（临时 CI artifact，非永久发布）。

此结果验证实际 Windows 宿主 adapter 链路，而不是生产安全认证：没有实际用户密钥、没有真实模型费用、未试验在用户电脑上运行、未审核可信签名分发、未接正式 GUI、未启用 production pin，也未测试 Linux 上同一 Rust adapter + bundled ELF 的完整 OS vault 工作流。实验 PE 本身未签名；仅精确测试构建来源和 fingerprint 已验证。生产 `approved_release()` 仍没有批准任何 pin。
