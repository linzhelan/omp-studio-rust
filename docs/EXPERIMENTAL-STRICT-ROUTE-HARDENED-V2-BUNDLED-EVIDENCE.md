# Experimental Phase13 hardened v2 exact completion-only route bundled evidence

Verified 2027-01-02 UTC, [GitHub Actions run 53234495662](https://github.com/linzhelan/omp-studio-rust/actions/runs/53234495662). Tested commit `a34452b829c9434a3017e5ca05f020ebfcea7f3c`, source tree `4e79fe49034ebc9523c8f2b57ce6dac40e3ad83f`. All five jobs green: Windows cross-build 164855130214, Windows native 164855578869, Windows actual positive/negative 164856088465, Linux build 164855130587, Linux actual positive/negative 164855608412.

## Exact artifact fingerprints

OMP v19.9.2 upstream commit `7b1cdd452dae9650787ed1a42058ea1ee646d643`; Bun 1.5.0 commit `9749a871ac9f4fec0bc51eea60116890314e5e37`; frozen lock SHA256 `abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf`. Combined patch `experiments/omp-v19.9.2-strict-route-hardened-v2/strict-route-hardened-v2.patch` SHA256 `5e03757afd7c7a93d55864b2c15922cc45eb7d68f9c8bd8a47b5a8bae4f45f47`. Verified exact official build recipe, native/template hashes, embedded frame and 20 strict markers.

| | Windows x64 PE | Linux x64 ELF |
| --- | --- | --- |
| Name | omp-windows-x64.exe | omp-linux-x64 |
| Bytes | 394693632 | 394234384 |
| SHA256 | 112aab338288abe6371eaaad9f338966b8879eff7ebea7a09498b4e0abb7c092 | a32e984696a1eff1d79302beabcce79e9a39cdf1e59cfa333ab2d13861e53709 |
| Official native SHA256 | 08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f | 2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b |
| Embedded native frame SHA256 | 1f65e1ac28142304004f638e7a6b2681e1bea521427514653a1d82fe9fa1ed4f | 48c28e5b0203a2535f536d026fb87b1ee6fef9a7129b3c3a600093d753231b10 |
| Frame bytes | 58517784 | 59496824 |
| Artifact ID | 18438658995 | 18439536961 |
| Artifact name | experimental-strict-route-hardened-v2-omp-windows-x64-no-release | experimental-strict-route-hardened-v2-omp-linux-x64-no-release |
| ZIP SHA256 | c50e6995fc1ef3afb5489603381f71af59a5828ce814e87d8fe8824e25122e08 | 52abc69a3d687cea5067a1094101e958ac8712bec5d683bd83a81be39976ee9e |
| ZIP bytes | 394694835 | 394235530 |
| Expiry UTC | 2027-01-09T02:16:18Z | 2027-01-09T02:16:22Z |

Unsigned exact verified hosted binaries, not official release assets, code signing, attestation or cross-host bit-identical guarantee.

## Concrete route and alternate-transport finding and fix

Phase12's initial strict guard validated provider origin but model-level config could override API/base path; default transport could select provider-specific hooks, Node HTTPS Cowork, delta WebSocket, proxy, or request debug above global fetch. Phase13 only permits one exact provider/model JSON schema (JSON content in models.yml/config.yml), literal auth apiKey, explicit OpenAI-completions API, canonical normalized full base URL, no per-model base/API/header/transport/override/discovery or other providers/models/roles; runtime resolved API/provider/model/base/transport/requestModelId/header checks and singleton available model. Strict-owned direct transport wrapper precedes custom/stamped fetch, provider hooks, alternate API, tunnel, proxy, extra-CA and debug; no /models GET. Exact configured completion POST only, JSON body model matches selected ID, stream true, live dedicated bearer equals stored literal and not present in request body. Force fixed safe headers, no redirect; pinned Bun fetch options proxy:false (ProxyOption::Direct bypasses env proxy), TLS rejectUnauthorized:true, verbose:false overriding native debug. See [pinned Bun source](https://github.com/oven-sh/bun/blob/9749a871ac9f4fec0bc51eea60116890314e5e37/src/runtime/webcore/fetch.rs). Forced disabled discovery, cache warming, delta tunnel, model fallback, raw request dump; provider HTTP error body/other raw headers not persisted; complete literal and JSON-escaped synthetic bearer echo refused across raw response chunks. This is bounded app-level routing and accidental echo defense, not OS network sandbox or guarantee against malicious selected endpoint semantically splitting/encoding its already received key.

## Actual positive and negative hosted proof

Both real bundled Windows/Linux fixtures executed actual native negative config injection: per-model API/base/transport, provider overrides/discovery/headers/OAuth, duplicate provider/model, query/base ambiguity, alternate roles/tunnel, named Anthropic HTTPS config with sealed synthetic provider key — all refused before ready or network activity. Two explicit synthetic local HTTP 307 responses to same-origin wrong path and distinct loopback origin not followed; actual provider HTTP error and SSE synthetic key echo failed safely without persisted fake key. Then exactly six authorized positive completion POSTs, zero discovery GET/HEAD or unrelated closed proxy attempts. Existing Phase12 v2 dedicated vault lifecycle retained: two internally generated keys separate slots on real OS vaults, stock remained absent, occupied/malformed and foreign profile DB refused, exact status/bootstrap/import/ready, actual readonly SSE, read/write one-time approvals, denied shell, saved history and restart, lost vault during approved write refused file and subsequent inference. Source Windows 51 pass + 1 actual native unique slot test; local 51 pass (3319 assertions), both upstream package typechecks green. Test runner cleanup only owned synthetic values; no real user key or paid provider calls.

Strict v2 wire unchanged (capabilityVersion 2, dedicated_os_vault_verified; same explicit bootstrap marker and dedicated profile identity). No native Anthropic/Gemini protocol or blanket vendor claim; only explicit OpenAI-completions route is tested here. Named vendor compatibility and new host ACL/actual adapter must be separately verified before production pin/promotion. Existing file approval/path policy unchanged (not a claim of .gitignore or generic secret scan). Same-user out-of-band OS vault races outside assurance as explained in Phase12 evidence. No production installation, GUI enablement, tag or release caused by this experiment.
