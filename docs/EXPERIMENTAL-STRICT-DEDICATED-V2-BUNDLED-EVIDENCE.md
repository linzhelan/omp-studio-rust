# Experimental Phase12 fresh dedicated v2 vault and packaged RPC evidence

Verified 2027-01-02 UTC. [GitHub Actions run 53232535900](https://github.com/linzhelan/omp-studio-rust/actions/runs/53232535900), head `1462b483a6d66cf4ea1d7181432f94f0c332732d`. All five jobs green: Windows cross-build 164848729131, Windows native 164849112842, Windows actual positive 164849601746, Linux build 164848729484, Linux actual positive 164849141564.

## Exact build provenance

Upstream OMP v19.9.2 commit `7b1cdd452dae9650787ed1a42058ea1ee646d643`; Bun 1.5.0 (9749a871ac9f4fec0bc51eea60116890314e5e37); frozen lock SHA256 `abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf`. Combined patch at `experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch`, SHA256 `0ccb91931d196c87c2a94fdb58912a3d27847859a42adc1779101f1387e954bb`. Official upstream build recipe, verified baseline Bun template and native bytes; 18 strict markers, exact embedded native frames. CPU/platform verified fingerprints, not a code signing or bit-identical across hosts claim.

| | Windows x64 PE | Linux x64 ELF |
| --- | --- | --- |
| Executable name | omp-windows-x64.exe | omp-linux-x64 |
| Bytes | 394667520 | 394209808 |
| Executable SHA256 | 26a611534947277298b8cfe0dbd6d60a31c799696ad843d5f4bc8de7e93b2621 | 3c16f31b690ce872fe978f629eb908a780ece910c4e44d3347d3ab0d78e76499 |
| Native SHA256 | 08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f | 2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b |
| Embedded frame SHA256 | 1f65e1ac28142304004f638e7a6b2681e1bea521427514653a1d82fe9fa1ed4f | 48c28e5b0203a2535f536d026fb87b1ee6fef9a7129b3c3a600093d753231b10 |
| Embedded frame bytes | 58517784 | 59496824 |
| Artifact ID | 18439062348 | 18438863293 |
| Artifact name | experimental-strict-dedicated-v2-omp-windows-x64-no-release | experimental-strict-dedicated-v2-omp-linux-x64-no-release |
| ZIP SHA256 | 4310ca54db4dc25a266148f717c1f820362f39fc881125a786022d4cd59d0386 | aebfe574a3898d147e2912b78ea9c529ea538a1ef70afed086f40c3a87b90214 |
| ZIP bytes | 394668723 | 394210954 |
| Expiry UTC | 2027-01-09T01:57:46Z | 2027-01-09T01:57:48Z |

## Actual tested lifecycle, not a production enablement

Actual hosted Windows Credential Manager and Linux private D-Bus Secret Service fixtures verified stock slot and three chosen dedicated test slots initially absent; new v2 runtime itself generated two random 32-byte masters internally, with exact canonical base64 readback and distinct values. No stock provisioning. Two independent dedicated profile statuses; copied first DB under second ID (separate canonical synthetic path) refused authenticated challenge; attempted fresh reuse of occupied slot and malformed unique slot refused without creating DB or overwriting values. Stock and unrelated dedicated slot unchanged throughout. Explicit bootstrap creates canonical `.../<id>/agent`, profile ID random 64 lower-hex; slot service sh.omp.studio.strict, name profile-v2:<id>. Status/ready capabilityVersion 2, keyStorage dedicated_os_vault_verified. Actual packaged bootstrap empty stdout/exact success stderr, status one exact JSON line/no stderr, import stdin literal exact fixed marker. Six exact synthetic local model POSTs, zero unrelated blocked proxy attempts and zero discovery GET/HEAD. Real readonly SSE, approved project read/write, exact approval, denied shell, session history/restart; deleting owned dedicated slot during pending approval refused file write and subsequent inference, status unavailable without DB mutation. Verified no fake API key or synthetic master in persisted fixture files, no denied files; test cleanup only known owned synthetic values.

Both OSes actual event types as Phase11: agent_end, agent_start, available_commands_update, extension_ui_request, message_end, message_start, message_update, prompt_result, ready, response, session_settled, tool_execution_end, tool_execution_start, turn_end, turn_start. Fresh UUID get_state parent exists/journal absent, resumed journal present. Source regressions Windows 49 pass + 1 Windows native unique-slot test; local 49 pass (3277 assertions), targeted 20 also pass; both package typechecks pass. No user real credentials or remote model calls.

## Keyring boundary and lifecycle contract

Bun pinned source [Windows implementation](https://github.com/oven-sh/bun/blob/9749a871ac9f4fec0bc51eea60116890314e5e37/src/jsc/bindings/SecretsWindows.cpp): only `ERROR_NOT_FOUND` -> NotFound, empty existing blob is present, AccessDenied/platform errors distinct; CredWriteW(&cred,0) unconditional upsert. [JS glue](https://github.com/oven-sh/bun/blob/9749a871ac9f4fec0bc51eea60116890314e5e37/src/jsc/bindings/JSSecrets.cpp) resolves GET NotFound as null and rejects other errors. [Linux implementation](https://github.com/oven-sh/bun/blob/9749a871ac9f4fec0bc51eea60116890314e5e37/src/jsc/bindings/SecretsLinux.cpp) rejects GError, no returned item -> NotFound. Thus unique random profile ID, atomic sibling reservation in canonical host profile parent, exact null twice before one upsert and exact readback twice, authenticated v2 marker and live-key checks provide cooperative no-clobber and failclosed storage, not native CAS or protection from foreign malicious same-user code racing/updating same slot. No automatic deletion, retry, migration, stock fallback, shell/MCP or credential export. Setup interrupted after write may leave dedicated orphan; reserve profile and require fresh random ID; no automatic rollback against unknown value. Existing Phase11 v1 runtime/profile unchanged, no v1 DB migration. New artifact unsigned, separate experimental branch; reviewed exact host-adapter E2E required before any future GUI enablement or promotion.
