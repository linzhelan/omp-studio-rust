# Strict coding capabilities — security review and proposed roadmap

**Status: design / not implemented.** This document does not enable a runtime,
collect credentials, approve a command, or assert that the proposed tools are
available. The review is static; no new model requests, commands, builds, or
credential experiments were run for this document. The existing pinned runtime
and all release/GUI gates are unchanged.

## Decision

当前严格模式的安全边界是专用加密凭据库、限定模型目标以及逐次批准的文件
read/write。它不是 OS 沙箱。不要把普通 Bash/MCP 直接加入严格模式白名单。
优先实现不启动子进程的项目文件枚举、搜索、精确编辑和显式恢复；真正的命令
运行需要独立、无凭据的执行边界及实际验证，不能把仅有环境变量过滤或用户审批
说成同用户 OS 隔离。

| Capability | Current reviewed Phase12 native contract | Next step (not implemented) |
| --- | --- | --- |
| Model key at rest | Dedicated per-profile OS vault; encrypted credential DB | Preserve existing strict lifecycle; do not introduce env/argv key injection |
| Project text read/write | Approved whole-file read/write only | Shared path/ignore policy, byte hash, exact bounded review |
| File enumeration/search | Not on strict tool surface | Narrow in-process glob/list and literal grep |
| Edit / patch | No native strict edit tool | Single-file exact replacement against approved preimage |
| Undo / restore | No strict file recovery guarantee | Explicit bounded in-memory recovery; no automatic rollback |
| Shell, build, test, MCP | Not on strict tool surface | Separate credential-blind execution boundary; do not enable stock Bash under strict label |

## Evidence reviewed

