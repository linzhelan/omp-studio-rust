# Phase12 设计：首次使用即具备独立 OS vault，不触及普通 OMP

**这是独立后续协议设计，不是 Phase11 已实现能力。** Phase11 实验 runtime 和 host pin 已经验证专用 profile 的严格 status/import/approved-file RPC，但只支持已有 stock OS master（不能自己创建）。普通用户没有该槽时 Phase11 必须 fail closed；不应要求用户把 master 放到文件、环境变量或命令行，也不应为了获得一个槽去暗中触发普通 OMP `auth key`。Phase11 保持不变。Phase12 需要新的 runtime source、实际 hosted bundle proof、实际 host E2E、单独发布与 pin 审核。无 Phase12 proof 不启用。

## 1. 明确 opt-in 与身份

用户选择“创建新的专用严格配置”后，宿主生成与 Phase11 相同的强随机 64 lowercase hex public profile ID；review 显示本地项目、严格 endpoint、选定 provider/model、model context/output limits 和新的**独立 OS 凭据槽**。提示本次会在系统凭据库中创建随机加密 master，不改普通 OMP；master 由 runtime CSPRNG 生成，用户无需输入。确认是一次性 `BootstrapReview`；取消在任何创建前生效。后台 worker 不通过聊天/一般 InputState/日志保存密钥。

v2 新独立 runtime 中唯一严格 slot：`{service:'sh.omp.studio.strict',name:'profile-v2:'+id}`；既有 stock slot service/name 从未用于任何 marked strict v2 操作。通过 fingerprint 区别 v1/v2 实验 二进制，**不**通过缺少 env 选择 stock/global 回退。普通 OMP 不变。现有专用 profile 如有记录，以其明确 manifest release/hash/schema 决定允许的 runtime/协议，不能把 v1 DB copy/relabel 成 v2。新建/恢复分别 review，同一个已核验 profile ID+project+endpoint 对应的 exact runtime，不自动迁移、重复 import 或复用失败 ID。

宿主 layout：`<studio-home>/strict-managed-v1/profiles/<id>/agent`（实际 PI_CODING_AGENT_DIR），owner root/profile/agent canonical；host `studio.lock` held through whole profile lifecycle。Native 需要验证 agent leaf、parent 与 ID、无 reparse/symlink/overlay、agent 尚未初始化，使用独立 sibling reservation lock，不能与 host lock 误判冲突。v2 marker 与 sealed database challenge 要验证 id+protocol+dedicated slot scope；任何旧 v1 DB、错误 slot、错误 project/identity 都拒绝。

## 2. Exact argv/status/ready

Native fresh bootstrap（marker env ABSENT, no stdin）：

```text
omp auth bootstrap --require-encryption --studio-strict-id <id> --create-dedicated-vault
```

要求全新空 agent dir，exclusive durable reservation 同一 ID，明确检查两个时点 slot absent，runtime cryptographic random 32 bytes，写入唯一新 slot，读回验证，再使用该 key 初始化 sealed DB challenge；Bun.secrets.set 是 upsert 不是原子 CAS；唯一随机 ID + native/host exclusive file lock 对 cooperating processes 避免竞争，不声称阻挡恶意 same-user 进程。遇到存在值、vault unavailable/throw、可疑 marker/path、竞争、无法 readback、初始化不完整，拒绝并不暴露值。成功 stdout empty, stderr exact `Fresh dedicated encrypted-ready credential database and OS vault slot initialized; no stock vault key was changed.\n`。不能让用户在 bootstrap 结果不明的情况下录入 key。

既有 v2 专用 profile status/import/RPC env 仅 profile ID marker（跟随同一 verified runtime；env_clear/strict sterilization unchanged）：
`OMP_STUDIO_STRICT_PROFILE_ID=<id>`，`PI_CODING_AGENT_DIR=<canonical dedicated agent>`。

