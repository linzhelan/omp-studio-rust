# Phase16 marker26 reproducible packaging candidate (no release)

This independent branch packages **only the exact already-tested native executables** of Actions run 53268130507. Do not rebuild, run, install, sign, tag, upload or release any executable from this workflow. Outputs containing binaries are temporary on the hosted runner; upload ONLY audit manifests and source/notice recipe, never a binary-containing archive.

Source: linzhelan/omp-studio-rust@02dba12f3f2f0b68cd6117656a1aaf54a62c3f14, tree 8fe66a883fd138186e8450c5e094fe59c379a370; pinned upstream OMP 7b1cdd452dae9650787ed1a42058ea1ee646d643 and Bun 9749a871ac9f4fec0bc51eea60116890314e5e37. Expected manifest pins original archive IDs, SHA-256, byte sizes, executable/evidence, exact build provenance and all original source jobs.

## Reproduce from the exact raw ZIPs

The read-only workflow fetches the original run/job/artifact metadata, unmodified artifact ZIPs by ID, tested runtime checkout and pinned upstream checkout. It fetches only the MIT/BSD/third-party license text of pinned Bun source and checks it against the verified Phase14 notice hash. The Python script verifies archive and executable sizes/hashes, strict entry allowlists and original evidence, pinned source/tree/patch/lock/notice bytes and exact source-job success. It does not execute the binaries.

Run from this checkout with original raw ZIPs, exact tested and upstream checkouts, pinned Bun LICENSE.md, and JSON metadata from the GitHub Actions GET endpoints:
\`\`\`sh
python3 experiments/phase16-experimental-package/verify-package.py \
  --input inputs --tested-source tested-source --upstream-source upstream-source \
  --bun-license inputs/bun-LICENSE.md --output output
\`\`\`
Expected inputs: inputs/windows/ directory with exactly one raw ZIP, inputs/linux/ directory with exactly one raw ZIP, inputs/run.json, jobs.json, artifacts.json. Output path must not exist. candidate/ holds exact exe files/evidence, patch, SHA256SUMS, source recipe/notices and promotion evidence. candidate.tar is reproducibly assembled using sorted file names, fixed timestamps, uid/gid/modes and uncompressed tar; read back all contents and verify hashes. audit/ contains the manifest, recipe and candidate archive digest only. Upload only audit/, explicitly delete candidate/ and candidate.tar before CI can retain artifacts. No public binary or gate change.

Compared with Phase14's explicit nonlatest prerelease (two exact unsigned binaries, evidence JSONs, SHA256SUMS, promotion-evidence JSON, strict patch, source-recipe-and-notices tar), this is deliberately stricter: **no release/tag/publish/production pin, no executable upload**. Same pinned OMP/Bun sources and upstream licenses/third-party notices, plus exact Studio patch contributor MIT notice, frozen lock, tested workflow, complete verifier recipe and reproducible package checksum. This is engineering provenance, not code signing or comprehensive legal compliance. Bun LICENSE.md contains LGPL JavaScriptCore/WebKit source/relinking guidance; preserve it and follow applicable distribution obligations before promotion. The original artifacts are temporary; if inaccessible, stop without replacing their bytes or claiming success.
