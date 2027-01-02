#!/usr/bin/env bash
set -euo pipefail
exe="$(realpath "$1")"
root="$(mktemp -d)"
trap 'rm -rf -- "$root"' EXIT
mkdir -m 700 "$root"/{home,agent,config,data,cache,state,tmp,natives}
export HOME="$root/home" XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data" XDG_CACHE_HOME="$root/cache" XDG_STATE_HOME="$root/state" TMPDIR="$root/tmp" PI_CODING_AGENT_DIR="$root/agent" PI_NATIVES_DIR="$root/natives" NODE_ENV=test BUN_ENV=test CI=1
unset OMP_STUDIO_STRICT_PROFILE_ID OMP_PROFILE PI_PROFILE
"$exe" --version | grep -q 19.9.2
set +e
printf '%s' '{"version":1,"credentials":[{"provider":"fake","credential":{"type":"api_key","key":"synthetic-linux-bundle-fake-key"}}]}' | "$exe" auth import --require-encryption - > "$root/import.out" 2> "$root/import.err"
a=$?
"$exe" auth bootstrap --require-encryption > "$root/bootstrap.out" 2> "$root/bootstrap.err"
b=$?
"$exe" auth studio-strict-status --require-encryption > "$root/status.out" 2> "$root/status.err"
c=$?
set -e
test "$a" = 1; test "$b" = 1; test "$c" = 1
grep -q "Existing OS-vault master key unavailable or changed" "$root/import.err"
grep -q "Existing OS-vault master key unavailable or changed" "$root/bootstrap.err"
grep -q '"status":"profile_refused"' "$root/status.out"
test ! -e "$root/agent/agent.db"
! grep -R -l --exclude='*.node' 'synthetic-linux-bundle-fake-key' "$root" >/dev/null
echo 'PASS: actual ELF strict no-vault import/bootstrap and no-marker status refusal; no DB or fake key.'