`auth studio-strict-status --require-encryption` closed stdin、bounded exact one JSON line、stderr empty：
```json
{"type":"studio_strict_status","capabilityVersion":2,"profileId":"<id>","status":"ready_for_encrypted_import","keyStorage":"dedicated_os_vault_verified","capabilities":{"strictImport":true,"rpcModes":["readonly_text","approved_file_read_write"]}}
```
Native 检查 exact physical DB marker/challenge/schema/slot identity/live key；ready 不要求已录入模型 key。Rust v2 pin 必须精确接受 v2 status，不允许在 v2 失败后再试 v1 status/import。已有 import protocol `auth import --require-encryption -` bounded JSON stdin only，v2 成功 marker 与 v1 相同（必须先有 v2 status 和 pin）。每次 import/read/write/prompt/approve 都重新核验 scoped vault; `ready.studioStrict` 必须 capabilityVersion:2、keyStorage:dedicated_os_vault_verified、profileId、mode、provider/model/sessionId、activeTools 精确匹配 actual `get_state`。不开放 shell/MCP/extension/slash/ordinary runtime fallback。

## 3. 失败与不确定结果

Vault absent 且 OS 可用才允许新 bootstrap；错误／不可读／已有专用槽均不允许自动覆盖。后端不能安全区分 absent 与 unavailable 时，写后 readback/sealed challenge 任何错误即不确认，绝不放宽。确认失败或进程 EOF/kill/timeout 可能已写入专用 vault slot 或不完整 DB，保留目录与 identity、明确展示“结果未确认，未采集密钥”，不重试相同 ID、不创建下一 profile（直到新的用户明示 review）、不自动删除（可能是已有有效槽）。不删除未知 OS 槽，不执行 stock key rotation，不自动从已有 v1/普通 DB 导入任何 material。显式删除/清理 orphan 必须另行设计与验证，不属于本阶段。

## 4. 验收（必须真实运行）

1. Native actual Windows bundled PE 在明确 disposable hosted Windows runner 中使用独立随机 profile IDs；先确认没有本次专用槽，无需写 stock slot。Bootstrap 后实测 scoped slot 确实创建，v2 status/ready exact schema，stock slot 未被使用/修改；两个 fresh profiles slot 独立，错 ID、旧 v1 challenge、复制 DB 到另一 ID、已存在槽、重试同 ID、路径 reparse/overlay，全部拒绝。两条 profile 加密 master 字节必须不同，测试只比较不输出。不读任何真实用户 vault。OS slot unavailable/changed/remove/revoke 后 status/import/prompt/pending write 必须拒绝。
2. Native hosted Linux 仅 runner temp 独立 D-Bus Secret Service/gnome-keyring session，不能借用户 D-Bus；独立正向/失效试验，不因 Linux native proof 就启用 Linux 宿主功能。
3. Fixture 内唯一 fake model endpoint localhost OpenAI-compatible，精确 key/header、真实 SSE、读/写逐次 approval+deny、vault loss 导致批准中的写入和下一 inference 拒绝，0 外部 proxy 尝试、无明文 synthetic key/master in DB/config/log/argv/env。测试 wrapper 只清理本次随机创建且已验证拥有的 synthetic slots，绝不删除未知值。
4. Native packaged proof 完整绿色后，再用 exact artifact/approved provenance 的 Windows Rust adapter worker 实际 `Manager::install_verified`、native v2 bootstrap、不需要预置 stock master、typed status、masked secret input、approved read/write/session close/reopen (新 UUID，原历史不伪造)、vault unavailable and close/abort. UI 使用实际 adapter fixture，确认、取消、错误状态、明确单次批准，未开放真实用户 credentials 前通过独立真实 UI smoke。
5. Phase11 已发布实验 runtime 与 stock binary/profile 不覆盖、普通 workflow 无变化；Phase12 使用独立 tag、hash/size/source/promotion records。未来只有经审核的 v2 exact release metadata 可供 explicit install，实际 integrated GUI lifecycle 再决定 launch/key gate，unsigned experimental artifact 明确告知；无硬网络/OS 同用户 isolation 宣称。

当前阶段仅协议设计；native agent 实现与 actual hosted evidence 尚未完成。

## 宿主协议兼容源码（仍无 v2 pin）

