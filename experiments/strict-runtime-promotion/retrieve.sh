#!/usr/bin/env bash
set -euo pipefail
repo=linzhelan/omp-studio-rust
run=53236226078
head=11a7a7ea65c56281d63f6ec72007992420fcb251
here="$(cd -- "$(dirname -- "$0")" && pwd -P)"
dest="$1"
mkdir -m 700 -p "$dest"
for os in win linux; do
 if [[ "$os" == win ]]; then
  id=18440353844; name=experimental-strict-literal-rpc-v2-omp-windows-x64-no-release; sha=303a3483d12d5b894f611498407bb6b4965459a4e160e7a5fdb1f699f3baa19d; size=394702003
 else
  id=18439299031; name=experimental-strict-literal-rpc-v2-omp-linux-x64-no-release; sha=e7b9e6fd88878b67267426606150058a4f85e3fc31877ed121f20d5ef3162a2c; size=394243722
 fi
 a="$(gh api "repos/$repo/actions/artifacts/$id")"
 jq -e --arg name "$name" --arg sha "sha256:$sha" --arg head "$head" --argjson run "$run" --argjson id "$id" --argjson size "$size" '
  .id==$id and .name==$name and .digest==$sha and .size_in_bytes==$size and .expired==false and .workflow_run.id==$run and .workflow_run.head_sha==$head' <<<"$a" >/dev/null
 gh api "repos/$repo/actions/artifacts/$id/zip" > "$dest/$os.zip"
 python3 "$here/verify_artifact.py" "$os" "$dest/$os.zip" "$dest/assets"
 # Archive already verified and exact extracted bytes retained.
 rm "$dest/$os.zip"
done
