#!/usr/bin/env bash
# Manual experiment only: no downloads, no real user profile, no runtime replacement.
set -euo pipefail
if [ "$#" -ne 2 ]; then
  echo "Usage: bash verify.sh ABSOLUTE_PATCHED_UPSTREAM_CHECKOUT ABSOLUTE_BUN_1_5_0" >&2
  exit 2
fi
here="$(cd -- "$(dirname -- "$0")" && pwd -P)"
checkout="$(cd -- "$1" && pwd -P)"
bun="$2"
case "$bun" in /*) ;; *) echo "Supply absolute Bun executable path." >&2; exit 2;; esac
test "$(uname -s)" = Linux && test "$(uname -m)" = x86_64 || {
  echo "This verifier is scoped to the actually tested Linux x86_64 addon." >&2; exit 2;
}
test "$(git -C "$checkout" rev-parse HEAD)" = 7b1cdd452dae9650787ed1a42058ea1ee646d643
test "$("$bun" --version)" = 1.5.0
(
  cd "$here"
  echo '64f402f3f3842e1f8bc1f5d0af441ee409e8d540b3d0b9d8829e0bcbd0528f1a  required-encryption.patch' | sha256sum -c -
)
git -C "$checkout" apply --reverse --check "$here/required-encryption.patch"
(
  cd "$checkout"
  echo '2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b  packages/natives/native/pi_natives.linux-x64.node' | sha256sum -c -
  test -d node_modules
)
isolated="$(mktemp -d)"
trap 'rm -rf -- "$isolated"' EXIT
mkdir -p "$isolated"/{home,config,data,cache,temp,agent}
run() {
  env -i PATH="$(dirname -- "$bun"):/usr/local/bin:/usr/bin:/bin"     HOME="$isolated/home" USERPROFILE="$isolated/home"     XDG_CONFIG_HOME="$isolated/config" XDG_DATA_HOME="$isolated/data"     XDG_CACHE_HOME="$isolated/cache" TMPDIR="$isolated/temp"     PI_CODING_AGENT_DIR="$isolated/agent" PI_NATIVES_DIR="$isolated/data/natives"     NODE_ENV=test BUN_ENV=test CI=1 "$bun" --no-env-file "$@"
}
cd "$checkout"
run --cwd=packages/collab-web run gen:export-viewer
run test   packages/ai/test/required-encrypted-import.test.ts   packages/coding-agent/test/auth-required-encrypted-import.test.ts   packages/ai/test/auth-storage-sealed-credentials.test.ts   packages/coding-agent/test/auth-transfer.test.ts
run check --no-script -p packages/ai/tsconfig.json
run check --no-script -p packages/coding-agent/tsconfig.json
