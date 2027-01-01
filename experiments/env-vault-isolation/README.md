# Environment reference + namespaced Windows Credential Manager: negative isolation experiment

**Do not enable this as a production credential feature, including the current readonly/plain-chat mode.** No production source, account configuration, or existing credential store is modified by this experiment.

## Finding

A custom stock OMP v19.9.2 provider can reference an environment variable by name using its documented model configuration, e.g. `auth: apiKey` and `apiKey: STUDIO_FIXTURE_PROVIDER_KEY`. Windows Credential Manager can hold a namespaced generic credential at rest, so Studio would not need to save the literal key in its own normal configuration. This does **not** protect the key after the launcher supplies it to the OMP process.

The pinned source deliberately preserves inherited, launcher-owned environment values in child shells. It removes project dotenv-sourced values and certain Git location overrides, not arbitrary launcher secrets. MCP stdio server specifications call `workerEnvFromParent`, which snapshots all string-valued parent environment entries other than Git location overrides. User extensions run in the OMP process and can directly access its environment. Namespacing a Windows generic credential is not an application ACL; another process running as the same user can read a known target.

Official upstream at [v19.9.2 commit 7b1cdd4](https://github.com/can1357/oh-my-pi/tree/7b1cdd452dae9650787ed1a42058ea1ee646d643):

- [Environment filtering](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/utils/src/env.ts): `filterProcessEnv`, `filterChildShellEnvInternal`.
- [Worker inheritance](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/subprocess/worker-client.ts): `workerEnvFromParent`.
- [MCP child specification](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/mcp/client.ts): `buildServerSpec`.
- [Extension loading](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/docs/extension-loading.md).
- [Native RPC shell](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/modes/rpc/rpc-mode.ts): `case "bash"` calls `session.executeBash` independently of LLM tool availability.
- Windows [CredReadW](https://learn.microsoft.com/en-us/windows/win32/api/wincred/nf-wincred-credreadw) and [CredWriteW](https://learn.microsoft.com/en-us/windows/win32/api/wincred/nf-wincred-credwritew) operate on the credential set associated with the current logon token.

## Real stock runtime verification (Linux x86_64)

Executed with the official OMP v19.9.2 Linux x64 binary, SHA-256 `736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f`. Each case used a new disposable home, project, agent configuration, synthetic key and loopback-only mock model. Child environment was built from scratch with local proxies denied and loopback exception. No real provider, account, existing user configuration/credential database or keyring was contacted. The mock verified the exact fake Authorization bearer, but the shell/extension/MCP probes returned only the SHA-256 of the synthetic key; the key was never printed or included in tool arguments. The known, local-only bash tool operation was explicitly approved if requested; unknown approval requests were cancelled.

| Boundary | Actual result |
|---|---|
| Custom model provider resolves named env reference | PASS: exact synthetic bearer reached only the local model server |
| Tool mode, real native approved bash | **ISOLATION FAIL**: exact fake key reached subprocess |
| Tool mode, user extension | **ISOLATION FAIL**: exact fake key readable in process |
| Tool mode, enabled local stdio MCP | **ISOLATION FAIL**: exact fake key reached MCP subprocess |
| Studio readonly startup flags | Provider auth succeeds; auto extension and auto MCP in this fixture did not start |
| Same readonly flags, explicit native RPC bash with excludeFromContext=true | **ISOLATION FAIL**: exact fake key reached subprocess |
| Same readonly flags, ordinary user-facing native `/mcp test fixture` | **ISOLATION FAIL**: exact fake key reached MCP subprocess |

Read-only flags matched Studio's launch path: `--no-tools --untrusted-project --no-extensions --no-skills --no-rules --no-context-files --no-lsp`. Suppressing automatically discovered tools/extensions is not the same as an isolated credential channel. Native commands remain available.

Scanning the disposable directories after shutdown found no literal synthetic bytes in files up to 64 MiB; one large native-addon file was skipped per case. That limited scan is **not** proof of permanent at-rest security: it does not cover all OS storage, swap, memory, dumps or later credential use.

Reproduce the negative test without any real key:

```sh
python3 scripts/credential-env-isolation-smoke.py /absolute/path/to/verified/omp
```

Exit 0 means the expected negative security results were reproduced, **not** that credential isolation passed.

## Windows generic credential experiment

`wincred-probe.rs` is a standalone Windows-only synthetic proof, not a production vault helper. It uses the Windows APIs directly with a fresh randomized, namespaced disposable target. It refuses a collision, creates a local-machine-persisted generic credential holding random synthetic bytes, reads it in the original process, then launches the same executable as a separate same-user process with only the nonsecret target name. The child reads and hashes the OS-store value, the parent compares the synthetic hash, then zeroes buffers and removes the unique slot; absence is verified. There is no OMP vault access, real key, model connection, or profile modification. Windows x64 cross-type-check completed, and the [actual Windows runner job](https://github.com/linzhelan/omp-studio-rust/actions/runs/53218151514/job/164802260192) completed successfully at commit `64046fe` (rustc 1.100.1). The native job confirmed that the unique synthetic generic credential was written, read and deleted; a different same-user child read exactly the synthetic value using the namespace target alone. It confirmed that no existing OMP vault slot was read, created, replaced or migrated. This is a positive OS-store roundtrip and a negative application-isolation result, not authorization to enable secret injection.

## Decision

Reject OS-vault-to-environment injection for tool mode **and current readonly mode**. It is not a viable secure GUI route for fresh Windows profiles. An honest current restriction is no production GUI secret collection; retain official user-controlled login and existing environment-name configuration with the established process-inheritance caveat. A future design would need a separate trusted process boundary and verified lifecycle, not just credential persistence, obscuring the namespace, setting an obscure environment variable name, masking text in the GUI, or clearing Studio's own process environment. Do not silently substitute this path for the experimental strict encrypted import.
