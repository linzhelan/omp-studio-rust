# Scoped installed marketplace plugin management

Studio uses OMP's official local CLI, version-gated to `omp/19.9.2`, for explicit marketplace-registration enable/disable. This is not installation, extension loading, health monitoring, unloading or a plugin market. Existing sessions retain whatever plugin code they loaded; no session is automatically restarted.

## Native behavior verified

The pinned source is [OMP v19.9.2, 7b1cdd452dae9650787ed1a42058ea1ee646d643](https://github.com/can1357/oh-my-pi/tree/7b1cdd452dae9650787ed1a42058ea1ee646d643). Its `plugin-cli.ts`/ `toggle.ts` choose an installed marketplace identity before invoking the exact scope's registry manager; `marketplace/manager.ts` changes the registry entry and any corresponding package state in **that scope's** runtime lock.

On actual official 19.9.2 Linux x64 runtime (SHA-256 `736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f`):
- `omp plugin disable|enable fixture-plugin@synthetic-catalog --scope=project --json` changes only synthetic project registry and corresponding project runtime lock; same-ID global registry and runtime lock byte-identical.
- `--scope=user` changes only global registry and corresponding global runtime lock; project bytes stay identical.
- If a same-ID global plugin exists but the project registry target is missing, project disable is refused; no global fallback for that marketplace identity.
- **Important:** a package/link name (npm) passed to `omp plugin disable ... --scope=project` or `--local` changes the global lock. These are not project-only operations. Studio shows this distinction and deliberately does not add misleading per-project npm controls.

## Safety and UX

After explicitly reading native plugin list, standard direct marketplace registry rows offer enable/disable controls. Confirmation names full `plugin@catalog` ID, exact global/project scope, operation and record count. Project confirmation warns that disabling a shadowing copy may reveal the global copy. Global confirmation warns changes may affect other projects' new sessions. The operation does not install, execute a plugin or start a service; it uses no shell. New sessions in tool mode may load enabled extensions.

The adapter binds the row to the observed native listing and bounded SHA-256 fingerprints of both scopes' registry and lock files, the verified plugin manifest names/cache locations, and the current context. It re-queries and checks all before executing the specific native command, then re-queries and checks target result, target-scope manifest identity, and unchanged other-scope registry/lock bytes. The UI only reports verified success; if a command fails or postcheck is uncertain, it clears the stale list and asks for a new explicit read instead of claiming a rollback. Raw command output, settings, manifests and private values are never displayed or persisted.

Supported direct locations are standard user `~/.omp/plugins` and the selected project's `.omp/plugins`. The exact v2 registry entries must match the native scope listing. Custom/named/migrated XDG, inherited/legacy registries, local-agent ambiguity, unsupported cache paths, colliding package names, malformed or over-limit files, symlinks/reparse points/hardlinked config on Unix, preexisting native registry temp files and late dotenv locator overrides fail closed. The read-only native list and manual official management remain available for these cases. The native CLI does not expose a transaction with an external editor: close other config editors before confirmation. Checks prevent known stale operations and report uncertain results, not a promise against concurrent external filesystem manipulation.

## Reproducible tests

```sh
python3 scripts/plugin-catalog-smoke.py /path/to/official/omp \
  --sha256 736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f
# Optional real Rust adapter test after cargo test --no-run:
python3 scripts/plugin-catalog-smoke.py /path/to/official/omp \
  --adapter-test-bin /path/to/compiled/omp-studio-test-binary
```

Fixture uses separate HOME, agent/profile, temporary project, registry and local synthetic plugins; proxies point to a closed localhost port. It checks both scope toggles and corresponding runtime lock byte boundaries, missing target refusal and unsafe npm flag demonstration, guards and no extension execution sentinel. The ignored actual adapter test verifies real scoped mutations, stale fingerprint despite identical safe display values after external lock change, fixed native temp-file guard and package mutation refusal. Tested independent Rust harness with the actual plugin/local-config sources and fixture-only command wrapper: six normal tests passed, two ignored; Clippy with warnings denied and formatting passed; explicit real native scoped mutation test passed in 8.05 s. 

### Full application verification (2027-01-02)

[Isolated hosted Linux job 164845240158, run 53231445223](https://github.com/linzhelan/omp-studio-rust/actions/runs/53231445223/job/164845240158) succeeded against source commit `20c33ae87c6aa6e9af1222d526632ac4a7036c77` with only a test workflow added (`e0db23273a20838b54d6c110ea93907c5e833171`). Ran clean application package rebuild, repository formatter, cargo check all targets, Clippy (existing repository warnings), and 191 regular tests passed, 16 ignored. Verified exact official runtime size 394,013,200 bytes and SHA-256; invoked the actual compiled Studio test binary in isolated fixture (not a stub): `actual_native_scoped_mutation` **1 passed, 0 failed, 2.83 s**, followed by all three native CLI fixture PASS lines. The temporary branch workflow is not in the feature branch. Actual native interactive GUI is still a separate acceptance gate; Windows behavior is not established by Linux tests.

### Native Windows exact-source verification (2027-01-02)

[Windows hosted job 164849614822, run 53232810322](https://github.com/linzhelan/omp-studio-rust/actions/runs/53232810322/job/164849614822) succeeded. Source `7276ee4dd7c59de54cce0ac7fcba03888c915a26` plus test-only marker commit `cfd38327edccca2ffb40de3d914092c919a5b434`; separate workflow branch exact validation commit `86d8943e11630d189d413c2e2de0668ef5bb43f6`. Clean app rebuild, formatting, Windows cargo check all targets and targeted plugin tests (3 passed, 2 ignored). Downloaded the pinned official Windows x64 `omp-windows-x64.exe` (394,484,480 bytes, SHA-256 `0fa3f975f36b6a82bdf4d5b5bb0dd9250e88934a2f599f7c180481d374735e04`). Actual isolated **compiled Studio** test `actual_native_scoped_mutation ... ok`, 1 passed, 0 failed, 5.19 s, 192 filtered. A fresh proof marker written by the test body after assertions and read by the Python fixture establishes actual execution even with the Windows GUI subsystem. All three native CLI proof lines passed; same-name other scope registry and runtime lock byte boundaries, unsafe npm project flag and stale guard verified on Windows. Earlier Windows run's subprocess exited successfully but had no explicit test output; this strict rerun fixed evidence rather than assuming zero-test success. No production data or settings. This is command-path verification, not interactive Windows GUI rendering.

[Actual integrated Linux GPUI acceptance and screenshots](PLUGIN-SCOPED-GUI-SMOKE.md) separately document the real high-level user entry, confirmation/cancel, project/global isolation, stale rejection, and refresh.
