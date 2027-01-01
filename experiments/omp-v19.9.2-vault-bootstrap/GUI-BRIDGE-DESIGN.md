# Minimal Rust bridge / GUI integration design (not enabled)

The branch deliberately has no Studio runtime code changes or real key input field. A later GUI must not call ordinary `omp auth import` as a fallback. Even verified Windows bundled execution is not proof of credential lifetime protection.

## Gating and transport

Use explicit states such as `NoTrustedPatchedRuntime`, `UnsupportedProtocol`, `VaultUnavailable`, `FreshProfileNeedsBootstrap`, `LegacyOrAmbiguousProfile`, and `ReadyForOneEncryptedWrite`. Never display a password field until the intended, signed and hash-pinned patched executable and **effective local profile** are verified, platform vault readiness is established by the runtime's own fail-closed protocol, and future ordinary-runtime downgrade risks have been resolved or disclosed appropriately. This research artifact is unsigned, test-only and not an accepted production hash.

A narrow Rust transport, only behind the trusted artifact gate, should use an absolute verified runtime path, an exact argument array, bounded pipe transport and an explicit result enum.

```rust
enum EncryptedCredentialResult {
    InitializedFreshDatabase,
    EncryptedWriteCommitted,
    UnavailableOrUnsupported,
    RefusedLegacyOrAmbiguousProfile,
    CancelledOrTimedOut,
    Failed,
}
// Conceptual internal signatures; the type must be constructed only via a
// signed release manifest/file identity verifier, never an arbitrary PATH entry.
fn bootstrap(runtime: &VerifiedPatchedRuntime, scope: &VerifiedLocalProfile)
    -> Result<EncryptedCredentialResult>;
fn import_one(runtime: &VerifiedPatchedRuntime, scope: &VerifiedLocalProfile,
              provider: &ProviderId, key: Zeroizing<String>)
    -> Result<EncryptedCredentialResult>;
```

- Verify Authenticode trust and an accepted SHA-256/signature from the explicitly approved manifest, plus exact capability/version. Keep Windows file identity stable between verification and process creation (non-reparse/canonical path; hold a handle denying write/delete where supported). A user-selected arbitrary executable or generic runtime reporting its own version is not a trusted key recipient.
- Bootstrap command has no secret: fixed args `["auth","bootstrap","--require-encryption"]`. Key write command uses fixed args `["auth","import","--require-encryption","-"]`; one bounded JSON document through stdin only. Never embed a key in an argument, env var, shell command, stock `!command`, config, attachment, transcript or temporary file. Close stdin after writing.
- Use a neutral dedicated cwd and explicit vetted profile path, not the currently selected source project. Reject ambiguous overlay/broker or disabled encryption state rather than silently override it. Keep only necessary platform environment variables for this user/OS vault and runtime; never pass ambient provider tokens. No shell, fallback executor or generic import.
- Use a real public masked input component, not just masked display over a persisted ordinary draft. Keep API-key content out of clipboard automation, logs, persistence, telemetry, tool output and crash context as much as the framework permits; use zeroized owned buffers when possible, noting runtime/framework copies cannot be guaranteed erased. Clear input after explicit completion/cancellation. Never echo a provider-supplied secret. Memory/same-user attacker protection is not at-rest encryption.
- Enforce deadline/cancel through bounded async stdin write and child-process lifecycle. On Windows use a process Job Object with kill-on-close for the helper process tree; avoid waiting on an unbounded stdout/stderr drain or pipe write. Do not surface raw subprocess output because an unexpected binary or error might echo input. Prefer a small authenticated-by-artifact machine-readable status protocol with only fixed result codes and no secrets, not regexes on arbitrary diagnostics.
- Unit/fixture tests must pass fake input to a controlled child and assert exact args, no key in environment/args/files/logs, bounded timeout/cancel, no fallback on unavailable/unknown flags, no raw output propagation, and unchanged prior accounts on refusal. Actual Windows CI must validate the trusted/signed packaged runtime, including Credential Manager locked/unavailable states, profile replacement policy and runtime tool process environment.

## Missing shared master key: the correct next protocol

Do not use a check-then-overwrite of the upstream global `sh.omp.agent/credential-key` slot as a "fresh profile key" operation. A per-profile unique random namespace and private profile-identity marker would avoid exposing or replacing a shared slot. New state needs a reservation/no-clobber publish protocol, verified key read-back, and a recoverable pending record; cleanup can delete only its own verified unique uncommitted slot, never a global key. A uniquely named disposable Windows slot has been verified in CI, but that does not give the official engine a new vault namespace or strict lifecycle.

A future patched runtime would have to gate all opted-in profile auth and named-secret open/unlock/replace/refresh/salvage/rekey paths on the profile-specific verified key; preserve ordinary profile semantics separately; disable any plaintext downgrade, ordinary global fallback and ambiguous migration. Normal official OMP must not be pointed to a profile it cannot decrypt. Until that routing and actual signed Windows bundled behavior are proved, a fresh user without an existing verified master key stays blocked, and no GUI should imply otherwise.
