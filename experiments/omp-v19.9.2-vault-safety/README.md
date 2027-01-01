# OMP v19.9.2: explicit fail-closed encrypted API-key import (experiment)

**Not a shipped Studio feature, patched binary, or replacement for OMP's official runtime.** This patch is a source-level investigation for the credential-storage constraint discussed in [Studio's existing credential documentation](../../docs/CREDENTIALS.md). Do not enable graphical secret entry based on this experiment alone.

## Scope and provenance

- Upstream: [can1357/oh-my-pi](https://github.com/can1357/oh-my-pi), commit [7b1cdd452dae9650787ed1a42058ea1ee646d643](https://github.com/can1357/oh-my-pi/commit/7b1cdd452dae9650787ed1a42058ea1ee646d643), OMP v19.9.2, MIT. The upstream license and copyright notices are copied in `UPSTREAM-LICENSE.txt`.
- Patch: `required-encryption.patch`, SHA-256 `64f402f3f3842e1f8bc1f5d0af441ee409e8d540b3d0b9d8829e0bcbd0528f1a`. It applies only to the pinned upstream checkout, not Studio's Rust sources.
- The patch adds an explicit experimental form of the existing command: `omp auth import --require-encryption -`. It accepts **one literal API-key credential** in the existing v1 export JSON format on stdin only. It rejects OAuth, multiple credentials, command-backed values, malformed input and oversize input. Other `auth` modes, the existing ordinary import, RPC, vault creation, and default OMP account operation are unchanged.
- It requires an existing, initialized, supported v9 local SQLite credential store; an existing canonical 32-byte OS credential-vault master key readable in the current process; no configured broker or explicit disabled encryption preference. Missing DB/master key, old or unexpected schema, inaccessible vault, existing unsealed credential rows, disabled or ambiguous target API-key rows are refused. It **does not bootstrap a first-time account or migrate any existing credentials**. Initialization and establishing a master key are deliberately outside this patch.
- Do not pass real secrets on the command line, in an environment variable, or to any reproduction step below.

## Why an independent write path

The upstream `SqliteAuthCredentialStore.open()` invokes schema initialization and may migrate or salvage a quarantined database **before** `unlock()`. An `encrypt: true` option alone is not a fail-closed write: upstream `#seal()` returns plaintext if no cipher is available. Generic `importAuthCredentials()` merges an entire provider and can rewrite existing OAuth rows or purge disabled records. A guard after one of those operations would be too late.

The experimental path avoids all of those operations. The raw local configuration check does not resolve `!command`, read a broker token file or contact a broker. It freshly reads the existing OS vault key twice (bounded wait; no cached cipher, no environment master key, no creation or rekey), confirms that the second cipher opens a challenge sealed by the first, then and only then opens an **existing** DB. Test processes are explicitly barred from reaching the real vault. The strict writer uses a single immediate SQLite transaction with a pinned schema/revision-trigger check and only authenticated AES-256-GCM ciphertext and salt as credential-bearing SQL parameters. A read-back of the target sealed row is verified before commit. It either inserts a new target provider API key or replaces exactly one already-decryptable, active target API-key row in place. Unrelated providers, same-provider OAuth, disabled records, and identity metadata are not merged or migrated. The import emits fixed, sanitized errors rather than raw parser, vault, SQLite, provider, or secret values.

## Actual verification (Linux x86_64)

Performed against the actual upstream source at the commit above, using the official **Bun 1.5.0** specified by upstream `.bun-version` (runtime revision `9749a871a`) and the official npm platform addon `@oh-my-pi/pi-natives-linux-x64@19.9.2`. The addon SHA-256 is `2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b`. Workspace dependencies were installed from the original frozen `bun.lock` with lifecycle scripts disabled. No production OMP binary was replaced or modified.

| Gate | Observed result |
|---|---|
| Git patch applicability against unmodified pinned blobs | pass |
| Actual pinned Bun tests, 4 files | **27 pass, 0 fail** (12 new cases, 15 existing sealed-store / transfer cases) |
| AI package Bun type check | **4,237 files, no type errors** |
| Coding-agent package Bun type check | **6,427 files, no type errors** |
| No-vault actual registered Auth command subclass, real CLI argument parser and stdin, isolated test child | exit 1, no supplied fake key in stdout/stderr, existing fixture DB byte-identical |
| Mock fresh-vault success in actual Bun SQLite and upstream AES-GCM | encrypted insert and replacement, real WAL kept by a reader, fake keys absent from fixture DB/WAL/SHM, old row ID retained, unrelated encrypted raw rows including same-provider OAuth unchanged |
| Missing/malformed/throwing vault, key changed between reads, absent/old DB, plaintext store, wrong key, disabled target, unexpected trigger | rejected; no fallback or migration |
| Raw broker command in fixture config | rejected, command not executed |

The tests used fake keys and an in-memory mock of the verified vault reader for success; failure uses the real test-process vault prohibition, not a real OS keyring. No account login, real key, user credential database, or user OS vault was accessed. Fake key markers were absent from the successful test runner output. Tests execute the real patched source command's argument parsing and `run()`, not a replacement CLI or model runtime.

## Reproduce the source tests

On an isolated Linux x86_64 work area, obtain the public pinned upstream source and use the official Bun 1.5.0 runtime. Example preparation (the only network operations here are fetching public source, the locked npm packages and the exact official native addon):

```sh
git clone --no-checkout https://github.com/can1357/oh-my-pi.git omp-vault-source
cd omp-vault-source
git checkout --detach 7b1cdd452dae9650787ed1a42058ea1ee646d643
git apply --check /ABSOLUTE/PATH/required-encryption.patch
git apply /ABSOLUTE/PATH/required-encryption.patch
# Use a disposable HOME/cache, never an existing OMP profile.
isolated=$(mktemp -d)
mkdir -p "$isolated"/{home,cache,data,config,tmp}
env -i PATH="/path/to/pinned-bun-directory:/usr/bin:/bin" \
  HOME="$isolated/home" XDG_CONFIG_HOME="$isolated/config" \
  XDG_DATA_HOME="$isolated/data" XDG_CACHE_HOME="$isolated/cache" \
  TMPDIR="$isolated/tmp" NODE_ENV=test BUN_ENV=test CI=1 \
  /path/to/bun install --frozen-lockfile --ignore-scripts --registry https://registry.npmjs.org
# Obtain only the matching release addon (not a new engine version).
(cd "$isolated" && HOME="$isolated/home" npm_config_cache="$isolated/cache/npm" \
  npm pack --ignore-scripts --registry=https://registry.npmjs.org @oh-my-pi/pi-natives-linux-x64@19.9.2)
tar -xOf "$isolated/oh-my-pi-pi-natives-linux-x64-19.9.2.tgz" \
  package/pi_natives.linux-x64.node > packages/natives/native/pi_natives.linux-x64.node
sha256sum packages/natives/native/pi_natives.linux-x64.node
/path/to/this-experiment/verify.sh "$PWD" /path/to/bun
```

The supplied verifier checks the exact SHA, patch application, Bun version and addon hash on Linux x86_64, runs with an empty inherited environment and disposable fake HOME/config/data/temp/agent directories, generates the pinned export-viewer asset locally (required for type checks), and runs the four test files and both upstream package type checks. It does not install packages, fetch network resources, start a real agent, contact a broker or enable real vault access. Run it only after the pinned workspace dependencies are present.

## Limits and integration gates

- **Single command, single new write, not a lifetime at-rest security guarantee.** The ordinary, unpatched OMP path remains able to unseal credential rows on a later explicit encryption opt-out and may fall back to plaintext when a vault is unavailable. Ordinary account use, refresh, generic commands and exports have not been changed. A GUI must not label this experiment as permanent encryption or silently fall back to a generic import. It would need a verified version/capability contract and enforcement for the credential's subsequent lifecycle.
- The existing store must already be valid v9 and the existing vault key must be accessible. A brand-new user, unsupported or corrupted database, or machine without a readable vault key cannot use this import. There is no attempt to initialize, repair, rekey, salvage, remap or migrate another user's store. No cleanup of historical plaintext bytes in a previously used SQLite database/WAL is claimed; the experiment refuses current unsealed auth rows but cannot erase prior history. Other accounts' ciphertext is preserved, not decrypted/validated wholesale. The target existing sealed API-key row is authenticated before replacement.
- Fresh double-read and immediate transaction reduce master-key/DB races, but upstream rekey or other hostile same-user processes are not isolated. A key may rotate externally after the last vault read; this may make the newly sealed entry unusable, although no plaintext fallback occurs. SQLite's own journal/WAL bookkeeping may touch existing pages. This is not a defense against a malicious database/path swap, a debugger, process memory access, arbitrary same-user tool execution, or credential exfiltration while an agent uses the decrypted key. A stored literal may still be subject to ordinary upstream environment-name lookup on later use; command syntax is rejected here, not rewritten globally.
- The vault read timeout rejects the operation without opening the DB but does not cancel an already-issued OS prompt. Actual Windows Credential Manager, macOS Keychain, Linux desktop Secret Service, real vault shutdown/locked/rekey behavior, platform ACLs and platform-specific SQLite concurrency have **not** been verified on those machines. No production credential was entered. Only Linux source execution with the official native addon and a mock vault success was tested; no Windows or other-platform patched binary was built, signed or distributed.
- Before considering GUI import/packaging: review the strict input protocol and error contract, reproduce native builds with the pinned upstream release pipeline on Windows/Linux/macOS, validate OS vault success and failure using a disposable user/account and synthetic keys, validate a complete credential lifecycle with no ordinary plaintext downgrade, test tool/plugin process isolation, and verify account replacement/rollback and concurrent rekey behavior. Retain the official published runtime until those gates pass.
