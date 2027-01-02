# Dedicated strict v2 profile chooser — Phase 15 development candidate

Status: branch-only candidate for next version; no release/main/production gate changes or new runtime approval. The already-reviewed exact Phase 14 Windows PE remains the sole native fixture input (394700800 bytes, SHA-256 `8c37b4c3886e4028fd36d5273634584b4e98912448009428db0702554ea8174f`).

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
- Actual native Windows chooser flow test source `9718907245fdaad2432e15ed11883bb5becdd872`, [run 53265433912](https://github.com/linzhelan/omp-studio-rust/actions/runs/53265433912), failed in the test-only HWND control recorder: actual local chooser screen did render one suffix/date/status row, but its numeric pick-button identifier was rejected by the fixture's letters/hyphen-only recorder. [First actual screenshot artifact](https://github.com/linzhelan/omp-studio-rust/actions/runs/53265433912/artifacts/18452861337). Corrected the fixture recorder to accept only canonical bounded numeric chooser indices 0–63 in `23315c7c7e5d0de5e06fc1a6bf34c9ea2b208a7e`; rerun pending. Uses the exact published experimental PE and a disposable hosted loopback synthetic key/dedicated vault fixture, actual native UI click interactions, screenshots, no real credentials or paid-model calls. This is not yet evidence of a successfully completed native existing-profile chooser reopen.
