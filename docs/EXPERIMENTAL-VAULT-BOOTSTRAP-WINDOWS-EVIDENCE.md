# Experimental strict fresh encrypted-ready profile bootstrap: Windows CI result

This evidence concerns only the unsigned, isolated bootstrap research branch, not the published Studio or official OMP runtime.

- Source experiment branch: `phase5-vault-bootstrap`
- Verified commit: `94e3774ea9c382ec19125b358e4ba9728e2a0d36`
- Pinned upstream: OMP v19.9.2 `7b1cdd452dae9650787ed1a42058ea1ee646d643`, Bun 1.5.0, original lockfile.
- Combined patch SHA-256: `7d92cdd4114ef2472106c7c2385a719d4db653fe9e8132597e7c7dfa894106e1`.
- Hosted [run 53216380041](https://github.com/linzhelan/omp-studio-rust/actions/runs/53216380041): cross-build [164796672506](https://github.com/linzhelan/omp-studio-rust/actions/runs/53216380041/job/164796672506) **success**, native Windows [164797198009](https://github.com/linzhelan/omp-studio-rust/actions/runs/53216380041/job/164797198009) **success**, completed 2027-01-01 23:31 UTC.
- Local cross-build PE SHA-256: `b34c23fe2aa771a3df5d9d1ce7539deaaa2da1171c7ad7b04434ba6158019e16`, 394523136 bytes; hosted PE SHA-256: `f0a9271e42f148b3179a0f23f25d9e55b93de0fb483a3324edcdd26470d352ce`, 394522624 bytes. Cross-host byte-identical executables are not claimed. PE32+ x86-64, five patch markers, exact official Windows native addon SHA-256 `08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f`, same embedded 58517784-byte frame SHA-256 `1f65e1ac28142304004f638e7a6b2681e1bea521427514653a1d82fe9fa1ed4f`.

## What passed

- Actual bundled Windows PE (`--version` and explicit commands), sterile fake environment, guarded no-vault mode: both strict import and bootstrap fail closed without creating agent.db, echoing fake input, or leaving a fake key in inspected files.
- Windows same-source strict and official auth regressions: **34 passed, 0 failed**. Includes no-vault no-write, successful empty v9 initialization with mock verified existing key followed by sealed strict import, existing and redirected paths rejected, vault change during staging, competing destination preserved, and junction rejected.
- Actual Windows Credential Manager probe: **1 passed, 0 failed**. A unique synthetic disposable entry (never the OMP production/global slot) was verified absent, created, read through a test-spied strict core, used to bootstrap a new empty v9 DB and import only synthetic sealed credentials. After deletion and actual null read, strict replacement and new-profile bootstrap refused; a malformed synthetic master also refused. Previous rows unchanged; fake key/rejected value absent from fixture files; disposable entry removed and verified absent.
- Linux same-source tests 34/34 and two package typechecks also passed.

First hosted run 53215933744 built the PE but rejected an obsolete verification marker string carried over from strict import; the marker was updated to match the actual combined CLI help text and independently verified in a locally built PE before the successful second run. No security/patch code was changed by the verification-only fix.

## Remaining security boundary

The new explicit bootstrap command requires an existing verified shared OS-vault master key. It refuses absent/malformed/changed key, ambiguous/nonempty profile and unsupported filesystems; creates no key and never uses plaintext fallback. A new profile cannot establish that the shared global slot has no existing consumers. We have deliberately not implemented creation/rollback of the shared slot. User credential lifecycle in ordinary stock OMP is not made fail-closed by this opt-in experiment. The successful Windows source vault probe does not replace verification of a future signed production binary with durable strict profile-specific credential routing. No GUI credential input or official runtime replacement, no actual user/profile data, no release, no main branch changes.

See the source experiment's [README](../experiments/omp-v19.9.2-vault-bootstrap/README.md) and [GUI bridge design](../experiments/omp-v19.9.2-vault-bootstrap/GUI-BRIDGE-DESIGN.md).
