# Historical Phase11 preview warning only

This branch prepares an explicit metadata-only update, not authorized to run.
The exact old experimental release tag, original release note SHA256
82f8dc2c197287d676657fe00b1c50c784819d746069be3736036a93666e9481 (from
the proven promotion source), release state/name/target, exact expected eight
asset names and PE/ELF size+digest are checked. All current asset IDs, digest,
size, name, state snapshotted immediately before and after. Append reviewed
historical preview warning only; original body preserved exactly. No asset/tag,
latest, title or release status update. GitHub body PATCH not claimed atomic CAS;
root must avoid concurrent release note edits. Public release page confirmed
original published note and pre-release state; unauthenticated REST read
403, so authenticated workflow resolves and verifies exact release ID live.
If prior body or assets changed, refuse, no overwrite.

Do not trigger until separate root authorization. On this branch only create
one same-tree nonforce child with exact message
`release-note: WARN_PHASE11_EXPERIMENTAL_STRICT_PREVIEW`
(or manual exact confirmation value on this branch, default workflow registered).
Any ordinary prep push skips write scope. No main changes, no metadata edits or
other release operations performed while preparing.
