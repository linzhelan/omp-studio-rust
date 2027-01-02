# Phase17 marker27 reproducible packaging audit (no release)

This isolated package audit reuses the independently verified Phase16 packaging procedure, but **never promotes marker26**. Only the exact original native marker27 artifacts of run 53272813521 (successful attempt2, retained original build bytes) qualify. No executable rebuilt, executed, published, signed, installed or uploaded. Output containing binaries is temporary and deleted before audit retention. Production/main/host gate not changed.

Exact source 36ccb299434ee461fa3a13d80471ec1be97802bd tree de8a8396624dd7dfde4f2c8c9423525cde38f936; pinned upstream OMP 7b1cdd452dae9650787ed1a42058ea1ee646d643 and Bun 9749a871ac9f4fec0bc51eea60116890314e5e37. Patch SHA256 bea03cb0b561e83565d4e26126f5d5a6e65b846f1e9c34511c81e34b4b8f5dde, marker27. All fingerprints, exact original attempt1/attempt2 job IDs/conclusions and both artifact ZIP identities are pinned in expected.json. Attempt1 unchanged Windows no-vault CLI test 5s timeout, failed-jobs retry same source/code/time budget all green, no arbitrary rebuild.

## Reproduce

The read-only workflow downloads exact original raw ZIPs by ID and reads original run metadata and both attempt-specific jobs JSON; verifies source/tree/patch/lock and unchanged OMP/Bun upstream license/third-party notices, exact ZIP and executable hashes/sizes, expected complete build-evidence JSON, deterministic tar member hashes/modes. It does not execute either binary.

From this checkout with exact ZIPs, exact tested/upstream source checkouts, pinned Bun license and JSON metadata returned by the GET endpoints listed in the workflow:

\`\`\`sh
python3 experiments/phase17-experimental-package/verify-package.py \
  --input inputs --tested-source tested-source --upstream-source upstream-source \
  --bun-license inputs/bun-LICENSE.md --output output
\`\`\`

Inputs: inputs/windows/ and inputs/linux/ each contain exactly one raw ZIP; inputs/run.json, jobs.json (attempt2), attempt1-jobs.json, artifacts.json. Output directory must not exist. candidate/ holds exact executables, build evidence JSONs, patch, SHA256SUMS, source recipe/notices and promotion manifest; candidate.tar is assembled using sorted file names, fixed timestamps/uid/gid/modes, uncompressed tar, read back and verified. audit/ includes only exact manifest, checksum files, patch and source/notice recipe. Workflow logs audit hashes, deletes binary-containing raw inputs and package outputs before retaining audit/ only.

The Phase14 prerelease prior safeguards (exact unsigned binary fingerprints, separate source recipe/notices, SHA256SUMS and promotion evidence) are preserved, plus exact attempt lineage and no publication, and the already twice-reproduced marker26 packaging approach is reused rather than new build. Bun license includes LGPL JavaScriptCore/WebKit relinking/source guidance; retain upstream notices, Studio contributor MIT, exact patch and pinned source links. This is engineering provenance, not code signing, legal compliance certification or production approval. Original CI artifacts are ephemeral; if unavailable, fail without substitution or rebuild. One hosted audit requested; documentation-only evidence follows outside trigger paths.
