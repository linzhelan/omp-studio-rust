#!/usr/bin/env bash
# Only update the exact historical Phase11 release body; no tag or asset calls.
set -euo pipefail
repo=linzhelan/omp-studio-rust
tag=experimental-omp-v19.9.2-strict-phase11
target=798ec2505c4da92381bef82c838e3a9551330c8e
branch=refs/heads/phase11-preview-warning-metadata
phrase=WARN_PHASE11_EXPERIMENTAL_STRICT_PREVIEW
[[ "${GITHUB_REPOSITORY:-}" == "$repo" && "${GITHUB_REF:-}" == "$branch" && "${GITHUB_SHA:-}" =~ ^[0-9a-f]{40}$ && "$(git rev-parse HEAD)" == "$GITHUB_SHA" ]]
case "${GITHUB_EVENT_NAME:-}" in
 workflow_dispatch) [[ "${WARNING_CONFIRM:-}" == "$phrase" ]];;
 push)
  before="$(jq -er --arg branch "$branch" --arg sha "$GITHUB_SHA" --arg message "release-note: $phrase" '
    select(.ref==$branch and .after==$sha and .head_commit.id==$sha and .head_commit.message==$message and .created==false and .deleted==false and .forced==false)|.before' "$GITHUB_EVENT_PATH")"
  [[ "$(git rev-list --parents -n1 HEAD)" == "$GITHUB_SHA $before" && "$(git show -s --format=%B HEAD)" == "release-note: $phrase" && "$(git rev-parse HEAD^{tree})" == "$(git rev-parse "$before^{tree}")" ]]
  ;;
 *) exit 1;;
esac
# Exact prior published release identity and known preserved note.
old="$(gh api "repos/$repo/releases/tags/$tag")"
jq -e --arg tag "$tag" --arg target "$target" '
 .tag_name==$tag and .target_commitish==$target and .draft==false and .prerelease==true and
 .name=="Experimental OMP v19.9.2 Strict Runtime (Phase11)" and
 ([.assets[].name]|sort)==(["omp-windows-x64.exe","omp-linux-x64","windows-bundle-evidence.json","linux-bundle-evidence.json","strict-egress-fenced.patch","strict-runtime-source-recipe-and-notices.tar.gz","promotion-evidence.json","SHA256SUMS"]|sort) and
 ([.assets[]|select(.name=="omp-windows-x64.exe" and .size==394653184 and .digest=="sha256:d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42")]|length)==1 and
 ([.assets[]|select(.name=="omp-linux-x64" and .size==394193424 and .digest=="sha256:7dfe7b2926f53361c09a27634784dd732dcd1afc2b62f10951a64dec6b8a4f27")]|length)==1' <<<"$old" >/dev/null
expected_body=82f8dc2c197287d676657fe00b1c50c784819d746069be3736036a93666e9481
test "$(jq -j '.body' <<<"$old" | sha256sum | cut -d' ' -f1)" = "$expected_body"
rid="$(jq -er '.id' <<<"$old")"
assets="$(jq -cS '[.assets[]|{id,name,size,digest,state}]|sort_by(.id)' <<<"$old")"
# Never overwrite any other release state or asset. New metadata is only
# an appended warning. Existing notes are retained exactly.
warning="$(cat <<'EOF'

> [!WARNING]
> **Historical experimental preview: do not use with real credentials.** Raw standalone CLI/RPC use outside the reviewed fixed host/fixture path is not supported. Later source review identified incomplete route/transport guard coverage if this standalone runtime's strict model configuration is manually altered (including per-model API/base URL overrides or alternate transport). This is a coverage defect, not evidence of exploitation; our tests used only synthetic credentials and no production user credential use was performed. The exact historical assets and original notes remain unchanged for reproducible evidence. See the [project credential warning](https://github.com/linzhelan/omp-studio-rust/blob/5bf1a86494e0218b54be1514c105233ffa59d455/docs/CREDENTIALS.md) and [hardened candidate evidence](https://github.com/linzhelan/omp-studio-rust/blob/e8ca305896b119aacbec15cd35b7d9ba3071ff6c/docs/EXPERIMENTAL-STRICT-ROUTE-HARDENED-V2-BUNDLED-EVIDENCE.md). A newer candidate must be independently verified and expressly approved before production use.
EOF
)"
patch="$(jq --arg warning "$warning" '{body:(.body+"\n"+$warning)}' <<<"$old")"
jq -e --argjson patch "$patch" '.body as $oldBody | ($patch.body|startswith($oldBody))' <<<"$old" >/dev/null
expected_new="$(jq -j '.body' <<<"$patch" | sha256sum | cut -d' ' -f1)"
# Re-read immediately and require exact unchanged body/asset/target snapshot.
# GitHub release body update has no claimed atomic compare-and-set; root
# must not authorize concurrent release-note edits during this operation.
check="$(gh api "repos/$repo/releases/$rid")"
test "$(jq -j '.body' <<<"$check" | sha256sum | cut -d' ' -f1)" = "$expected_body"
test "$(jq -cS '[.assets[]|{id,name,size,digest,state}]|sort_by(.id)' <<<"$check")" = "$assets"
jq -e --arg tag "$tag" --arg target "$target" '.tag_name==$tag and .target_commitish==$target and .draft==false and .prerelease==true' <<<"$check" >/dev/null
# Only this one metadata field is patched. No latest, tag, draft, title, or asset changes.
updated="$(gh api --method PATCH "repos/$repo/releases/$rid" --input - <<<"$patch")"
test "$(jq -j '.body' <<<"$updated" | sha256sum | cut -d' ' -f1)" = "$expected_new"
jq -e --argjson original "$old" --argjson patch "$patch" '.body==$patch.body and (.body|startswith($original.body))' <<<"$updated" >/dev/null
test "$(jq -cS '[.assets[]|{id,name,size,digest,state}]|sort_by(.id)' <<<"$updated")" = "$assets"
jq -e --arg tag "$tag" --arg target "$target" '.tag_name==$tag and .target_commitish==$target and .draft==false and .prerelease==true and .name=="Experimental OMP v19.9.2 Strict Runtime (Phase11)"' <<<"$updated" >/dev/null
echo "Verified warning appended to exact historical release; original notes and all assets preserved."
