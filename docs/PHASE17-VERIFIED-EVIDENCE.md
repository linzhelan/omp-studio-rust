# Verified Phase17 marker27 strict edit explicit-once candidate (not released)

Exact source `36ccb299434ee461fa3a13d80471ec1be97802bd`, tree `de8a8396624dd7dfde4f2c8c9423525cde38f936`; parent exact verified Phase16 `02dba12f3f2f0b68cd6117656a1aaf54a62c3f14` (marker26). The hardened Rust host correctly refused actual marker26's plain Approve challenge in run 53271670981 job164973503326. **Marker26 is not promoted.** This separate native correction does not relax the hardened host or alter existing v2/read/write gate/production.

Pinned upstream OMP `7b1cdd452dae9650787ed1a42058ea1ee646d643`, Bun 1.5.0 source `9749a871ac9f4fec0bc51eea60116890314e5e37`, lock SHA256 `abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf`, patch SHA256 `bea03cb0b561e83565d4e26126f5d5a6e65b846f1e9c34511c81e34b4b8f5dde`, compiled marker count **27**.

## Exact hosted proof

[Actions run 53272813521 attempt 2](https://github.com/linzhelan/omp-studio-rust/actions/runs/53272813521/attempts/2) all 5 jobs SUCCESS, same source and artifact bytes as attempt 1. Attempt 1 Windows-native sole failure was unchanged fresh no-vault source CLI test's 5000ms timeout, explicitly logged killed dangling process; Windows-positive skipped. Retried failed jobs at exact same commit without source/timeout/safety changes, retaining successful earlier artifacts.

| Job | Attempt 1 ID / conclusion | Attempt 2 ID / conclusion |
|---|---|---|
| cross-build | 164977236806 success | 164978427657 success (retained build) |
| linux-build | 164977237091 success | 164978428507 success (retained build) |
| linux-positive | 164977793543 success | 164978465437 success (retained native proof) |
| windows-native | 164977683730 failure (unchanged test timeout) | 164978426655 success |
| windows-positive | 164978304710 skipped | 164978993319 success |

Linux both package typechecks and **54 pass / 0 fail / 3506 assertions**. Windows retry both package typechecks and **54 pass / 0 fail / 3511 assertions**, plus actual native vault **1 pass / 0 fail / 16 assertions**. Both actual bundled positive logs print:

> Phase17 native explicit once proof: strict_edit exact Approve Once/Deny, initial Deny, plain Approve alias and extra field refused, completed dialog replay denied, v2 read/write sequence unchanged.

Both also retain actual Phase15 exact read/output BOM+CRLF/hash and path policy/stale dialog proof and Phase16 separate v3 attestation, full immutable review, exact BOM/CRLF bytes and pre/post SHA, stale/absent/overlap/style/deny/broad/cancel/ignored/hardlink/missing/vault-loss refusal, negative transport/empty prompt/key-loss and prior v2 lifecycle. Only synthetic disposable vaults and loopback fixtures.

## Original unsigned ephemeral CI artifacts (not released)

| Field | Windows | Linux |
|---|---|---|
| Artifact ID | 18454918122 | 18454194753 |
| Exact artifact name | experimental-phase17-strict-edit-once-omp-windows-x64-no-release | experimental-phase17-strict-edit-once-omp-linux-x64-no-release |
| Raw ZIP bytes | 394762419 | 394301066 |
| Raw ZIP SHA256 | 30fc9193b9056d35ee01530ad4729c47cdf890e2a8c9802e69a2dba96b3327ae | a2f056a1afd726394c79cc403d1e7bdb6b2891a61f6ff8eb7db7f97675c146ee |
| Executable | omp-windows-x64.exe | omp-linux-x64 |
| Executable bytes | 394761216 | 394299920 |
| Executable SHA256 | 043b83e2563972deb9106b0ab364f3c0f239de2589901e51ef8b7dcfef7220ae | 9f78c6219934238095ed8af33dcf53c611eaf7d159d56a22fa8f7343ebfa6d78 |
| Native addon SHA256 | 08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f | 2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b |
| Embedded frame SHA256 | 1f65e1ac28142304004f638e7a6b2681e1bea521427514653a1d82fe9fa1ed4f | 48c28e5b0203a2535f536d026fb87b1ee6fef9a7129b3c3a600093d753231b10 |
| Embedded frame bytes | 58517784 | 59496824 |
| Compiler template SHA256 | 19c7f6a954e07af88d7bd7dbdbef6fc8f77a361a2dbd0d11d96f45cb45d0734e | 323303f7f3d43ff465f76d452a6a3a4a95c1493f76a4441b3f819f9a4e197f63 |

Native proof is independent of future host integration. Exact v3 launch, ready, edit argument/read/result and canonical review title unchanged from Phase16. Only strict_edit public approval challenge is now exactly options ["Approve Once","Deny"], initialIndex=1. A host approval reply must be exactly `{"type":"extension_ui_response","id":"<matching-id>","value":"Approve Once"}` (no other fields). Plain Approve explicit error/cancel; completed dialog replay error; full original upstream once value separately bound after exact token authorization. Denial/cancellation remain safe. Existing v2/read/write labels preserved. Do not accept plain edit alias, widen host surface, reuse stale artifact, assume public signing or release, or claim OS hostile same-user sandbox.

Source and actual fixture: `experiments/omp-v19.9.2-strict-literal-rpc-v2/` (PHASE17-EXPLICIT-ONCE.md, strict-literal-rpc-v2.patch, verify-bundled-positive.ts). Preserve independently tested runtime source provenance, not later docs-only heads; no tag, unsigned binary public release, main or production gate changed.
