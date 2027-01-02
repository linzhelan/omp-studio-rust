# Phase17 marker27 controlled public experimental prerelease

**Unofficial unsigned experimental prerelease, not latest or production.** Do not recommend standalone use or real credentials until a compatible hardened host integration is separately released and enabled. Marker26 remains unpromoted. Main, official/stable/preview releases and app production gates unchanged.

Public release: [experimental-omp-v19.9.2-strict-phase17](https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase17), ID **507419953**, draft=false, prerelease=true. Release target and exact git tag source `36ccb299434ee461fa3a13d80471ec1be97802bd` (runtime tree `de8a8396624dd7dfde4f2c8c9423525cde38f936`). Latest release selection was absent before and after, unchanged. Independent public `git ls-remote --tags` confirmed the exact source SHA after publication; independent complete public SHA256SUMS stream confirmed 742 bytes and SHA256 `5d41624fa2e5046f2af87075337a39485b934f3cbe9c44aec908d0cf36e547bb`.

## Controlled promotion

Promotion source `ccf3cfdbfb7defa9926a6ac4d348e345d4ccf9eb`, tree `8e01b3e22996fb1740efc9f4bbd21eab448597e4`. [Hosted run 53275237485](https://github.com/linzhelan/omp-studio-rust/actions/runs/53275237485), job [164985045985](https://github.com/linzhelan/omp-studio-rust/actions/runs/53275237485/job/164985045985), all steps successful. Checked exact original native source/build artifacts (53272813521 attempt 2, original retained build bytes), hardened Windows experimental host proof (53273773766 job164980306393, exact source `0e71e6c30cbd1160f06b2cb295af68e526958a01`), and marker27 read-only package audit (53274042024 job164981169833). Verified original raw artifact bytes and extracted exact executables, source/tree/patch/lock and all included license/third-party notice hashes with existing audit recipe. Generated candidate archive re-matched the audited exact bytes 789544960 / SHA256 `5af38cf86319d7f1f724d5f8d4e83cedafe99cc11e77a3cb42182a0594250add`.

No existing release/tag/draft conflict. Created a private draft only after complete audited candidate verification, uploaded precisely the audited nine files, then verified each asset's finished server metadata and **full authenticated draft asset stream byte count and SHA256** before publication. Only then explicitly published nonlatest prerelease. Postchecked exact tag, public release flags, asset metadata and unchanged latest selection. Temporary binaries and package deleted. No CI binary artifact retention, rebuild, signing or other release mutation.

## Exact public asset metadata

The [complete published asset proof JSON](PHASE17-PUBLIC-PROMOTION-PROOF.json) is copied from the actual successful workflow output, with all asset IDs, sizes, SHA256 and public URLs.

| Asset | ID | Bytes | SHA256 |
|---|---|---:|---|
| omp-windows-x64.exe | 988649373 | 394761216 | 043b83e2563972deb9106b0ab364f3c0f239de2589901e51ef8b7dcfef7220ae |
| omp-linux-x64 | 988647973 | 394299920 | 9f78c6219934238095ed8af33dcf53c611eaf7d159d56a22fa8f7343ebfa6d78 |
| windows-bundle-evidence.json | 988650293 | 903 | 62d36178d66cfcf7b8b357c9ddabb114e1018950b50c6ca35877f53f58095411 |
| linux-bundle-evidence.json | 988647934 | 862 | 076bb369b6f955bd6a60dd9488876560b9593338ba2a300cbe180b04d3949d1c |
| promotion-evidence.json | 988650097 | 5683 | 7ebf2606e30cad165ad77aeb4e98eab64bc5f85a88e72490874b5cbd4c1134b1 |
| strict-literal-rpc-v2.patch | 988650152 | 248028 | bea03cb0b561e83565d4e26126f5d5a6e65b846f1e9c34511c81e34b4b8f5dde |
| strict-runtime-source-recipe-and-notices.tar.gz | 988650221 | 218666 | a927066d4af165348bae7329385f5ab3d801469f027decb98ecfefb236aa65dc |
| SHA256SUMS | 988647901 | 742 | 5d41624fa2e5046f2af87075337a39485b934f3cbe9c44aec908d0cf36e547bb |
| README-EXPERIMENTAL.txt | 988647861 | 441 | 14c63ebfe9ea520acf5e4e5f813a923c0e4958a90e9b5529fa29a39138791d82 |

Source recipe includes exact pinned OMP/Bun, original workflow/verifier/patch and frozen lock, Studio MIT and upstream OMP licenses and third-party notices, Bun LICENSE.md with JavaScriptCore/WebKit source/relinking information. Preserve obligations and do not conflate engineering provenance with signing, legal compliance certification, production QA or OS sandbox. Original promotion manifest remains byte exact from prepublication package audit; release notes explain prepublication state. Host integration remains separately reviewed/disabled until explicitly approved. Root independently verifying public asset streams before any pin decision.
