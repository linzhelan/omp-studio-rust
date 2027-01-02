# Dedicated strict v2 profile chooser — Phase 15 development candidate

Status: shipped in the 0.1.10 Windows preview after combined native verification and final release gates; no new runtime pin or production gate changes. The already-reviewed exact Phase 14 Windows PE remains the sole native fixture input (394700800 bytes, SHA-256 `8c37b4c3886e4028fd36d5273634584b4e98912448009428db0702554ea8174f`).

## User flow

1. In the dedicated strict configuration window, change to existing-profile mode and explicitly click 浏览本地专用配置.
2. The bounded, read-only worker lists only local protected manifest identity suffixes, optional filesystem creation dates and a local status label. This is not a vault, sign-in, model connectivity or usable-credential assertion.
3. Choose an individual row. The worker reopens only the selected protected metadata, checks its exact identity and public route, checks the currently selected canonical project, and returns an explicit route review.
4. Explicitly confirm the review to run the ordinary pinned strict existing-profile checks; launch the independent strict dialogue without reentering or changing its API key. The alternative explicitly authorized isolated import workflow remains available.
5. Refresh or return to manual ID entry. An obsolete worker completion cannot replace the manually selected stage.

The list does not read DB contents, start the runtime, call vault/status, open a profile lease, query models, or traverse the project. Missing, malformed, oversized, reparse, hard-linked, broad-permission, mismatched, overlay and ambiguous local metadata are omitted/refused; no automatic repair, migration or fallback. It is bounded to 256 scanned entries and up to 64 visible rows. The ordinary explicit existing-profile path revalidates the actual runtime, exact route/project and native credential state after the review.

## Evidence

- Host-only protected metadata implementation: `229b19e227de21238e29dbc400bd4569002b55de`; actual Windows tests [53239993511](https://github.com/linzhelan/omp-studio-rust/actions/runs/53239993511) (6 passed), plus six isolated Linux tests.
- Integrated chooser source `d4a2c1503a8179d51e13dc3f3af4a90a9c9e2394` and formatted route re-fill/row layout child `0a5eecf064eb88aa80be4925a3748dd639ba3679`; Windows hosted [source checks 53242055948](https://github.com/linzhelan/omp-studio-rust/actions/runs/53242055948) succeeded.
- Actual native Windows chooser flow test source `9718907245fdaad2432e15ed11883bb5becdd872`, [run 53265433912](https://github.com/linzhelan/omp-studio-rust/actions/runs/53265433912), failed in the test-only HWND control recorder: actual local chooser screen did render one suffix/date/status row, but its numeric pick-button identifier was rejected by the fixture's letters/hyphen-only recorder. [First actual screenshot artifact](https://github.com/linzhelan/omp-studio-rust/actions/runs/53265433912/artifacts/18452861337). Corrected the fixture recorder to accept only canonical bounded numeric chooser indices 0–63 in `23315c7c7e5d0de5e06fc1a6bf34c9ea2b208a7e`; then applied the precise hosted rustfmt result in `e4cfa72d866ebb4aad0d3d42c30398dfa2f100ac` (test recorder only). Uses the exact published experimental PE and a disposable hosted loopback synthetic key/dedicated vault fixture, actual native UI click interactions, screenshots, no real credentials or paid-model calls. The first run is not claimed as a full positive native reopen result.

### Completed native Windows evidence

- Exact source `e4cfa72d866ebb4aad0d3d42c30398dfa2f100ac`: [run 53266359750](https://github.com/linzhelan/omp-studio-rust/actions/runs/53266359750), [job 164956668082](https://github.com/linzhelan/omp-studio-rust/actions/runs/53266359750/job/164956668082), succeeded. Exact PE/source provenance, cargo fmt, actual test target compile, four GUI binding tests, one install gate test, and actual native E2E 1/1 (167.84 s) all passed.
- [Download 18 actual native screenshots, logs and summary](https://github.com/linzhelan/omp-studio-rust/actions/runs/53266359750/artifacts/18452719507). Artifact ZIP SHA-256 independently verified: `1504164b8973c0899c4b7115848827f659aa3e1bb02cab12cb7e5ca26f2bffb4`. Screenshots 16, 17 and 18 inspected: suffix/date/local-only list, selected full synthetic public route only after explicit choice, and separate no-key reopen button following native vault status.
- Actual native input sequence: install exact published PE only after download confirmation; fresh dedicated OS vault/profile; one masked synthetic key entry; explicit reopen; browse list; select row; exact project and route review; preflight; click “不改密钥，打开独立严格对话”; distinct native session window; task stream, empty response once, linked project read, denied write, exact approved write; then synthetic vault loss refuses and no stock fallback.
- Verified summary: `actualProfileChooserReuse=true`, `restrictedSession=true`, 9 synthetic loopback model requests, zero model directory/blocked-proxy requests, one empty request/no retry, no persisted synthetic key/master, stock credential slot empty initially/finally, vault loss refused, production gate false and real-user credentials false. No commercial model or real user account was contacted.

This establishes the positive existing-profile native fixture path for the isolated candidate, not approval of a new runtime, release, or broad production rollout. Multi-profile chooser usability and ordinary real-user platform behavior have not been independently exercised in this hosted native test; the host-only tests cover bounded omissions, protected ACLs, exact selection identity and read-only behavior.

### Preserved native chooser screenshots

These are unmodified PNG files copied byte-for-byte from verified artifact 18452719507, which uses only synthetic hosted fixture data: an ephemeral local runner project path, loopback endpoint, synthetic provider/model and a disposable random profile identity. Screenshots show no API key, vault master, actual user's filesystem, account, or credentials.

| Actual native view | Preview | SHA-256 |
| --- | --- | --- |
| Local metadata-only chooser | [PNG](screenshots/strict-profile-chooser-16-native-list.png) | `5c04d31fca98314a82d84cd1331b0aedc59835d5cc208ba4af8a02f8f1fc7e14` |
| Explicit route review after row choice | [PNG](screenshots/strict-profile-chooser-17-native-route-review.png) | `b2cb276bf40a52ba2c167fa9b3293d54994eed8c1687fab3ad6471b7731cf4b4` |
| Existing profile, separate no-key open action | [PNG](screenshots/strict-profile-chooser-18-native-no-key-open.png) | `e68c7057e857f12f563d4e0d2dba1605866663ee19a59379e9c332370074a685` |

## Combined source verification

Integrated candidate `b35c768ec59c778e622503e98108740728b22154` tree `2f521f831faf7547c2abc7b5027db0f9782cc509` was checked by exact source `4de11b17fb9a21d4113bb6227ca133d09bdb909c` (only two isolated CI workflows added, tree `fc0755717d449050e63be66e44530f672921352f`). [All five cargo gates](https://github.com/linzhelan/omp-studio-rust/actions/runs/53267387625) passed on both Windows (214 pass, 0 failed, 22 ignored) and Linux (225 pass, 0 failed, 24 ignored); Clippy completed with warnings. [Combined actual native Windows E2E](https://github.com/linzhelan/omp-studio-rust/actions/runs/53267387662) passed four GUI binding tests, one install gate test and the actual one-click sequence E2E in 167.65 seconds. [Native screenshots and log artifact](https://github.com/linzhelan/omp-studio-rust/actions/runs/53267387662/artifacts/18452863751), CI-reported SHA-256 `b41d1b88ea2fc5334d8bb13e3464bb0fa32e1c8b3d802d9980bc0ad2456960ff`. This remains synthetic localhost/vault testing with the exact existing Phase 14 PE, not a new runtime approval, new installer or real commercial model validation.
