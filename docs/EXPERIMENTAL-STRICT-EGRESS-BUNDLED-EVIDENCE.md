# Experimental Phase11 model-only strict packaged RPC evidence

Verified 2027-01-02 UTC, [GitHub Actions run 53229361748](https://github.com/linzhelan/omp-studio-rust/actions/runs/53229361748), head `798ec2505c4da92381bef82c838e3a9551330c8e`. All five jobs green: Windows cross-build 164838594448, Windows native 164839060105, Windows actual positive 164839645258, Linux build 164838594634, Linux actual positive 164839228542.

## Exact build provenance and retained artifacts

Upstream OMP v19.9.2 commit `7b1cdd452dae9650787ed1a42058ea1ee646d643`; Bun 1.5.0; pinned frozen lock SHA256 `abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf`. Applied combined strict patch `experiments/omp-v19.9.2-strict-egress/strict-egress-fenced.patch`, SHA256 `782f1e30ffe99500472277cd20c3577325187232eb1e3326e3aefe32d9ebcbf2`. Exact official upstream build recipe, baseline Bun template and native addon pinned and checked; manifest records workflow commit/run, compiler/native/frame/final-executable hashes and 16 strict code markers.

| | Windows x64 PE | Linux x64 ELF |
| --- | --- | --- |
| Executable | omp-windows-x64.exe | omp-linux-x64 |
| Bytes | 394653184 | 394193424 |
| Executable SHA256 | d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42 | 7dfe7b2926f53361c09a27634784dd732dcd1afc2b62f10951a64dec6b8a4f27 |
| Native SHA256 | 08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f | 2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b |
| Embedded native frame SHA256 | 1f65e1ac28142304004f638e7a6b2681e1bea521427514653a1d82fe9fa1ed4f | 48c28e5b0203a2535f536d026fb87b1ee6fef9a7129b3c3a600093d753231b10 |
| Embedded frame bytes | 58517784 | 59496824 |
| Artifact ID | 18437862014 | 18437456564 |
| Artifact name | experimental-strict-egress-omp-windows-x64-no-release | experimental-strict-egress-omp-linux-x64-no-release |
| ZIP digest SHA256 | fed471a05750a4e0c93030c13c9b6f50013c462503b6fe442f36903d4f654574 | 793aaf72a60b0e045099f0e0170d58e14c9c1dea2d74a9e960ecef511a848e80 |
| Expiry UTC | 2027-01-09T01:28:00Z | 2027-01-09T01:28:28Z |

The artifacts are **unsigned experimental hosted builds**, not release assets or official OMP binaries. Exact verified file hashes, not claimed Authenticode signatures, third-party attestation, or cross-host bit identity.

## Actual native end-to-end evidence

On separate ephemeral GitHub-hosted runners, Windows real Credential Manager and Linux real Secret Service on private D-Bus, the fixture verified the standard credential slot was empty before provisioning one synthetic master via the packaged stock `auth key -` mechanism in a disposable profile; strict dedicated fresh-profile bootstrap and import used only synthetic stdin. No test-vault override compiled into the positive executable path. Strict status one exact JSON stdout line, no stderr; bootstrap and import empty stdout and fixed success stderr. Guarded strict verified native ready and exact selected provider/model/session, actual authenticated synthetic SSE text, actual approved project file read/write tool calls and exact one-time approvals, saved history and restart, denied shell and lost vault after pending approval refusing file write and later prompt. Actual fixtures scanned persisted files/logs and rejected raw synthetic key; verified matching owned synthetic vault cleanup. Negative packaged no-vault import/bootstrap refused creation without DB or echoed key. Windows source regressions 47 pass, 0 fail + native unique disposable slot 1 pass, 0 fail; local same 47 + both upstream package typechecks green.

The previous Phase10 exact binary made nine unrelated startup CONNECT attempts (all blocked) to provider/catalog hosts; never approved its fingerprint. Phase11 strict-only explicit model provider config, forced offline discovery/background helpers, and endpoint-only JS fetch routing fixed this. Both native positive jobs asserted **exactly six authorized loopback POSTs** (text, read, result, write, result, write), **zero unrelated closed-proxy attempts**, **zero discovery GET/HEAD**, no unknown fixture request. Network guard enforces selected HTTPS origin, or loopback HTTP, and exact /chat/completions POST or /models GET path, no query/userinfo/redirect; does not claim OS firewall or sandbox.

Both OSes report same native event type names: agent_end, agent_start, available_commands_update, extension_ui_request, message_end, message_start, message_update, prompt_result, ready, response, session_settled, tool_execution_end, tool_execution_start, turn_end, turn_start. First get_state for both new UUIDs parent exists/journal absent; resumed session parent and journal both exist.

## Limits

Dedicated managed profile only, no stock/global account migration or overwrite. Existing verified OS master still required; unavailable/malformed/changed vault fails closed. Only explicit selected OpenAI-completions model, read-only text and exact approved bounded project read/write mode; shell/MCP/extension/credential configuration changes unsupported. Same-user local code able to access same OS vault/profile is outside this assurance. No actual user keys, real model requests, production runtime installation or release occurred. GUI adapter independently needs exact binary/protocol/fingerprint E2E and deliberate production approval. User-selected explicit model endpoint and profile requirements must be shown truthfully.
