# Experimental Windows standalone rebuild (no release)

The source patch remains unchanged from [README.md](README.md). This is a separate verification lane for the Windows x64 **bundled** runtime. No Studio executable, published runtime, signing certificate, release tag, or main workflow is changed.

## Exact upstream build inputs

| Input | Pinned identity |
|---|---|
| OMP version and source | v19.9.2, [7b1cdd452dae9650787ed1a42058ea1ee646d643](https://github.com/can1357/oh-my-pi/commit/7b1cdd452dae9650787ed1a42058ea1ee646d643) |
| Original upstream `bun.lock` SHA-256 | `abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf` |
| Local patch SHA-256 | `64f402f3f3842e1f8bc1f5d0af441ee409e8d540b3d0b9d8829e0bcbd0528f1a` |
| Bun used to build | 1.5.0 / 9749a871a, pinned upstream `.bun-version` |
| Exact unmodified official Windows native leaf | `@oh-my-pi/pi-natives-win32-x64@19.9.2`; npm tarball SHA-256 `99289bcca8eac6e7a31c903059ab9f49d7bbfc8f9a8dfda893d75e1ff4d72876`; DLL SHA-256 `08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f` |
| Exact official Windows baseline Bun template | `@oven/bun-windows-x64-baseline@1.5.0`; tarball SHA-256 `ecdaed787540f1a5a0de97f00c6b020ffccbd1df645adc0d0c3a03b88cbceeee`; extracted bun.exe SHA-256 `19c7f6a954e07af88d7bd7dbdbef6fc8f77a361a2dbd0d11d96f45cb45d0734e`; independently matched official GitHub release ZIP's extracted bun.exe |

The official [release build script](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/scripts/ci-release-build-binaries.ts) selects `win32-x64` and calls the official [compileCodingAgent](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/scripts/compile-binary.ts) with target `bun-windows-x64-baseline`: the module graph, bytecode, generated docs/viewer/relay assets, zstd-compressed version-verified official native addon and Windows PE branding all use the original upstream path. The native addon is the official matching **unmodified released leaf**, not a claimed from-scratch Bazel rebuild of upstream Rust native code. The patch only changes TypeScript credential import logic.

## Local observed cross-build

First invocation of the unmodified upstream script encountered `Failed to download 'bun-windows-x64-baseline-v1.5.0': DNSResolveFailed` in the sterile cloud build environment. Pinned Bun's public [compile-target implementation (9749a871)](https://github.com/oven-sh/bun/blob/9749a871ac9f4fec0bc51eea60116890314e5e37/src/options_types/compile_target.rs) documents/implements the target executable lookup: exact target filename in the current directory first, then install cache, then pinned npm tarball download. The verified official extracted bun.exe was therefore staged as `bun-windows-x64-baseline-v1.5.0` in the isolated upstream root. No source build-script modification or substitute runtime was used.

The second invocation of the original script completed with exit 0:

```sh
RELEASE_TARGETS=win32-x64 bun run ci:release:build-binaries
```

Observed PE: 394,503,168 bytes, PE32+ Windows x86-64 console executable, 17 sections with final `.bun` payload. SHA-256 `67ffb5954044918808c1fbeb9f5105d2fc138ad541a3b5fd24357b964eb0f456`. Independent verification found the **complete 58,517,784-byte** zstd level-19 frame of the exact official Windows native addon (frame SHA-256 `1f65e1ac28142304004f638e7a6b2681e1bea521427514653a1d82fe9fa1ed4f`) in the actual PE payload, plus all three strict-import code markers. See [local-windows-bundle-evidence.json](local-windows-bundle-evidence.json). This confirms packaging the patched graph and native DLL, not merely making a Windows-named file. Linux cloud could not execute Windows PE. The temporary unsigned binary was removed after verified evidence to preserve workspace disk. The matching sources and build instructions remain.

The cross-build can be repeated with [build-windows.sh](build-windows.sh), which checks the pinned source/lock/patch/addon/template before invoking the unchanged release script and [verify-bundle.ts](verify-bundle.ts). Reproducible *build inputs and steps* are demonstrated; byte-for-byte identity between different build hosts is not claimed unless subsequently observed. Artifact signing is deliberately omitted: the upstream release pipeline's signing service/certificates are not available to this experiment and no signing credentials are requested.

## Branch-only experimental Windows CI

The dedicated experimental workflow is restricted to `phase5-vault-safety` and uses read-only GitHub permissions. It checks out the public pinned upstream source, applies the patch, installs the frozen dependency lock without lifecycle scripts, verifies the exact public official native/template packages and repeats the cross-build. An unsigned temporary binary artifact is retained for one day solely to transfer between CI jobs. It is not uploaded to a release, installation channel or Studio bundle.

On a hosted Windows runner the workflow:

1. Checks the binary SHA against the actual payload evidence; runs the PE and its strict flag with an isolated fake HOME, fake agent path, sterile environment and test-process vault prohibition; verifies refusal, no echo/secret residual and no created agent.db.
2. Runs the 27 source security/regression tests under real Windows Bun/SQLite with actual official Windows native addon and fake data; prior source success used Linux.
3. Runs a separate Windows-only probe that creates a cryptographically unique disposable Credential Manager name, explicitly not OMP's production `sh.omp.agent/credential-key`. It stores synthetic random bytes, confirms them by fresh actual Windows vault reads, injects those reads into the strict writer via the existing test spy and verifies encrypted insert/read-back using a disposable v9 DB. It deletes the unique slot, verifies real missing-slot rejection, sets only a malformed synthetic value and verifies strict rejection, then deletes and checks cleanup. At no point is a real user's vault, production vault name, existing account or secret accessed. The test process's real production-vault prohibition remains unchanged.

The disposable-slot probe demonstrates OS vault behavior and strict write core on a hosted Windows account, not the product's production vault entry, the user's machine or signed distribution. If Windows Credential Manager is unavailable in that runner logon session, the probe records failure; no plaintext fallback is permitted. All the conditions and lifecycle limitations in [README.md](README.md) remain. No GUI or official runtime release is authorized by a successful experiment.
