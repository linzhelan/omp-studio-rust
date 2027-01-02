# Phase17 marker27 exact experimental package audit (verified, no binary publication)

Independent branch `phase17-experimental-package`. Marker26 is explicitly **not promoted**: the hardened host correctly refused its plain edit approval alias. This audit uses only the exact previously verified marker27 artifacts. It does not alter the main branch, host/production gate, release, tag, signing, installer or public downloads.

## Provenance and preflight

- Exact original tested runtime source `36ccb299434ee461fa3a13d80471ec1be97802bd`, tree `de8a8396624dd7dfde4f2c8c9423525cde38f936`, patch SHA256 `bea03cb0b561e83565d4e26126f5d5a6e65b846f1e9c34511c81e34b4b8f5dde`, marker27. [Native proof](https://github.com/linzhelan/omp-studio-rust/blob/phase17-strict-edit-explicit-once/docs/PHASE17-VERIFIED-EVIDENCE.md).
- Original run [53272813521 attempt 2](https://github.com/linzhelan/omp-studio-rust/actions/runs/53272813521/attempts/2), all five jobs success; attempt1 unchanged 5-second no-vault source test timeout, exact same source/no relaxation retry. Original successful build/Linux artifacts retained. Both attempt-specific job IDs and conclusions checked exactly.
- Pinned upstream OMP v19.9.2 `7b1cdd452dae9650787ed1a42058ea1ee646d643`, Bun 1.5.0 source `9749a871ac9f4fec0bc51eea60116890314e5e37`, frozen lock SHA256 `abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf`.
- Packaging implementation `2986d5583fc8b77eecf78346af750fd0806076b1` tree `029fad1b5a00d816647507892911515ef67d5f85`. Reused the previously twice-verified marker26 packaging mechanism but changed exact immutable source/run/job/artifact pins and notice recipe to marker27. Before starting CI, locally verified actual run/attempt/artifact API metadata, exact source tree and patch reverse-apply check, frozen lock, seven known pinned OMP/Bun notice hashes, deterministic synthetic tar/gzip repeatability/readback, and workflow YAML/scoped read-only permissions/single audit-only upload/mandatory binary cleanup.
- **One** full hosted audit [53274042024](https://github.com/linzhelan/omp-studio-rust/actions/runs/53274042024), job 164981169833: SUCCESS. No repeat hosted audit triggered.

## Actual original archive and executable verification

| | Windows PE | Linux ELF |
|---|---|---|
| Original artifact ID | 18454918122 | 18454194753 |
| Raw original ZIP bytes | 394762419 | 394301066 |
| Raw original ZIP SHA256 | 30fc9193b9056d35ee01530ad4729c47cdf890e2a8c9802e69a2dba96b3327ae | a2f056a1afd726394c79cc403d1e7bdb6b2891a61f6ff8eb7db7f97675c146ee |
| Executable bytes | 394761216 | 394299920 |
| Executable SHA256 | 043b83e2563972deb9106b0ab364f3c0f239de2589901e51ef8b7dcfef7220ae | 9f78c6219934238095ed8af33dcf53c611eaf7d159d56a22fa8f7343ebfa6d78 |

CI downloaded the real original raw ZIPs by ID with digest mismatch error, independently hashed complete raw archives and extracted only exactly the executable plus original evidence. Verified executable sizes, hashes, architecture magic and exact complete evidence manifest against source/run, marker27, native frame and compiler template hashes. No executable rebuilt, altered or executed for packaging. Exact tested source tree, pinned upstream commit, patch apply check, frozen lock, Studio patch contributor/upstream MIT and all seven OMP/Bun license and third-party notice hashes passed. The deterministic tar was generated with sorted filenames/fixed metadata/modes and fully read back to confirm every exact file hash.

| File | Bytes | SHA256 |
|---|---:|---|
| candidate.tar (temporary, not uploaded) | 789544960 | 5af38cf86319d7f1f724d5f8d4e83cedafe99cc11e77a3cb42182a0594250add |
| strict-runtime-source-recipe-and-notices.tar.gz | 218666 | a927066d4af165348bae7329385f5ab3d801469f027decb98ecfefb236aa65dc |
| promotion-evidence.json | 5683 | 7ebf2606e30cad165ad77aeb4e98eab64bc5f85a88e72490874b5cbd4c1134b1 |
| SHA256SUMS | 742 | 5d41624fa2e5046f2af87075337a39485b934f3cbe9c44aec908d0cf36e547bb |
| Windows build evidence | 903 | 62d36178d66cfcf7b8b357c9ddabb114e1018950b50c6ca35877f53f58095411 |
| Linux build evidence | 862 | 076bb369b6f955bd6a60dd9488876560b9593338ba2a300cbe180b04d3949d1c |

Durable exact generated [promotion manifest](PHASE17-PACKAGE-MANIFEST.json) and [SHA256SUMS](PHASE17-PACKAGE-SHA256SUMS.txt) copied from verified CI output and hashed to confirm original bytes. [Concrete reproducible recipe and commands](../experiments/phase17-experimental-package/README.md).

## Before any later promotion

The job deleted all binary-containing inputs, temporary candidate directory and candidate tar before retaining the only artifact: ID 18456081804 `experimental-phase17-package-audit-no-binaries`, 287820 bytes, archive SHA256 `ab70d7ef932085b61835a0da4670d2e3a8a9dd58423a7aa87539a4863025d8b6`. Retained artifact contains only exact manifest, SHA256SUMS, evidence JSONs, patch and source-recipe/notices, not unsigned executables or a binary package. Original native artifacts are ephemeral; reproduction means deterministic assembly from those exact still-available artifacts, not a cross-host reproducible binary build or arbitrary replacement. Failure to access original bytes must stop the process.

Prior Phase14 nonlatest unsigned prerelease safeguards were exact artifact/evidence, patch, SHA256SUMS, promotion manifest and source/notice recipe. Marker27 preserves those checks, adds both attempt lineage and exact full tar readback, and uses strictly more restrictive no-publication retention. Bun source/license contains JavaScriptCore/WebKit LGPL source/relinking guidance; preserve applicable notices/source access/relinking obligations before any distribution. Engineering provenance is not code-signing, legal-compliance certification, hostile same-user/OS sandbox, or production approval. A separate independently verified hardened host gate is required before promotion.
