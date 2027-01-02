#!/usr/bin/env bash
# Independently validate authorization before any network/evidence operation.
# Commit authorization must be one ordinary, tree-identical child of event.before.
set -euo pipefail
repo=linzhelan/omp-studio-rust
ref=refs/heads/phase12-runtime-promotion
phrase=PROMOTE_PHASE12_EXPERIMENTAL_STRICT_RUNTIME
[[ "${GITHUB_REPOSITORY:-}" == "$repo" && "${GITHUB_REF:-}" == "$ref" ]]
[[ "${GITHUB_SHA:-}" =~ ^[0-9a-f]{40}$ && "$(git rev-parse HEAD)" == "$GITHUB_SHA" ]]
case "${GITHUB_EVENT_NAME:-}" in
 workflow_dispatch)
  [[ "${PROMOTION_CONFIRM:-}" == "$phrase" ]]
  ;;
 push)
  [[ -f "${GITHUB_EVENT_PATH:-}" ]]
  before="$(jq -er --arg ref "$ref" --arg sha "$GITHUB_SHA" --arg message "release: $phrase" '
    select(.ref==$ref and .after==$sha and .head_commit.id==$sha and .head_commit.message==$message and .forced==false and .created==false and .deleted==false) | .before' "$GITHUB_EVENT_PATH")"
  [[ "$before" =~ ^[0-9a-f]{40}$ ]]
  # No merge, no several-commit push, no changed source/tree as part of
  # authorization; a distinct explicit empty commit is required.
  [[ "$(git rev-list --parents -n1 HEAD)" == "$GITHUB_SHA $before" ]]
  [[ "$(git show -s --format=%B HEAD)" == "release: $phrase" ]]
  [[ "$(git rev-parse HEAD^{tree})" == "$(git rev-parse "$before^{tree}")" ]]
  ;;
 *) echo "Unsupported promotion event." >&2; exit 1 ;;
esac
echo "Narrow explicit branch promotion authorization verified."
