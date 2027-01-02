#!/usr/bin/env bash
set -euo pipefail
repo=linzhelan/omp-studio-rust
run=53234495662
head=a34452b829c9434a3017e5ca05f020ebfcea7f3c
here="$(cd -- "$(dirname -- "$0")" && pwd -P)"
dest="$1"
mkdir -m 700 -p "$dest"
for os in win linux; do
 if [[ "$os" == win ]]; then
  id=18438658995; name=experimental-strict-route-hardened-v2-omp-windows-x64-no-release; sha=c50e6995fc1ef3afb5489603381f71af59a5828ce814e87d8fe8824e25122e08; size=394694835
 else
  id=18439536961; name=experimental-strict-route-hardened-v2-omp-linux-x64-no-release; sha=52abc69a3d687cea5067a1094101e958ac8712bec5d683bd83a81be39976ee9e; size=394235530
 fi
 a="$(gh api "repos/$repo/actions/artifacts/$id")"
 jq -e --arg name "$name" --arg sha "sha256:$sha" --arg head "$head" --argjson run "$run" --argjson id "$id" --argjson size "$size" '
  .id==$id and .name==$name and .digest==$sha and .size_in_bytes==$size and .expired==false and .workflow_run.id==$run and .workflow_run.head_sha==$head' <<<"$a" >/dev/null
 gh api "repos/$repo/actions/artifacts/$id/zip" > "$dest/$os.zip"
 python3 "$here/verify_artifact.py" "$os" "$dest/$os.zip" "$dest/assets"
 # Archive already verified and exact extracted bytes retained.
 rm "$dest/$os.zip"
done
