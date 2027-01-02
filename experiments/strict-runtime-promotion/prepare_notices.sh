#!/usr/bin/env bash
set -euo pipefail
asset="$1"
work="$2"
tested=a34452b829c9434a3017e5ca05f020ebfcea7f3c
expected_tree=4e79fe49034ebc9523c8f2b57ce6dac40e3ad83f
test "$(git rev-parse "$tested^{tree}")" = "$expected_tree"
up=7b1cdd452dae9650787ed1a42058ea1ee646d643
bun=9749a871ac9f4fec0bc51eea60116890314e5e37
exp=experiments/omp-v19.9.2-strict-route-hardened-v2
mkdir -m 700 -p "$work" "$work/notice/omp" "$work/notice/bun" "$work/notice/recipe"
git -C "$work" init -q upstream
git -C "$work/upstream" fetch --depth=1 --filter=blob:none --no-tags https://github.com/can1357/oh-my-pi.git "$up"
test "$(git -C "$work/upstream" rev-parse FETCH_HEAD)" = "$up"
for file in LICENSE packages/ai/LICENSE packages/coding-agent/LICENSE packages/coding-agent/THIRD-PARTY-NOTICES.txt packages/natives/LICENSE packages/natives/THIRD-PARTY-NOTICES.txt; do
 mkdir -p "$work/notice/omp/$(dirname "$file")"
 git -C "$work/upstream" show "FETCH_HEAD:$file" > "$work/notice/omp/$file"
done
curl --fail --location --silent --show-error --proto '=https' "https://raw.githubusercontent.com/oven-sh/bun/$bun/LICENSE.md" > "$work/notice/bun/LICENSE.md"
test "$(git hash-object "$work/notice/bun/LICENSE.md")" = 0744b97a1c000ffa343e35546cb3f74898f91fc7
for file in strict-route-hardened-v2.patch build-windows.sh build-linux.sh verify-bundle.ts verify-linux-bundle.ts verify-bundled-positive.ts README.md; do
 git show "$tested:$exp/$file" > "$work/notice/recipe/$file"
done
git show "$tested:.github/workflows/experimental-strict-route-hardened-v2.yml" > "$work/notice/recipe/tested-workflow.yml"
cp "$work/notice/recipe/strict-route-hardened-v2.patch" "$asset/strict-route-hardened-v2.patch"
test "$(sha256sum "$asset/strict-route-hardened-v2.patch" | cut -d' ' -f1)" = 5e03757afd7c7a93d55864b2c15922cc45eb7d68f9c8bd8a47b5a8bae4f45f47
cat > "$work/notice/SOURCE-AND-NOTICES.txt" <<EOF
Unofficial experimental OMP strict runtime. Exact upstream source (MIT):
https://github.com/can1357/oh-my-pi/tree/$up
Patch and build recipe are included. Patch contributions licensed under upstream MIT.
Bun 1.5.0 baseline source:
https://github.com/oven-sh/bun/tree/$bun
Bundled Bun LICENSE.md describes LGPL JavaScriptCore/WebKit relinking and pinned
source build steps; see https://github.com/oven-sh/WebKit and Bun source's
scripts/build/deps/webkit.ts. Retain upstream CLI and native third-party notices.
Separate build/notice asset does not itself assert comprehensive legal compliance.
EOF
tar -C "$work" -czf "$asset/strict-runtime-source-recipe-and-notices.tar.gz" notice
