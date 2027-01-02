# Verified Phase16 exact literal edit candidate (not released)

This is evidence for the exact tested source, not a new binary pin, release, or production gate. The branch `phase16-strict-literal-edit` is independent of the published Phase14 runtime and the verified Phase15 candidate.

## Exact provenance

- Tested source commit: `02dba12f3f2f0b68cd6117656a1aaf54a62c3f14`; tree `8fe66a883fd138186e8450c5e094fe59c379a370`.
- Verified parent: Phase15 `35c4929bea95b7b986f327e256afdd0ac83c70d4`, tree `e37b8c18c5ed7748cec5cb00bd7f0e179256d0a0`; run [53266591296](https://github.com/linzhelan/omp-studio-rust/actions/runs/53266591296).
- Pinned OMP source `7b1cdd452dae9650787ed1a42058ea1ee646d643`; Bun 1.5.0; locked public dependencies SHA-256 `abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf`; exact candidate patch SHA-256 `bdc7c5e90d59da8866481b0fbe64fb0efeaf84e053cb93ff6bbc0f6fe6dc9e12`; compiled markers **26**.
- Exact hosted run [53268130507](https://github.com/linzhelan/omp-studio-rust/actions/runs/53268130507): **all five jobs success**. Both actual bundled programs ran through private synthetic OS credential vault and local loopback SSE, not a real provider/account.

| Job | Result |
| --- | --- |
| cross-build 164962219258 | Windows unsigned PE build + native payload fingerprint |
| linux-build 164962219453 | Linux ELF build, both package typechecks, 54 pass / 0 fail / 3502 assertions |
| windows-native 164962631612 | Both package typechecks, 54 pass / 0 fail / 3507 assertions; native Windows credential probe 1 pass / 0 fail / 16 assertions |
| linux-positive 164962780014 | Actual v2 and v3 bundled ELF RPC, exact read and edit SHA, complete immutable approval review, all listed refusals and synthetic vault loss |
| windows-positive 164963240777 | Same actual bundled PE positive proof |

Both positive logs independently print the exact BOM transport metadata `escapedReadEnvelope:true,rawExact:true,shaExact:true`, Phase15 path proof, and Phase16 native exact edit proof: separate v3 attestation, full immutable review, exact BOM/CRLF bytes and before/after SHA, stale/absent/overlap/style/deny/broad/cancel/ignored/hardlink/missing/vault-loss refused. They also prove prior v2 approved read/write/session reconnect, public route-secret refusal, configured endpoint-only transport, redirect/key-echo/injection denial, one empty completion and no replay, no shell or MCP, stock and unrelated disposable vaults untouched and no synthetic secret in persisted fixture. Source regression additionally covers changed arguments, no-op, invalid UTF-8/size/shape, post-approval external change, and denial outside explicit v3 mode.

## Ephemeral unsigned CI artifacts (not public releases)

These artifacts are temporary hosted CI downloads; do not distribute them, install them as production defaults, or substitute unrelated artifacts. Exact bytes and manifest must be checked against the verified tested commit and run.

| Field | Windows | Linux |
| --- | --- | --- |
| CI artifact ID | 18453721486 | 18453511700 |
| Artifact name | experimental-phase16-strict-edit-omp-windows-x64-no-release | experimental-phase16-strict-edit-omp-linux-x64-no-release |
| Artifact archive SHA256 | 30ca6948452f0406e817b8db79e2ab0bb4c95e6f40aaaaf127858831b0709f68 | 961e465e8aef0a998fe944916b72f0adcb18abf9e415f296ec7d1f6170bcbe67 |
| Executable name | omp-windows-x64.exe | omp-linux-x64 |
| Evidence name | windows-bundle-evidence.json | linux-bundle-evidence.json |
| Architecture | PE32+ x86-64 | ELF x86-64 |
| Executable bytes | 394760704 | 394299920 |
| Executable SHA256 | f0be8d515d5592e42daf08dccb9af05631ab8110ead3360ca3875ebd3864cc36 | 7d3cdedd5bab793678f7541c4e36e23fe2b4cc5f617c2985e9386151275a5aa3 |
| Native addon SHA256 | 08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f | 2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b |
| Embedded native frame SHA256 | 1f65e1ac28142304004f638e7a6b2681e1bea521427514653a1d82fe9fa1ed4f | 48c28e5b0203a2535f536d026fb87b1ee6fef9a7129b3c3a600093d753231b10 |
| Embedded frame bytes | 58517784 | 59496824 |
| Compiler template SHA256 | 19c7f6a954e07af88d7bd7dbdbef6fc8f77a361a2dbd0d11d96f45cb45d0734e | 323303f7f3d43ff465f76d452a6a3a4a95c1493f76a4441b3f819f9a4e197f63 |

## Minimum experimental host contract

Start with the same dedicated profile and isolated environment as v2 (`PI_CODING_AGENT_DIR`, `OMP_STUDIO_STRICT_PROFILE_ID`, canonical selected project cwd; no ambient profile selectors). Launch:

```
--mode rpc-ui --tools read,write,strict_edit --approval-mode always-ask --session-id <lowercase-uuid> --no-tools --untrusted-project --no-extensions --no-skills --no-rules --no-context-files --no-lsp --no-title --thinking off --model <provider/model>
```

The existing auth readiness `auth studio-strict-status --require-encryption` remains capabilityVersion 2, as do readonly and read/write ready contracts. The new opt-in ready attestation is exactly:

```json
{
  "capabilityVersion": 3,
  "profileId": "<dedicated-profile-id>",
  "mode": "approved_file_read_write_literal_edit",
  "provider": "<configured-provider>",
  "modelId": "<configured-model>",
  "sessionId": "<same-session-uuid>",
  "activeTools": ["read", "write", "strict_edit"],
  "keyStorage": "dedicated_os_vault_verified"
}
```

The ready frame starts protocolVersion 1, advertises 1/2; negotiate protocolVersion 2. Fail closed on capability/mode/tools/session/model/profile mismatch; don't widen v2 or fall back. The approval tool must be matched by `toolCallId` to its immutable `tool_execution_start.args`. Exact four edit args are path, expected_sha256 (lowercase 64 hex), old_text (nonempty) and new_text (different), each fragment max 2048 UTF-8 bytes, the complete escaped review JSON max 8192 UTF-8 bytes. No URL, stock edit, regex, range, fuzzy match, creation, deletion, rename, shell, or external tool.

The approval select has approval=true, method=select, id, same toolCallId, title starting exactly `Approve one exact literal edit (JSON, full escaped text):\n` followed by a complete escaped JSON object in canonical four-field order. Options are [Approve Once OR Approve, Deny], default index 1. Parse and compare all four fields exactly with the start event, reject unknown keys, and present the complete before/after fragments and expected SHA without truncation or hiding controls; deny if unable. Reply only `{type:"extension_ui_response",id,value:<exact option>}` or `{type:"extension_ui_response",id,cancelled:true}`, no persistent grants.

The `tool_execution_end` frame has toolName, toolCallId, isError and result. On success, result.content contains a text block whose text is JSON object of format studio-strict-literal-edit-v1 with fields path, beforeSha256, afterSha256, beforeBytes, afterBytes. result.details contains that same result. Read success content JSON is format studio-strict-utf8-read-v1, encoding utf-8, sha256, text (preserve exact UTF-8 bytes, BOM and CRLF). Don't treat generic prompt completion as edit success. No claimed Rust production/UI integration in this source.

Fixture and source: the candidate directory `experiments/omp-v19.9.2-strict-literal-rpc-v2/` contains `PHASE16-LITERAL-EDIT.md`, `strict-literal-rpc-v2.patch`, `verify-bundled-positive.ts` (PHASE16_FIXTURE_READ and PHASE16_CASE_*). Patched upstream files include `packages/ai/src/auth/studio-strict-profile.ts`, `studio-strict-files.ts`, `packages/coding-agent/src/tools/strict-literal-edit.ts`, `modes/rpc/rpc-mode.ts`, `test/studio-strict-runtime.test.ts`. Artifact gate and production release remain untouched.

## Scope caveat

Not a hostile same-user filesystem or OS sandbox. Path/metadata and hashes and atomic publication reduce ordinary accidental stale writes; they do not classify every possible secret or eliminate a hostile filesystem race. Do not claim this candidate is a supported public runtime. This document is evidence for the tested commit above; later documentation-only branch heads do not supersede that executable provenance.