- Native Phase12 dedicated-v2 source is pinned for this review to
  [5186987c4c0d750bfdf8f30e9c69f0acb84412a5](https://github.com/linzhelan/omp-studio-rust/tree/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2),
  with [patch blob 19fc5764](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch); upstream OMP v19.9.2 commit
  [7b1cdd452dae9650787ed1a42058ea1ee646d643](https://github.com/can1357/oh-my-pi/tree/7b1cdd452dae9650787ed1a42058ea1ee646d643).
  The branch README describes its synthetic source/hosted verification and
  explicitly states no production release or GUI enablement. This is not a
  review of a shipped arbitrary OMP binary.
- [Phase12 patch lines 1184–1212](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L1184-L1212) verifies the live vault
  and permits only a bounded literal prompt, negotiation, state queries and
  abort. Raw RPC bash, shell prefix, slash command, attachments and arbitrary
  host-tool commands are not permitted.
  [Lines 1296–1345](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L1296-L1345) select only the reviewed provider and
  model origin; read the stored literal only inside the trusted runtime;
  attest capability version 2 with exactly read/write (or no tools).
  [Lines 1347–1375](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L1347-L1375) implement a JS fetch route guard, not
  an OS firewall.
- [Phase12 patch lines 2013–2017](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L2013-L2017) force native
  `always-ask` and explicit prompt (or existing deny) for read/write.
  [Lines 2068–2127](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L2068-L2127) link actual tool call and approval
  dialog, strip broad grants, and authorize exactly one call. Abort clears
  pending authorization. [Lines 834–953](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L834-L953) implement the
  project-bound strict file execution helpers; [lines 2276–2321](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L2276-L2321)
  branch at the beginning of native read/write execution, before ordinary
  implementations.
- Prior actual disposable tests:
  [environment inheritance and Windows Credential Manager negative isolation proof](https://github.com/linzhelan/omp-studio-rust/blob/47ad1a97766981292f4053949ad3f692c24c974e/experiments/env-vault-isolation/README.md).
  The official Linux OMP v19.9.2 fixture with a synthetic environment-referenced
  key demonstrated inheritance to native bash, an extension, MCP stdio, and
  explicit RPC bash even with readonly launcher flags. The separate
  [actual Windows runner](https://github.com/linzhelan/omp-studio-rust/actions/runs/53218151514/job/164802260192)
  demonstrated a different process under the same user can read a *known*
  disposable generic Credential Manager target. These are negative isolation
  results, not a test of the new proposals or real user credentials.

## Why ordinary OMP permission hooks are not a shell isolation boundary

Official upstream interfaces exist:

- [Tool approval types](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/agent/src/types.ts#L1081-L1117)
  allow read/write/exec tiers and dynamic per-call approval decisions.
- [Approval mode tiers](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/approval.ts#L213-L218):
  `always-ask` allows read-tier operations without a prompt. The
  [resolution order](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/approval.ts#L421-L550)
  includes tool explicit decisions and per-tool user policy; tool-level allow
  or prompt can outrank user policy other than deny. Native
  [presentApproval](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/approval.ts#L967-L987)
  associates the call ID with the host prompt; [requestApproval and labels](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/approval.ts#L1240-L1300)
  support one-time, session and folder grants. Unknown choices deny.
- [BashTool.approval](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/bash.ts#L872-L924)
  analyzes command patterns and classifies tool-command traffic as read.
  Merely setting `always-ask` or a per-tool prompt is not a separate mandatory
  execution gate for every resulting operation.
- [Bash tool session env](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/bash.ts#L1234-L1249)
  includes session/journal identity; [service and persistent shell paths](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/bash.ts#L2177-L2197)
  can inherit session seed state; [interactive/ordinary execution](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/bash.ts#L2387-L2425)
  also integrates mounted tool commands, URL filesystem, background jobs and
  other hooks. [Executor preflight](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/exec/bash-executor.ts#L936-L954)
  runs rc snapshot and direnv concurrently; [persistent env](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/exec/bash-executor.ts#L1044-L1061)
  and [command execution](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/exec/bash-executor.ts#L1191-L1217)
  are not a minimal isolated subprocess API.
- [Spawn environment](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/utils/src/procmgr.ts#L32-L46) starts from
  captured/live Bun env, while [dotenv filtering](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/utils/src/env.ts#L155-L249)
  deliberately preserves launcher-owned values. This is not a secret
  allowlist. [Direnv](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/exec/direnv.ts#L231-L282)
  can load repository and ancestor environment scripts. [Shell snapshot](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/utils/shell-snapshot.ts#L286-L306)
  launches a shell and captures startup state.
- The dedicated-v2 vault name is namespaced by a **public** random profile ID;
  namespacing does not make an OS-user credential app-private. A process under
  that same user can potentially access the encrypted DB, OS vault, ordinary
  home credentials or parent process. Even a clean environment does not prove
  denial of filesystem, OS credential APIs, process inspection, or network.
  Approval of a command cannot safely imply approval of all transitive
  behavior of an interpreter, compiler, build script, package hook or binary.

Thus do not reuse regular BashTool or expose raw RPC bash / `!` in strict mode.
The minimum viable future command feature would be an explicit **one-shot**
runner, not a stock interactive shell: immutable typed argv (no string shell
interpolation), reviewed absolute executable identity, canonical project cwd,
timeout/output limits, explicit per-call approval bound to exact args and
effective execution context; deny unknown or oversized payloads. Construct a
fresh positive environment allowlist with no model key, vault marker, ordinary
credential path, session file, auth broker, inherited env, rc/direnv, persistent
state, virtual tool mounts, services, background jobs, or automatic retry.
Use a separate restricted OS identity or independently demonstrated execution
boundary that cannot use the model/ordinary credential stores or inspect the
trusted process, allow only explicitly scoped project files, bound descendants,
and deny or explicitly authorize network. Keep model authentication in the
trusted process, not a passed token/key. Same-user process access remains a
limitation unless independently proven otherwise on each platform. A
restricted token, job object, isolated HOME, or env filtering alone is not such
proof. If this is not feasible, keep shell disabled in strict mode; a separately
named, user-opted-in trusted execution mode must explicitly explain its
different guarantees and must not be represented as strict safe execution.

## Proposal A — shared strict path policy (prerequisite)

Current `allowedRelative` / `resolveTarget` / `readPlain` (patch
[844–918](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L844-L918)) reject hidden/dot components, absolute/URL/drive
paths, various sensitive names and suffixes, symbolic links, non-regular and
multiply linked files, oversized files, invalid UTF-8/NUL, and the exact
stored API key. They check canonical project/parent path and stable file
identity. **They do not implement a general project .gitignore policy or
generic secret detection.** An ignored ordinary text path can still pass
these checks today; don't retrospectively claim it is excluded.

Proposed common `strictPathPolicy` for read/write/edit/glob/grep/restore:

1. Verify live dedicated profile, root identity, exact session/project scope
   and approved canonical relative path. Refuse aliases, traversal, URL,
   device/alternate stream names, Windows short-name/reparse escapes, and
   any descendant outside the canonical root. Walk parents without following
   symbolic links/reparse points. Revalidate before open and publication;
   compare actual file handle identity, size and byte hash. Do not claim
   protection against arbitrary concurrent same-user filesystem attacks.
2. Apply consistent deny rules for hidden files and directories, .git,
   dependency/build/cache directories, key/credential/token files, known
   sensitive path components, non-text/binary/archives and stored-key matches.
   Require bounded checks of untrusted ignore rules with gitignore semantics
   for root and nested .gitignore/.ignore; forbid model overrides and refuse
   on unsafe/unreadable/ambiguous rules. Treat rule files only as policy inputs;
   never expose them or their contents as tool output. Do not probe ignored
   directories to report otherwise-hidden matches. Require all operations to
   honor the same current rules. These filters are defense-in-depth and not a
   general-purpose secret detector.
3. Bound traversal depth, entry/file count, total bytes read, per-file bytes,
   output, elapsed time and cancellation. Fail closed on incomplete safety
   checks; label legitimate result truncation without implying completeness.
   Output path metadata and text only after applicable scope approval and
   per-file checks; skip or report refusal without revealing skipped sensitive
   content or names.
4. Existing Studio no-Git snapshot code provides useful reference invariants
   (not the whole snapshot system): [nofollow and stable bounded reads](https://github.com/linzhelan/omp-studio-rust/blob/a2922aa5b55a328f0cb1f49715914ca407dddfe5/src/timeline/snapshot/plain.rs#L247-L404),
   [bounded ignore rules](https://github.com/linzhelan/omp-studio-rust/blob/a2922aa5b55a328f0cb1f49715914ca407dddfe5/src/timeline/snapshot/plain.rs#L480-L561)
   and [recovery revalidation](https://github.com/linzhelan/omp-studio-rust/blob/a2922aa5b55a328f0cb1f49715914ca407dddfe5/src/timeline/snapshot/plain.rs#L705-L744).
   Do not invoke external Git as a shortcut for strict-mode traversal.

## Proposal B — first-class narrow native tools

Use the real OMP registry, but strict-only factory implementations and schema.
[BUILTIN_TOOLS factory map](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/registry.ts#L647-L678)
includes `read`, `write`, `edit`, `glob`, and `grep`. [Tool planning](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/registry.ts#L733-L758)
and [creation](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/registry.ts#L975-L1035)
support explicit names and restricted tool names. Existing tool classes use
`AgentTool` and omptype schema. Add narrow factories selected only for a new
strict capability, with explicit tool approval policy, immutable authorization
at execution boundary, and a dedicated schema/description; leave the ordinary
tool factories untouched. Reusing names minimizes registry churn only when
their strict descriptions and arguments are accurate; if adding a new
`list` name, update the built-in name registry as well as exact allowlists.
Never instantiate ordinary tool code as the strict fallback.

Do **not** reuse stock glob/grep implementations: [glob arguments and traversal](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/glob.ts#L39-L49)
allow caller ignore/hidden overrides; [grep uses URL routing](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/grep.ts#L636-L649)
and [probes ignored matches after an empty search](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/tools/grep.ts#L1106-L1137).
The strict replacements must be in-process and local only:

- `glob/list`: bounded relative directory scope (including a distinct
  validated project-root sentinel), bounded simple filename pattern or
  immediate listing, fixed recursion limits, no arbitrary glob expressions
  that escape scope, no hidden/ignored override. Display scope and result
  limit before approving the invocation. List only validated entries;
  do not return sensitive path names as hints. No external commands or
  internal URL handlers.
- `grep`: bounded literal substring and approved directory/file scope,
  fixed bounded results and line numbering. No arbitrary regex, code
  execution, remote fetch, context expansion, external process, or
  ignored-file existence test. Use common strict per-file read. Do not
  reveal skipped content; explicit case handling if supported.
- Both consume a one-use approval token before walking/reading, recheck
  live profile/root and path safety throughout, and provide truthful
  bounded output. Scope-wide read/search exposes content to the reviewed
  model, so approval UX must explain this explicitly.

Every new capability requires new exact attestation, launch argument
whitelist, strict tool-surface matcher, RPC request and result schema,
and host wire/review handling. Native and host both validate closed argument
shapes, one-use tool-call ID+digest, profile/session/root, and reject
unsolicited or reused IDs, broad grants, malformed/oversized review, stale
approval, and abort. Update the Phase12
[authorization branch](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L863-L879) and
[RPC UI dialog linkage](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L2068-L2127), not stock permissions alone.
Use a new reviewed artifact pin/capability version, not a silent upgrade of
the existing v2 capability.

## Proposal C — exact edit first, then recovery

Stock OMP edit is richer than the strict allowlist:
[schemas](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/edit/schemas.ts#L3-L59) include
create/delete/rename, patch scripts and auxiliary model magic edit;
[remote resolution](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/edit/index.ts#L1090-L1143)
can fetch remote mirrors; [remote write](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/edit/index.ts#L1283-L1303)
can update remote targets. Avoid the ordinary edit engine, streaming previews,
LSP hooks, remote URL resolution, fuzzy/ambiguous replacements, and shell
apply_patch. Prioritize simple exact single-file modifications.

**Proposed strict schema:** `edit({path, expected_sha256, old_string, new_string})`
(exact keys only). Old string nonempty and occurs exactly once; replacement
literal with bounded sizes. No replace-all, delete, rename, create, multi-file,
fuzzy hunk, external code or implicit normalization. A native read response
should attest raw byte SHA-256, not just file metadata; model supplies the
expected hash only after an approved read.

1. Before offering edit approval, validate previously approved preimage
   evidence for that exact file/root/session (otherwise prompt for explicit
   read), safe current file, raw SHA-256 and unique literal occurrence. Compute
   exact before/after byte hashes. Reject a stored key in any path/old/new/
   resulting bytes and apply shared path policy. No extra unapproved file
   content may be exposed to model or UI.
2. The strict approval view identifies project path, bytes/lines and hashes,
   exact deletion/insertion context and complete bounded escaped change
   (visible control/trailing whitespace). The user sees what is modified,
   not just a generic command label. Write/edit require explicit review
   acknowledgment; if faithful display exceeds a bound, deny, never truncate
   then approve. No auto approval from an old review.
3. Native authorization binds immutable full edit arguments, path, expected
   pre/post hashes, exact call ID and profile/session/project. Host verifies
   the same shape and links the response to that exact review. Consume
   one-use token and recheck live vault, canonical target, path/ignore policy,
   exact current bytes/hash/identity and abort immediately before publication.
   Refuse stale or mismatching preimage; never guess or retry.
4. Preserve BOM, CRLF, final newline, Unicode exactly; hash raw bytes and
   reject malformed/non-roundtripping UTF-8 rather than hashing displayed
   text. The current `readPlain` [TextDecoder call](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L903-L918)
   needs explicit BOM behavior for exact editing. Stage using
   [existing strict write pattern](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L927-L953):
   unique exclusive temp, fsync, identity/preimage recheck and atomic
   publication; ensure final bytes match posthash, clean temporary files
   and distinguish unknown outcome from success. Validate no overwrite of
   a concurrently created file; keep explicit caveat concerning hostile
   same-user races.

**Proposed initial recovery**: bounded in-memory, per-session/project/file
journal of exact approved write/edit preimages and resulting posthashes.
Retain a preimage only for a positively confirmed publication of a previously
existing verified text file; clear on close/failed session/vault loss/limits.
No broad snapshot scan, model access to backup bytes, clipboard, ordinary
Store, or plaintext recovery copies on disk. Existing-file restore only in
first iteration (no implicit deletion of a newly created file). Restore is
a distinct explicit user action with complete bounded review and an exact
current posthash/identity check; fail closed on intervening edits, changed
ignore rules, stale/mismatched session, or missing history. Reuse the same
atomic publication, root and live vault checks. No automatic rollback,
no restore after close/restart, no promise that memory is isolated.
Do not broaden existing normal-mode snapshot behavior; its
[capture](https://github.com/linzhelan/omp-studio-rust/blob/a2922aa5b55a328f0cb1f49715914ca407dddfe5/src/timeline/snapshot.rs#L624-L643)
persists serialized state and its [Git path enumeration](https://github.com/linzhelan/omp-studio-rust/blob/a2922aa5b55a328f0cb1f49715914ca407dddfe5/src/timeline/snapshot.rs#L380-L452)
runs external Git commands. It is not an appropriate strict-mode default.

Durable strict recovery would be a later capability: explicit retention and
deletion policy, isolated authenticated encrypted snapshot format with
separately reviewed cryptographic lifecycle; no plaintext backup by default.
Test crash/partial publication, key loss, restart, cleanup and recovery
authorization. Do not claim durability until proved.

## Acceptance gates — all proposed changes pending

Use disposable synthetic projects and synthetic credentials only; do not
touch existing accounts, credential slots, real projects or commercial
models. Extend the native Phase12
[file helper test](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L3117-L3147) and
[local model RPC file-tool fixture](https://github.com/linzhelan/omp-studio-rust/blob/5186987c4c0d750bfdf8f30e9c69f0acb84412a5/experiments/omp-v19.9.2-strict-dedicated-v2/strict-dedicated-v2.patch#L2858-L2985).
Then extend actual bundled Windows/Linux tests, the host adapter and native
GUI tests to the new exact capability/pin.

| Area | Required real evidence before enablement |
| --- | --- |
| Registry / protocol | Exact new strict tool list in ready/state; stock unchanged; reject unsupported raw frames, shell, MCP, extension, session/model switch and broad approval |
| Approval | Actual local model issues tool; denied/closed/aborted/replayed/stale/mismatched calls perform no operation; positive one-time identity-bound call only; reject oversize and ambiguous preview |
| Path policy | Synthetic parent/target symlink, junction/reparse, hardlink, traversal, device/alias/ADS, hidden and ignored/sensitive paths, rule changes, oversized/binary/malformed UTF-8; unchanged external fixture bytes and no skipped sensitive result |
| Glob / grep | Approved bounded scope, literal search, deterministic bounds and truncation indication, cancellation, ignored-name non-disclosure, no subcommands/URL/network |
| Edit | Exact old hash and unique occurrence, BOM/CRLF/Unicode/final-newline preservation, stale/preimage mismatch, input limits, abort, atomic write confirmed, no changes on rejection |
| Restore | Actual explicit review + matching posthash roundtrip; reject intervening modifications, changed ignore/scope, replay or missing preimage; no automatic restore and no plaintext persistent backup |
| Shell (separate later gate) | Actual OS-level isolation tests with synthetic credential: exact approved argv and no auto commands, clean env/argv, vault and ordinary profile access denied, no same-user trusted process inspection, bounded descendants, controlled network, unknown outcome and cleanup; no stock fallback |
| Release | Source tests/typechecks, verified bundled Windows/Linux runtime provenance, host adapter + real GUI checks on exact final artifact, independent security review, explicit production gate. Previous source/GUI tests do not establish new capability. |

Until such evidence exists, present these as proposals only. The currently
reviewed strict v2 runtime remains file read/write only; no claim of complete
AI coding capability or OS-level isolation.

### Local final-candidate read-only review receipt (not restore)

Strict v3's successful edit result is a **metadata receipt**: native
`studio-strict-literal-edit-v1` in both content and details supplies relative
path, before/after SHA-256 and byte lengths. The host checks the actual
authorized call and equality with its preview. This is not an authenticated
postpublication file identity or a live path/vault authority. A matching
hash alone cannot establish that the exact approved file is still the same
object (for example, a same-content replacement), and the approved model
`strict_edit` tool is not a user-authenticated restore operation. Reissuing a
model prompt or directly writing through the host would not reuse the
native path/ignore, live vault, identity and one-use publication checks.
The ordinary mode's persistent snapshot workflow is available when a
snapshot was actually captured before the relevant ordinary-mode operation;
it is not a retroactive backup of a strict session.

The local candidate therefore adds a **read-only latest confirmed review
receipt**, not Undo/Restore. Only after explicit one-time approval and the
matching verified native result (same host-observed tool-call ID and exact
preview) is the previously rendered complete escaped JSON eligible to be
redisplayed. It is hidden by default until explicitly expanded in the ready
session, shows original fragment/hash metadata only, and never becomes a
model prompt, clipboard action, or a new filesystem write. It is not a
fresh disk read and cannot indicate whether another process changed the
file. No full preimage or persistent snapshot is kept. The bounded JSON
holder zeroizes on drop; temporary UI rendering copies and process memory
are not claimed to be isolated or comprehensively erased. A new task,
new tool approval/result, refusal, failed/stopped/closed session or explicit
clear drops the receipt; there is no recovery or review after restart.
No native protocol permission, credential handling or file write path has
changed. The proposed authenticated native user recovery capability remains
unsupported pending separate native interface/identity and actual publication
verification.

Local static formatting and two focused receipt tests cover exact successful
correlation, stale call ID, mismatching metadata and empty/oversized input.
The same source module was compiled and run offline with the locked
zeroize 1.9.2 and a matching synthetic metadata struct in a separate target;
full app compile and Windows actual UI click/verification remain pending.
The existing hosted synthetic v3 GUI fixture adds explicit assertions for
success-only review, hidden default, and clearing on a later task; the
extended fixture has not yet run on a Windows desktop.

### Post-0.1.12 read-only fragment comparison

The published marker27 v3 contract still exposes model-driven one-use
`strict_edit`, not a native authenticated user undo command. Successful
receipts verify preview path, SHA-256 and byte lengths, not live post-edit
file identity or an authority to restore an earlier state. An automatic
inverse edit, direct host write, stored prompt replay, Shell/MCP extension,
or broadening authorized commands does not substitute for native authorization.

Within the existing successful read-only receipt, the explicit review
expansion now presents separately labeled **replacement before** and
**replacement after** string tokens, preserving the exact ASCII JSON escapes
and enclosing quotes from the original approval. The full authoritative
review JSON remains below these views. Spaces, CR/LF, escaped quotes,
backslashes, Unicode and invisible characters remain visibly escaped; an
empty replacement is displayed as `""`, not omitted. The helper borrows
bounded slices from the existing zeroizing holder and does not decode the
fragments, create another retained data store, or access the file. Unknown
or malformed display shapes fall back to the complete existing original
JSON rather than a guessed comparison. Display copies are ephemeral; memory
isolation is not promised. This is not a full-file diff, live filesystem
check, recovery/snapshot, clipboard action, or transmission to a model.
Receipt visibility remains opt-in, and existing clearing rules are unchanged.

The new focused synthetic tests cover exact tokens and adversarial delimiter
lookalikes within escaped strings, CR/LF, Unicode/surrogate escapes, empty
replacement and unexpected display shapes. The existing Windows hosted
v3 fixture also asserts the separate tokens match the successful reviewed
edit and remain hidden by default. Full compilation and the actual native
GUI fixture still require final verification; no new native capability or
credential behavior is asserted.

Local verification: Rust 1.101.0 `cargo fmt --check` and
`git diff --check` pass. An independent offline harness compiles the exact
receipt module against locked `zeroize` 1.9.2 and matching synthetic preview
metadata; all four receipt tests pass, including both new comparison cases.
The full GPUI application and actual Windows native fixture remain separate
acceptance gates.
