#!/usr/bin/env bash
set -euo pipefail
if [ "$#" -ne 4 ]; then echo "Usage: build-linux.sh CHECKOUT BUN NATIVE BASELINE_BUN" >&2; exit 2; fi
here="$(cd -- "$(dirname -- "$0")" && pwd -P)"
checkout="$(cd -- "$1" && pwd -P)"
bun="$(realpath "$2")"
native="$(realpath "$3")"
template="$(realpath "$4")"
test "$(git -C "$checkout" rev-parse HEAD)" = 7b1cdd452dae9650787ed1a42058ea1ee646d643
test "$("$bun" --version)" = 1.5.0
test "$(sha256sum "$checkout/bun.lock" | cut -d' ' -f1)" = abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf
test "$(sha256sum "$here/strict-route-hardened-v2.patch" | cut -d' ' -f1)" = 5e03757afd7c7a93d55864b2c15922cc45eb7d68f9c8bd8a47b5a8bae4f45f47
test "$(sha256sum "$native" | cut -d' ' -f1)" = 2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b
test "$(sha256sum "$template" | cut -d' ' -f1)" = 323303f7f3d43ff465f76d452a6a3a4a95c1493f76a4441b3f819f9a4e197f63
git -C "$checkout" apply --reverse --check "$here/strict-route-hardened-v2.patch"
[ "$native" = "$checkout/packages/natives/native/pi_natives.linux-x64.node" ] || cp "$native" "$checkout/packages/natives/native/pi_natives.linux-x64.node"
[ "$template" = "$checkout/bun-linux-x64-baseline-v1.5.0" ] || cp "$template" "$checkout/bun-linux-x64-baseline-v1.5.0"
isolated="$(mktemp -d)"
trap 'rm -rf -- "$isolated"' EXIT
mkdir -m 700 -p "$isolated"/{home,config,data,cache,temp,agent}
cd "$checkout"
env -i PATH="$(dirname -- "$bun"):/usr/local/bin:/usr/bin:/bin" HOME="$isolated/home" XDG_CONFIG_HOME="$isolated/config" XDG_DATA_HOME="$isolated/data" XDG_CACHE_HOME="$isolated/cache" TMPDIR="$isolated/temp" PI_CODING_AGENT_DIR="$isolated/agent" CI=1 RELEASE_TARGETS=linux-x64 "$bun" --no-env-file run ci:release:build-binaries
exe="$checkout/packages/coding-agent/binaries/omp-linux-x64"
"$bun" --no-env-file "$here/verify-linux-bundle.ts" "$exe" "$native" > "$checkout/linux-bundle-evidence.json"
cat "$checkout/linux-bundle-evidence.json"
