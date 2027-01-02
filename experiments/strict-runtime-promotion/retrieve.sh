#!/usr/bin/env bash
set -euo pipefail
repo=linzhelan/omp-studio-rust
run=53229361748
head=798ec2505c4da92381bef82c838e3a9551330c8e
here="$(cd -- "$(dirname -- "$0")" && pwd -P)"
dest="$1"
mkdir -m 700 -p "$dest"
for os in win linux; do
 if [[ "$os" == win ]]; then
  id=18437862014; name=experimental-strict-egress-omp-windows-x64-no-release; sha=fed471a05750a4e0c93030c13c9b6f50013c462503b6fe442f36903d4f654574; size=394654387
 else
  id=18437456564; name=experimental-strict-egress-omp-linux-x64-no-release; sha=793aaf72a60b0e045099f0e0170d58e14c9c1dea2d74a9e960ecef511a848e80; size=394194570
 fi
 a="$(gh api "repos/$repo/actions/artifacts/$id")"
 jq -e --arg name "$name" --arg sha "sha256:$sha" --arg head "$head" --argjson run "$run" --argjson id "$id" --argjson size "$size" '
  .id==$id and .name==$name and .digest==$sha and .size_in_bytes==$size and .expired==false and .workflow_run.id==$run and .workflow_run.head_sha==$head' <<<"$a" >/dev/null
 gh api "repos/$repo/actions/artifacts/$id/zip" > "$dest/$os.zip"
 python3 "$here/verify_artifact.py" "$os" "$dest/$os.zip" "$dest/assets"
 # Archive already verified and exact extracted bytes retained.
 rm "$dest/$os.zip"
done
