# Experimental Phase14 literal RPC v2 packaged evidence

Verified 2027-01-02 UTC, [GitHub Actions run 53236226078](https://github.com/linzhelan/omp-studio-rust/actions/runs/53236226078). Exact tested commit `11a7a7ea65c56281d63f6ec72007992420fcb251`, source tree `74ca46f0848ee40924eb4ddb9767467d43abebd9`. All five jobs green: Windows cross-build 164860745209, Windows native 164861199505, actual Windows 164861678276, Linux build 164860745571, actual Linux 164861186954.

## Exact immutable fingerprints

OMP v19.9.2 upstream commit `7b1cdd452dae9650787ed1a42058ea1ee646d643`; Bun 1.5.0 commit `9749a871ac9f4fec0bc51eea60116890314e5e37`, frozen lock SHA256 `abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf`. Combined patch `experiments/omp-v19.9.2-strict-literal-rpc-v2/strict-literal-rpc-v2.patch` SHA256 `12c5043d1702313c0e874cc4d0657fb156f0d5ee30e9e675c17a7a3c71295370`. Official pinned release build recipe, exact template/native/frame and 23 strict markers.

| | Windows x64 PE | Linux x64 ELF |
| --- | --- | --- |
| Name | omp-windows-x64.exe | omp-linux-x64 |
| Bytes | 394700800 | 394242576 |
| SHA256 | 8c37b4c3886e4028fd36d5273634584b4e98912448009428db0702554ea8174f | 83c71740c6ae84a611267a08f54abfa5948abd7333dbd3544977f63bdb3a706d |
| Official native SHA256 | 08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f | 2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b |
| Embedded frame SHA256 | 1f65e1ac28142304004f638e7a6b2681e1bea521427514653a1d82fe9fa1ed4f | 48c28e5b0203a2535f536d026fb87b1ee6fef9a7129b3c3a600093d753231b10 |
| Frame bytes | 58517784 | 59496824 |
| Artifact ID | 18440353844 | 18439299031 |
| Artifact name | experimental-strict-literal-rpc-v2-omp-windows-x64-no-release | experimental-strict-literal-rpc-v2-omp-linux-x64-no-release |
| ZIP SHA256 | 303a3483d12d5b894f611498407bb6b4965459a4e160e7a5fdb1f699f3baa19d | e7b9e6fd88878b67267426606150058a4f85e3fc31877ed121f20d5ef3162a2c |
| ZIP bytes | 394702003 | 394243722 |
| Expiry UTC | 2027-01-09T02:32:42Z | 2027-01-09T02:32:36Z |

Exact hosted unsigned artifacts and actual proof, not code signing, attestation, official OMP or byte-identical recompilation assurance.

## Proven bounded fixes

Previous strict standalone --print could escape RPC literal admission; removed before profile activation/CLI prompt parsing, not supported by GUI. Actual source subprocess valid sealed-profile synthetic print argument refused without echo/context/session/DB write/network. Actual bundled negatives on both platforms refused pre-parse and unchanged DB/config/no session/network. Embedded ASCII @ native RPC could invoke upstream AgentSession auto file mention reads even readonly; raw strict RPC now refuses ANY @, and independent session boundary validates literal prompt, no rich/attachments/alternate text/commands/queue/synthetic, bypasses atom/model/file/template/slash/magic/prelude handling and auto file mentions. Actual raw RPC attempts inside, outside and ignored synthetic files in both modes left messages unchanged and sent zero requests; bare atom literal preserved in approved positive route. Does not claim .gitignore or generic sensitive-content filesystem protections; existing approved file tool surface unchanged, ordinary startup may inspect selected project metadata.

Source reproduced one empty SSE turn triggering four POSTs despite provider replay disabled due AgentSession TurnRecovery. Phase14 disables both provider replay and session empty recovery, terminal cleanup and fixed warning notice, no auto retry. Actual both OSes one authorized empty POST, clean reconnect no replay, subsequent explicit user prompt succeeds. Native event types include `notice` in addition to historical Phase13 events; exact fixed warning message `Configured model returned no assistant output; strict automatic retry disabled.` source strict level warning. Ordinary stock retry semantics unchanged.

Selected synthetic API literal/JSON-escaped/URL-encoded variant in public route fields refused pre-import before DB write and pre-ready/send; no delete or rewrite preexisting user config. Actual model id/name and base fields containing same synthetic literal failed without DB/config mutation. Detection only for currently provided key and known route fields, not unknown future secrets typed into public fields or encoding chosen by malicious remote endpoint; user should avoid entering secrets into model/URL/name. Dedicated profile v2 raw key at-rest storage same as Phase12/13; no stock fallback, no same-user native CAS claim.

## Actual complete bundled proof

Both PE and ELF tested on disposable hosted Windows Credential Manager / Linux private D-Bus Secret Service and loopback-only model fixtures. Two independently created dedicated OS vault keys, stock remained absent, occupied/malformed/foreign copied DB challenge refused; actual no-secret v2 bootstrap/import/status/ready; exact hardened per-model/transport/config and named Anthropic HTTPS injection refused before ready/network; local and cross-origin redirect not followed; synthetic provider error/SSE key echoes stopped; no unrelated closed proxy attempts or discovery GET/HEAD. Exactly six authorized positive POSTs with real readonly SSE, approved project read/write exact one-time approvals, saved history/resume, vault loss while pending approval prevented write and subsequent inference; zero persisted synthetic API/master in fixture scans, no denied file. Additional negative one empty POST counted separately. Windows source 52 pass + unique-slot native 1 pass, local 52 pass 3367 assertions EXIT 0; both upstream package typechecks green.

Wire capabilityVersion2 / dedicated_os_vault_verified, explicit dedicated bootstrap flag and exact marker unchanged. Only OpenAI-completions route, no native Anthropic/Gemini or blanket vendor claim. Phase13 native evidence, Windows host+ACL run53235163017 job164857276366 and named DeepSeek/OpenRouter/Google OpenAI-compatible synthetic test run53235017949 Linux164856822781 Windows164856822489 are historical separate fingerprints, not acceptance for this candidate. New exact host+ACL typed empty and named compatibility fixture evidence required for production review. Phase11 published historical warning has been appended separately, immutable old assets retained, see run53236202921 job164860673519. No public Phase12/13 promotion; no new Phase14 release or GUI enablement until explicit root authorization after reviewed proof. No user actual credentials, paid model calls or current stock replacement.
