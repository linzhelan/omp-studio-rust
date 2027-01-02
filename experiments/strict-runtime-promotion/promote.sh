#!/usr/bin/env bash
# Execute only after independent reviewed adapter evidence is pinned, explicit
# branch authorization, and all exact artifact checks pass. Never overwrite a release/tag.
set -euo pipefail
repo=linzhelan/omp-studio-rust
tag=experimental-omp-v19.9.2-strict-phase14
tested=11a7a7ea65c56281d63f6ec72007992420fcb251
assets="$1"
here="$(cd -- "$(dirname -- "$0")" && pwd -P)"
bash "$here/authorize.sh"
PROMOTION_EVIDENCE_OUT="$assets/promotion-evidence.json" bash "$here/verify_ci.sh"
# The verified manifest and checked release assets, not a new rebuild, are
# promoted. A new release is draft until *all* GitHub asset digests match.
(
 cd "$assets"
 echo '8c37b4c3886e4028fd36d5273634584b4e98912448009428db0702554ea8174f  omp-windows-x64.exe' | sha256sum -c -
 echo '83c71740c6ae84a611267a08f54abfa5948abd7333dbd3544977f63bdb3a706d  omp-linux-x64' | sha256sum -c -
 test "$(wc -c < omp-windows-x64.exe)" = 394700800
 test "$(wc -c < omp-linux-x64)" = 394242576
 sha256sum omp-windows-x64.exe omp-linux-x64 windows-bundle-evidence.json linux-bundle-evidence.json strict-literal-rpc-v2.patch strict-runtime-source-recipe-and-notices.tar.gz promotion-evidence.json > SHA256SUMS
)
if git ls-remote --exit-code --tags origin "refs/tags/$tag" >/dev/null; then
 echo "Existing strict release tag; refusing overwrite." >&2; exit 1
else
 test "$?" = 2
fi
if gh release view "$tag" --repo "$repo" >/dev/null 2>&1; then
 echo "Existing release, including draft; refusing overwrite." >&2; exit 1
fi
notes="$(cat <<'EOF'
Unofficial experimental OMP v19.9.2 strict Runtime, exact hosted artifacts tested on
Windows x64 and Linux x64 in Actions run 53236226078. Stock OMP and Studio stable
release remain unchanged. Unsigned binaries; SHA256 and build provenance
are included. Fresh dedicated per-profile OS vault v2 managed profile, exact hardened OpenAI
completions model endpoint; no alternate transport/discovery, literal RPC prompts only, no empty automatic replay, readonly text or one-time approved project file
read/write only; no shell/MCP/extension/credential migration. Missing or changed
dedicated OS vault key fails closed; no stock master fallback, no v1 migration. No assurance against same-user local code or OS-level
network sandbox. Source patch, upstream pinned source links, build recipe and
license/third-party notices included. Not an official OMP release.
EOF
)"
created="$(gh api --method POST "repos/$repo/releases" -f tag_name="$tag" -f target_commitish="$tested" -f name="Experimental OMP v19.9.2 Strict Runtime (Phase14 Literal RPC)" -f body="$notes" -F draft=true -F prerelease=true -f make_latest=false)"
rid="$(jq -er '.id' <<<"$created")"
jq -e --arg tag "$tag" --arg target "$tested" '.draft==true and .prerelease==true and .tag_name==$tag and .target_commitish==$target' <<<"$created" >/dev/null
# No --clobber; failure leaves draft unpublished for human inspection.
gh release upload "$tag" --repo "$repo" "$assets/omp-windows-x64.exe" "$assets/omp-linux-x64" "$assets/windows-bundle-evidence.json" "$assets/linux-bundle-evidence.json" "$assets/strict-literal-rpc-v2.patch" "$assets/strict-runtime-source-recipe-and-notices.tar.gz" "$assets/promotion-evidence.json" "$assets/SHA256SUMS"
remote="$(gh api "repos/$repo/releases/$rid")"
jq -e '.draft==true and .prerelease==true and (.assets|length)==8' <<<"$remote" >/dev/null
for name in omp-windows-x64.exe omp-linux-x64 windows-bundle-evidence.json linux-bundle-evidence.json strict-literal-rpc-v2.patch strict-runtime-source-recipe-and-notices.tar.gz promotion-evidence.json SHA256SUMS; do
 sha="sha256:$(sha256sum "$assets/$name" | cut -d' ' -f1)"; size="$(wc -c < "$assets/$name")"
 jq -e --arg name "$name" --arg sha "$sha" --argjson size "$size" '[.assets[] | select(.name==$name and .digest==$sha and .size==$size and .state=="uploaded")]|length==1' <<<"$remote" >/dev/null
done
published="$(gh api --method PATCH "repos/$repo/releases/$rid" -F draft=false -F prerelease=true -f make_latest=false)"
jq -e --arg tag "$tag" '.draft==false and .prerelease==true and .tag_name==$tag' <<<"$published" >/dev/null
jq -r '.html_url' <<<"$published"
