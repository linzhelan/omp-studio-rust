# Phase16 experimental packaging: exact artifacts verified, no binary publication

This document records **two actual independent hosted package verification runs**, not a fabricated or rebuilt executable. The package branch `phase16-experimental-package` does not change the production runtime, host gate, main branch, release tag or release assets. The candidate archive was produced and verified inside each CI runner then deleted before artifact retention.

## Provenance and results

- Runtime tested source: `02dba12f3f2f0b68cd6117656a1aaf54a62c3f14`, tree `8fe66a883fd138186e8450c5e094fe59c379a370`; original all-five-green run [53268130507](https://github.com/linzhelan/omp-studio-rust/actions/runs/53268130507).
- Pinned upstream OMP v19.9.2 `7b1cdd452dae9650787ed1a42058ea1ee646d643`; Bun 1.5.0 `9749a871ac9f4fec0bc51eea60116890314e5e37`; patch SHA256 `bdc7c5e90d59da8866481b0fbe64fb0efeaf84e053cb93ff6bbc0f6fe6dc9e12`; marker count 26.
- Initial packaging implementation commit `75932866db71e4a9e56d9fb7d54b890aeb79c3a9`, tree `8087102cbee442a6badfe4d0314e0aecaa944e3e`; [run 53271246672](https://github.com/linzhelan/omp-studio-rust/actions/runs/53271246672), job 164972154005 success.
- Independent report-only repeat commit `4e00ba10e5bb0ff31831c98d575613c1bd0be564`; [run 53271411706](https://github.com/linzhelan/omp-studio-rust/actions/runs/53271411706), job 164972685412 success. No package recipe/runtime bytes changed for the repeat, only additional audit hash logging.

Both CI jobs downloaded the original raw artifact ZIPs (not rebuilt), confirmed original successful run/job metadata and exact original archive and executable bytes against the original build evidence. The artifact archives matched complete SHA256, not partial reads. Both verified exact source commit/tree, patch apply check against pinned upstream, frozen lock, OMP/Bun license and third-party notice hashes, and every generated tar member/hash. Both produced exactly the same candidate archive:

| File | Bytes | SHA256 |
|---|---:|---|
| candidate.tar (temporary, not uploaded) | 789544960 | d1ba7aaa4b6f57dfc8b91e8c5cfe9c99de0c89a8582bb40bf111231c054f4ce3 |
| strict-runtime-source-recipe-and-notices.tar.gz | 216429 | 9cd618781ab425dde98559590bee5d6e4b901942caba27b496387ce703e6e639 |
| promotion-evidence.json | 5192 | 0809fd20537fac89ada813ccc7e09b36968e2c8db1da05714d0f80406e3066f8 |
| SHA256SUMS | 742 | ef5c51c1cfeb3d7ab9f63c596cb3cf3d6dbbb27294502f0d134c5a4eb86447d0 |
| Windows build evidence | 903 | 99eddbbf3b545f32f02ecdc66ffcb911440fe0e31d9fad08f6f320a5c9c0c806 |
| Linux build evidence | 862 | ffe09ffeef2d814890207802c92593689d56e9ad16d2040fb1b360073ed75316 |

The exact generated promotion manifest and SHA256SUMS bytes are retained as [PHASE16-PACKAGE-MANIFEST.json](PHASE16-PACKAGE-MANIFEST.json) and [PHASE16-PACKAGE-SHA256SUMS.txt](PHASE16-PACKAGE-SHA256SUMS.txt). SHA256 was rechecked after committing these documentation copies. Full reproducible commands and expected immutable fingerprints: [recipe](../experiments/phase16-experimental-package/README.md).

## Original native artifact verification

| | Windows PE | Linux ELF |
|---|---|---|
| Source artifact ID | 18453721486 | 18453511700 |
| Raw ZIP bytes | 394761907 | 394301066 |
| Raw ZIP SHA256 | 30ca6948452f0406e817b8db79e2ab0bb4c95e6f40aaaaf127858831b0709f68 | 961e465e8aef0a998fe944916b72f0adcb18abf9e415f296ec7d1f6170bcbe67 |
| EXE/ELF bytes | 394760704 | 394299920 |
| EXE/ELF SHA256 | f0be8d515d5592e42daf08dccb9af05631ab8110ead3360ca3875ebd3864cc36 | 7d3cdedd5bab793678f7541c4e36e23fe2b4cc5f617c2985e9386151275a5aa3 |

Only two exact allowed entries were extracted from each verified archive. Source recipe and notices were compiled from pinned public source licenses, lockfile, exact tested patch, original workflow and verifiers. No executable executed or modified for packaging.

## Audit-only retention and safeguards

Each CI job verified deletion of the raw ZIPs and binary-containing candidate directory/tar before retention. No binary or binary archive upload, release, tag, signing, installation, or production pin. The sole retained artifact in each job was non-binary audit/source/notice evidence:

| Run | Audit artifact ID | Bytes | Archive SHA256 |
|---|---:|---:|---|
| 53271246672 | 18454972691 | 284950 | 2222e9d2e7de10aa41efe1cef313e5a257d8c76fff33515ce29bf6d650d1f2f1 |
| 53271411706 | 18454489278 | 284950 | a436b68ce9fa6affb378d9f7c3fd8bd2a1ca6f31f498fb15f952ff1d9d1c539d |

The archive digest can vary for the audit ZIP transport metadata; the generated candidate tar and every verified audit file contents were deterministic. Both audit artifact names: `experimental-phase16-package-audit-no-binaries`. The original native artifacts remain ephemeral and may expire; no replacement rebuild or different artifact is accepted by the verification script. Reproduction means deterministic assembly from those exact verified original artifact bytes, **not** a cross-host reproducible binary build claim.

## Compare Phase14 prior experimental safeguards

The previously published [Phase14 nonlatest prerelease](https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase14) was explicitly unofficial unsigned exact hosted artifacts, with per-executable manifests, SHA256SUMS, promotion-evidence, patch and source-recipe/notices tar. Its recipe tar (152540 bytes, SHA256 `a93c89b97fbceceea29d32a40c1f997b41032b1a64c60c98857758dc60983f41`) was independently downloaded and hashed; OMP/Bun license and third-party notice files' seven exact SHA256 values match this pinned Phase16 packaging manifest. Production/stable runtime remained unchanged at the time.

This Phase16 candidate preserves the same license/third-party notice coverage (OMP MIT, coding-agent, AI, native notices, pinned Bun license with JavaScriptCore/WebKit LGPL/relinking guidance), additionally includes Studio patch contributors' MIT license, exact frozen lock and complete verifier recipe, and repeats deterministic assembly. It intentionally has stronger publication limits: no release or tag, no uploaded EXE/ELF or package tar, and no production gate. Before any later promotion, independently review the exact host/GUI candidate source, its v3 native verification and all applicable license/source/relinking obligations. This evidence is not code signing, legal compliance certification, production approval, OS sandbox assurance or a guarantee for malicious same-user code.
