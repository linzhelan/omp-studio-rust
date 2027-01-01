#!/usr/bin/env bash
# Build an UNSIGNED experimental Windows PE, never publish or install it.
set -euo pipefail
if [ "$#" -ne 4 ]; then
  echo "Usage: build-windows.sh PATCHED_CHECKOUT BUN_1_5_0 WINDOWS_NATIVE_NODE WINDOWS_BUN_EXE" >&2
  exit 2
fi
here="$(cd -- "$(dirname -- "$0")" && pwd -P)"
checkout="$(cd -- "$1" && pwd -P)"
bun="$(realpath "$2")"
native="$(realpath "$3")"
template="$(realpath "$4")"
test "$(git -C "$checkout" rev-parse HEAD)" = 7b1cdd452dae9650787ed1a42058ea1ee646d643
test "$("$bun" --version)" = 1.5.0
test "$(sha256sum "$checkout/bun.lock" | cut -d' ' -f1)" = abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf
test "$(sha256sum "$here/required-encryption-bootstrap.patch" | cut -d' ' -f1)" = 7d92cdd4114ef2472106c7c2385a719d4db653fe9e8132597e7c7dfa894106e1
test "$(sha256sum "$native" | cut -d' ' -f1)" = 08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f
test "$(sha256sum "$template" | cut -d' ' -f1)" = 19c7f6a954e07af88d7bd7dbdbef6fc8f77a361a2dbd0d11d96f45cb45d0734e
git -C "$checkout" apply --reverse --check "$here/required-encryption-bootstrap.patch"
# Bun 1.5.0's compile_target.rs checks this exact filename in cwd before
# downloading @oven/bun-windows-x64-baseline@1.5.0. Preseed matching bytes.
[ "$native" = "$checkout/packages/natives/native/pi_natives.win32-x64.node" ] || cp "$native" "$checkout/packages/natives/native/pi_natives.win32-x64.node"
[ "$template" = "$checkout/bun-windows-x64-baseline-v1.5.0" ] || cp "$template" "$checkout/bun-windows-x64-baseline-v1.5.0"
isolated="$(mktemp -d)"
trap 'rm -rf -- "$isolated"' EXIT
mkdir -p "$isolated"/{home,config,data,cache,temp,agent}
cd "$checkout"
# Do NOT set NODE_ENV=test in a release build (test mode is applied when
# executing the smoke only). No signing service, publishing or install.
env -i PATH="$(dirname -- "$bun"):/usr/local/bin:/usr/bin:/bin"   HOME="$isolated/home" XDG_CONFIG_HOME="$isolated/config" XDG_DATA_HOME="$isolated/data"   XDG_CACHE_HOME="$isolated/cache" TMPDIR="$isolated/temp" PI_CODING_AGENT_DIR="$isolated/agent"   CI=1 RELEASE_TARGETS=win32-x64   "$bun" --no-env-file run ci:release:build-binaries
exe="$checkout/packages/coding-agent/binaries/omp-windows-x64.exe"
"$bun" --no-env-file "$here/verify-bundle.ts" "$exe" "$native" > "$checkout/windows-bundle-evidence.json"
cat "$checkout/windows-bundle-evidence.json"
