# Git worktree management

Open the **Git → 工作树** tab in a selected repository root. Studio reads `git worktree list --porcelain -z` (a real structured Git protocol, not parsed display columns). Each entry shows the registered path, full HEAD, branch or detached HEAD, primary/current indicators, lock and prunable reasons. Spaces and newlines in the protocol are not split; control characters are escaped for display. Non-UTF-8 or unrecognized records fail closed with an error instead of presenting a possibly altered path. Bare and stale/prunable records cannot open or remove. Locked or detached entries can be opened if their actual local registration and identity are verified, but cannot be removed through Studio. Existing creation still uses `git worktree add -b` and an explicit branch/path.

**打开为项目** re-reads registration and confirms exact selected HEAD, branch and flags, canonical path, worktree root and common repository identity; then uses the normal project switch with existing editor/draft save guards. No automatic checkout or branch change occurs in the original worktree.

**移除工作树… → 确认移除** is intentionally conservative. It removes the selected directory, not its branch. It is unavailable for primary/current/locked/prunable/bare/detached worktrees. Detached HEAD is refused even when clean because unique commits may otherwise become unreachable. The confirmation is tied to a specific path and Git state, not a row number. Studio refuses dirty editors, related active agent/approval/fork or pending snapshot operations, active terminals, nested Studio projects, and target sessions (including historical/archived sessions so drafts and rollback points cannot silently become orphaned). Both source and target projects are I/O-locked until the operation completes. Existing project navigation respects those locks.

After explicit confirmation the worker again verifies the exact local registered row, common repository identity, canonical independent directory, no symlink/reparse-point ancestor, no overlapping worktree, no hidden index flags (skip-worktree/assume-unchanged), no submodule entries and no staged/unstaged/untracked **or ignored** data. Ignored data may contain valuable files even when regular Git status appears clean. It invokes only ordinary `git worktree remove -- <registered path>` with fsmonitor disabled; never `--force`, automatic prune, raw recursive deletion, or branch deletion. Only success removes the exact recent project location. If Git rejects, Studio preserves the directory and shows the error. Local external processes can race Git or manipulate filesystem state; Studio does not claim filesystem transactions or protection against deliberate concurrent external modification. For advanced operations use system Git intentionally.

## Actual independent validation

Git 2.56.1, Linux, isolated disposable local repositories; no network, credentials or existing repositories were modified. Real Rust module test harness: **6 passed / 0 failed**:
- NUL-delimited paths/reasons, SHA-1/SHA-256, malformed/unknown/invalid bytes rejection.
- Real branch/worktree creation, registered open validation, current/primary removal refusal, clean non-forced removal, branch preserved and primary tracked file unchanged.
- Dirty tracked, untracked, ignored, assume-unchanged, skip-worktree, locked and stale state refused.
- Unregistered or replaced target rejected.
- Actual detached HEAD and prunable metadata demonstrated, removal refused.
- Actual Unix symlink replacement refused while original data remained.

Changed Rust source passes Rustfmt check. The independent core harness uses the actual Git CLI and Rust module, with only the process-window wrapper replaced by standard std::process::Command outside the full app. Full GPUI compilation, click-through and Windows verification are not yet claimed in this independent test.

