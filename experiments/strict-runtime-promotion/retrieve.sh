#!/usr/bin/env bash
set -euo pipefail
repo=linzhelan/omp-studio-rust
run=53232535900
head=1462b483a6d66cf4ea1d7181432f94f0c332732d
here="$(cd -- "$(dirname -- "$0")" && pwd -P)"
dest="$1"
mkdir -m 700 -p "$dest"
for os in win linux; do
 if [[ "$os" == win ]]; then
  id=18439062348; name=experimental-strict-dedicated-v2-omp-windows-x64-no-release; sha=4310ca54db4dc25a266148f717c1f820362f39fc881125a786022d4cd59d0386; size=394668723
 else
  id=18438863293; name=experimental-strict-dedicated-v2-omp-linux-x64-no-release; sha=aebfe574a3898d147e2912b78ea9c529ea538a1ef70afed086f40c3a87b90214; size=394210954
 fi
 a="$(gh api "repos/$repo/actions/artifacts/$id")"
 jq -e --arg name "$name" --arg sha "sha256:$sha" --arg head "$head" --argjson run "$run" --argjson id "$id" --argjson size "$size" '
  .id==$id and .name==$name and .digest==$sha and .size_in_bytes==$size and .expired==false and .workflow_run.id==$run and .workflow_run.head_sha==$head' <<<"$a" >/dev/null
 gh api "repos/$repo/actions/artifacts/$id/zip" > "$dest/$os.zip"
 python3 "$here/verify_artifact.py" "$os" "$dest/$os.zip" "$dest/assets"
 # Archive already verified and exact extracted bytes retained.
 rm "$dest/$os.zip"
done
