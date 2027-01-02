# Phase19: disabled v3 native direct-download evidence

**Scope:** Windows x64 synthetic hosted fixture; no production enablement, no ordinary runtime, no real credentials or paid model. Phase18's explicit local verified-file installer remains an alternative; this closes its direct-download evidence gap. The native runtime is unsigned, explicitly experimental and not a general release candidate.

## Exact provenance

- Tested app source: `332feb6cd68b882001c25a422aac354d1caf6317`, tree `43396a42f9a2bab315e53d89750343c27e68b1c5`. Prior Phase18 source/evidence commit `c4da52d6b2967375887a2f4099304a2875077b9f`; see [Phase18](PHASE18-V3-DISABLED-MODE-EVIDENCE.md) for local-file installer and explicit mode boundaries.
- [Marker27 exact nonlatest public prerelease](https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase17), release ID 507419953: Windows PE asset 988649373, 394761216 bytes, SHA-256 `043b83e2563972deb9106b0ab364f3c0f239de2589901e51ef8b7dcfef7220ae`; Windows evidence asset 988650293, 903 bytes, SHA-256 `62d36178d66cfcf7b8b357c9ddabb114e1018950b50c6ca35877f53f58095411`; promotion evidence asset 988650097, 5683 bytes, SHA-256 `7ebf2606e30cad165ad77aeb4e98eab64bc5f85a88e72490874b5cbd4c1134b1`.
- Runtime source `36ccb299434ee461fa3a13d80471ec1be97802bd`, tree `de8a8396624dd7dfde4f2c8c9423525cde38f936`, patch SHA-256 `bea03cb0b561e83565d4e26126f5d5a6e65b846f1e9c34511c81e34b4b8f5dde`. [Native build/proof 53272813521](https://github.com/linzhelan/omp-studio-rust/actions/runs/53272813521), all five jobs passed on exact same-source attempt 2 after native 5s auth source timeout in attempt 1; no check relaxed. [Promotion 53275237485](https://github.com/linzhelan/omp-studio-rust/actions/runs/53275237485/job/164985045985), source `ccf3cfdbfb7defa9926a6ac4d348e345d4ccf9eb`, tree `8e01b3e22996fb1740efc9f4bbd21eab448597e4`.

## What was exercised

The actual native GPUI fixture selected explicit v3 mode, clicked `strict-download` and observed `install_download_ready`. The real downloader obtained the exact public PE independently of the preflight asset. The receipt displayed exact length and fixed SHA-256; independently computed PowerShell SHA-256 over the real owned staging file before installation matched the fixed pin. At this point **no managed v2 or v3 install scope existed** and the configure control was unavailable. Only a separate click on `strict-download-install` copied and revalidated the candidate in its v3 managed scope; owned staging was removed. No file execution, credential read or profile setup is implied by download or install. The installed screen explicitly says not executed.

The separate profile flow then explicitly enabled only the isolated test mode, created a fresh dedicated profile with one masked synthetic key import to the actual OS vault, exercised exact v3 native tooling, and reopened the same mode-specific existing profile via chooser -> row -> route/project review -> preflight -> no-key existing-session action. No ordinary runtime fallback or auto migration occurred. Exact literal edit denial, stale digest refusal and approved exact edit were exercised. Three actual approval requests used literal `Approve Once` / `Deny`. Full old/new escaped JSON and before/after digests were independently reviewed. Verified native result (24 bytes before and after):

- before SHA-256 `87599ccbe21a775792a698c11c8826c640b532202d16c18ed61bdd397befb605`
- after SHA-256 `102010d1151eb51477a6fa46c91c2477c983728adcb07c56175f3b4844d9031b`

Actual synthetic loopback model requests: 21. Directory/proxy requests: zero. Stock credential slot initially/finally empty. No persisted synthetic fake/master; empty response no retry; vault loss refused. No real user key or external model service.

`DownloadAuthority::HostedV3` is Windows test-only, tied to the disposable fixture's canonical root and exact public marker27 mode/spec, rechecked before transfer, finish and install. It requires owned staging path/identity; cannot enable production. Production download retains existing exact redirect/size/hash checks and the separate install consent. The targeted test `strict_download_exact_public_v3_still_denies_production_before_staging` verifies even exact public v3 metadata cannot begin production transfer/staging. All production v3 gates remain false (`V3_INSTALL_ENABLE`, `V3_GUI_ENABLE`, `GUI_V3_RELEASE_APPROVED`, `V3_RELEASE_APPROVED`). The v2 released workflow and v2 profile remain unchanged.

## Verification on exact app source

All final runs first attempt successful. Initial targeted [53277411144](https://github.com/linzhelan/omp-studio-rust/actions/runs/53277411144) on `954f78760fb08143c8360777be5f37d12a8397c3` passed both OS checks; formatter output applied exactly; [53277855188](https://github.com/linzhelan/omp-studio-rust/actions/runs/53277855188) repeated on final source, Windows 164993462647 and Linux 164993462963 passed all-target check, 7 chooser, 6 downloader (including production pre-staging refusal), 2 mode, 4 onboarding; Windows PowerShell parse passed.

| Exact final run | Job | Outcome |
|---|---:|---|
| [Full five cargo gates](https://github.com/linzhelan/omp-studio-rust/actions/runs/53277855215) | Windows 164993462679 | fmt/check/clippy/test/build release passed; tests 229 passed, 0 failed, 27 ignored |
| same | Linux 164993463053 | fmt/check/clippy/test/build release passed; tests 241 passed, 0 failed, 28 ignored |
| [Actual v3 Windows public direct-download](https://github.com/linzhelan/omp-studio-rust/actions/runs/53277855329) | 164993463077 | 1 actual native fixture passed, 0 failed, 176.62 s; preflight contract2/mode2/chooser7/gate1/downloader6 passed |
| [Actual released v2 Windows regression](https://github.com/linzhelan/omp-studio-rust/actions/runs/53277855199) | 164993462287 | 1 actual native fixture passed, 0 failed, 168.92 s; 4 bindings/1 install gate passed |

Full cargo gates: cargo fmt --check, cargo check --all-targets --locked, cargo clippy --all-targets --locked, cargo test --locked, cargo build --release --locked. No claim of warning-free clippy. Actual v2 exact public Phase14 PE SHA-256 `8c37b4c3886e4028fd36d5273634584b4e98912448009428db0702554ea8174f`, direct-download and chooser reopening without key, 9 synthetic model requests, zero directory/proxy requests, stock slot untouched, no persisted synthetic fake/master.

Actual v3 proof [archive 18457009442](https://github.com/linzhelan/omp-studio-rust/actions/runs/53277855329/artifacts/18457009442), independently downloaded ZIP hash `d91b6e94d63d1e5cd6dc4977885ace8b5d5c2a542d0381ac4608340c57172f36`; 20 screenshots. V2 regression [archive 18456674401](https://github.com/linzhelan/omp-studio-rust/actions/runs/53277855199/artifacts/18456674401), independently downloaded ZIP hash `e500e6fc2693714663419954f51ba5c3b6857853c6577b4858a82e24dd46ff57`; 18 screenshots. The marker `Native v3 download receipt hash verified before separate install` appeared exactly once. Summary booleans actualVerifiedPublicDirectDownload, actualIndependentReceiptHash, actualNoManagedScopeBeforeSeparateInstall, actualModeSpecificChooserReuse, actualNativeExplicitInstaller, actualExactEditReview all true; productionGate and realUserCredentials false.

## Durable native screenshots

Unmodified original PNGs extracted from the independently hash-verified v3 workflow archive. Each reviewed for public suitability: synthetic loopback endpoint, disposable Windows CI workspace, and generated synthetic fixture identifiers only; no key input screenshot or genuine credential.

| Screenshot | SHA-256 |
|---|---|
| [phase19-03-v3-download-verified-not-installed.png](screenshots/phase19-03-v3-download-verified-not-installed.png) | `b7c7586a466700b9239151f2d5dd4e3b6fb4c1896a9d7657832f5157c3fb9e71` |
| [phase19-04-v3-install-verified.png](screenshots/phase19-04-v3-install-verified.png) | `b884adf895ba1b34c3a31e63edd47a8457ca172e606dcc4db01c514016934c23` |
| [phase19-16-actual-v3-edit-full-review.png](screenshots/phase19-16-actual-v3-edit-full-review.png) | `907d6009d63d6a243bf24e83a1f607fc63f9efe5771d15810ad8f0fc073f7ece` |
| [phase19-17-actual-v3-edit-verified-result.png](screenshots/phase19-17-actual-v3-edit-verified-result.png) | `5cc7954c8e858ee2a373baf444f9675fa4edd3d5bb5e67a7afa3e0feeb40f319` |
| [phase19-18-v3-mode-specific-chooser.png](screenshots/phase19-18-v3-mode-specific-chooser.png) | `42b0480b6dc66643b0fadc8b1607af164d9a7a94f014752a6d83d6f46b975c8a` |
| [phase19-19-v3-chosen-route-review.png](screenshots/phase19-19-v3-chosen-route-review.png) | `b67cd523dfce721d82da3b253341d38a174ec6e383d6e765f324f903594e3e32` |
| [phase19-20-v3-open-existing-no-key.png](screenshots/phase19-20-v3-open-existing-no-key.png) | `020936f1d064e7f64e966a01d35482b7fe59d1e29ee138d4fb53d4a76e22de0b` |

This proves the disabled host's disposable Windows native fixture, not production UI enablement, an indefinite future runtime download service guarantee, signed distribution, general OS sandboxing, or real-account operation. Production enablement requires separate review and an explicitly gated release-candidate test. No release, main branch or production gate has been altered.