`VaultProtocol` private pin-bound enum 固定 v1 / v2 capabilityVersion、keyStorage、bootstrap args/exact success marker；v1 原来 manifest schema2，新 v2 schema3，reopen 必须同时核验 schema/release/source/hash/profile ID/project/selection/route。Native ready marker 依实际 verified pin 校验 exact version/storage，不允许自动 fallback。 `BootstrapReview::creates_dedicated_vault()` 供 future GUI 在用户确认前明确说明新专用槽，`Selection` getters 用于明确显示 provider/model。现有 production reviewed pin 仍 v1、GUI_ENABLE=false，**没有任何 v2 accepted artifact pin**。本地真实 adapter + FrameDecoder harness：7 常规 tests 和 3 explicit synthetic process tests 通过；后者新增 fake v2 fixture 验证 exact bootstrap flag、schema3、wrong-v1 status/ready/manifest 全拒绝、真实 fake native subprocess receive exact approval-deny + 没有写文件。Windows GNU all-targets typecheck、fmt passed。这些 synthetic tests 并不证明实际 OS vault 或 native v2 bundle。Native v2 positive and actual packaged host E2E still required.

## 待 actual packaged proof 的 v2 host fixture

预备 `strict-adapter-bundled-v2-hosted.ts` 与 branch-only workflow `strict-dedicated-v2-adapter-e2e.yml`，仅确切 disposable hosted Windows runner。没有 `verified-v2-test-artifact.json` pin 则 gate 明确拒绝且不触发 fixture。待 **native Windows + Linux positive** 完整 green 后才可填确切 source/workflow/job/artifact/ZIP digest/manifest fingerprint/protocol2/patchMarkers18，download immutable artifact，不采用 v1/stock/latest。Hosted Rust test `actual_bundled_windows_dedicated_v2_adapter_read_write_and_vault_loss` ignored，仅 test-only pin。先确认 stock slot absent，不执行 stock auth key。Rust plan_fresh 的 public ID 通过 loopback fixture 控制请求注册、确认新专属槽 absent；native bootstrap 唯一生成 master，后续 fixture 仅核验 owned exact 32-byte canonical base64 两次 readback（不经 HTTP/argv/env 传 key）、stock slot untouched 再继续 import。Vault loss 控制请求只删除本次已确认拥有的 synthetic slot，未知/不确认 slot 不操作、保留至 runner disposal；test 与 wrapper output/fixture scan 拦截 synthetic key/master；仍要求真实 SSE & approval-deny / loss 和零外部 proxy。Windows target typecheck + Bun bundler parse passed；未实际运行，等待原生 Phase12 CI 完整 green。

## 早期 v2 exact native artifact + Windows actual adapter 验证通过，发布仍暂停

Native [run53232535900](https://github.com/linzhelan/omp-studio-rust/actions/runs/53232535900) 源码 1462b483a6d66cf4ea1d7181432f94f0c332732d，实际 Windows-positive164849601746、Linux-positive164849141564 全绿。两条独立 native 创建专用 OS slot、stock untouched，occupied/malformed/copy foreign DB refusal，真实 status/ready/SSE/approved file/restart/loss，0 discovery/unrelated egress。Actual Windows PE 394667520 bytes SHA26a611534947277298b8cfe0dbd6d60a31c799696ad843d5f4bc8de7e93b2621，experimental hosted artifact18439062348 archive SHA4310ca54db4dc25a266148f717c1f820362f39fc881125a786022d4cd59d0386（未签名、仅测试）。

Actual Windows host [run53233004039 / job164850205093](https://github.com/linzhelan/omp-studio-rust/actions/runs/53233004039/job/164850205093) 已绿色，tested source `4bf6d84a440b709075039a70410753be500e583a`。确切 archive SHA 校验通过，完整 Studio Rust test target，6 ordinary passed，2 hosted-only ignored；v2 actual 1 passed（134.35s）。本次没有 stock OS master provision，真实 native 创建唯一独立 vault slot，fixture exact canonical base64 readback，actual strict bootstrap/status、encrypted import、ready/profile/session/tools、SSE、read/write single approval、deny、vault loss pending write 和下一 inference 拒绝；没有持久化 synthetic credentials，zero external proxy。Logs artifact18438879850 archive SHA2e4e3ad3126aaa3315522de0a1c155f9fe9d1d12973b4219c93ca2b882b9b79d（临时证据）。

**不能将该证明视为允许公开 v2 runtime 或 GUI 启用。** 随后 standalone runtime route/configuration audit 需要额外核验 per-model override 和替代 transport（正常 Studio host 已用固定 route 文件 hash 约束自身写入）；维护者暂停 v2 promotion，等待 native hardening、具体负向 fixture 和新 exact native+host packaged E2E。上述 proof 只适用于该旧 exact artifact，不自动转移到新 runtime；生产 v2 pin 仍缺失，GUI_ENABLE 仍 false。
