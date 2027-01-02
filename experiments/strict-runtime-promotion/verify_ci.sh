#!/usr/bin/env bash
set -euo pipefail
repo=linzhelan/omp-studio-rust
run=53229361748
head=798ec2505c4da92381bef82c838e3a9551330c8e
# Reviewed actual bundled Windows Rust adapter E2E (root approved preparing
# these immutable pins; actual manual dispatch is a separate authorization).
adapter_run=53230014323
adapter_job=164840638540
adapter_head=8f3e0c4efdf6b10811bfd53a4070029ddd67c154
adapter_job_name=windows
adapter_proof=18438081929
adapter_proof_digest=7237d647548d08b79aefc90f8716707073b3809e04a003f81bb352cc618ec926
adapter_proof_bytes=48008
if [[ ! "$adapter_run" =~ ^[0-9]+$ || ! "$adapter_job" =~ ^[0-9]+$ || ! "$adapter_head" =~ ^[a-f0-9]{40}$ || "$adapter_job_name" == UNAPPROVED ]]; then
  echo "Promotion disabled: independently verified adapter E2E evidence not pinned." >&2; exit 1
fi
meta="$(gh api "repos/$repo/actions/runs/$run")"
jq -e --arg head "$head" '.head_sha==$head and .head_branch=="phase11-strict-egress" and .event=="push" and .conclusion=="success" and .status=="completed" and .run_attempt==1' <<<"$meta" >/dev/null
jobs="$(gh api "repos/$repo/actions/runs/$run/jobs?per_page=100")"
jq -e '
 .total_count==5 and ([.jobs[] | {id,name,conclusion,status}] | sort_by(.id))==
 ([{id:164838594448,name:"cross-build"},{id:164838594634,name:"linux-build"},{id:164839060105,name:"windows-native"},{id:164839228542,name:"linux-positive"},{id:164839645258,name:"windows-positive"}] | map(.+{status:"completed",conclusion:"success"}) |sort_by(.id))' <<<"$jobs" >/dev/null
adapter="$(gh api "repos/$repo/actions/runs/$adapter_run")"
jq -e --arg head "$adapter_head" '.head_sha==$head and .head_branch=="phase11-strict-adapter-e2e" and .conclusion=="success" and .status=="completed" and (.event=="push" or .event=="workflow_dispatch")' <<<"$adapter" >/dev/null
aj="$(gh api "repos/$repo/actions/jobs/$adapter_job")"
jq -e --arg name "$adapter_job_name" --argjson run "$adapter_run" --argjson id "$adapter_job" '.id==$id and .run_id==$run and .name==$name and .status=="completed" and .conclusion=="success"' <<<"$aj" >/dev/null
# Check the adapter's committed test pin, not merely a green job.
pin="$(gh api "repos/$repo/contents/experiments/strict-adapter/verified-test-artifact.json?ref=$adapter_head" --jq .content | base64 -d)"
jq -e --arg head "$head" --arg run "$run" '
 .sha=="d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42" and
 .size==394653184 and .workflow==$run and .commit==$head and
 .patch=="782f1e30ffe99500472277cd20c3577325187232eb1e3326e3aefe32d9ebcbf2" and
 .upstream=="7b1cdd452dae9650787ed1a42058ea1ee646d643" and
 .positiveJob=="164839645258" and .linuxPositiveJob=="164839228542" and
 .artifactId=="18437862014" and .artifactDigest=="sha256:fed471a05750a4e0c93030c13c9b6f50013c462503b6fe442f36903d4f654574" and
 .artifactName=="experimental-strict-egress-omp-windows-x64-no-release" and .branch=="phase11-strict-egress"' <<<"$pin" >/dev/null
proof="$(gh api "repos/$repo/actions/artifacts/$adapter_proof")"
jq -e --arg digest "sha256:$adapter_proof_digest" --arg head "$adapter_head" --argjson run "$adapter_run" --argjson id "$adapter_proof" --argjson size "$adapter_proof_bytes" '
 .id==$id and .name=="bundled-adapter-test-logs" and .digest==$digest and .size_in_bytes==$size and .expired==false and .workflow_run.id==$run and .workflow_run.head_sha==$head' <<<"$proof" >/dev/null
proofZip="$(mktemp)"
trap 'rm -f -- "$proofZip"' EXIT
gh api "repos/$repo/actions/artifacts/$adapter_proof/zip" > "$proofZip"
test "$(wc -c < "$proofZip")" = "$adapter_proof_bytes"
echo "$adapter_proof_digest  $proofZip" | sha256sum -c -
# Never extract or disclose logs; verify exact archived proof and concrete
# positive test marker from the small known ZIP, not runner stdout guesses.
python3 - "$proofZip" <<'CHECK'
import sys,zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    names=sorted(z.namelist())
    assert names==["bundled-adapter-build.jsonl","bundled-adapter-gates.log","bundled-adapter-positive.log"]
    info=z.getinfo("bundled-adapter-positive.log")
    assert 0<info.file_size<1024*1024
    data=z.read(info)
    # PowerShell transcript may use UTF-8 or UTF-16LE; marker is nonsecret.
    text=data.decode("utf-16" if data.startswith((b"\xff\xfe",b"\xfe\xff")) else "utf-8-sig")
    assert "BUNDLED ADAPTER E2E VERIFIED" in text
    assert "actual_bundled_windows_adapter_read_write_and_vault_loss ... ok" in text
    assert "1 passed; 0 failed" in text
CHECK
printf 'Verified immutable build run %s and reviewed adapter run %s job %s.\n' "$run" "$adapter_run" "$adapter_job"

if [[ -n "${PROMOTION_EVIDENCE_OUT:-}" ]]; then
  jq -n --arg head "$head" --arg adapterHead "$adapter_head" --arg adapterName "$adapter_job_name" --argjson run "$run" --argjson adapterRun "$adapter_run" --argjson adapterJob "$adapter_job" --argjson jobs "$(jq '[.jobs[]|{id,name,status,conclusion}]' <<<"$jobs")"    '{verifiedBuild:{runId:$run,headSha:$head,jobs:$jobs,artifacts:[{id:18437862014,archiveSha256:"fed471a05750a4e0c93030c13c9b6f50013c462503b6fe442f36903d4f654574"},{id:18437456564,archiveSha256:"793aaf72a60b0e045099f0e0170d58e14c9c1dea2d74a9e960ecef511a848e80"}]},reviewedAdapter:{runId:$adapterRun,jobId:$adapterJob,name:$adapterName,headSha:$adapterHead,proofArtifactId:18438081929,proofArchiveBytes:48008,proofArchiveSha256:"7237d647548d08b79aefc90f8716707073b3809e04a003f81bb352cc618ec926",testedExecutableSha256:"d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42"},signed:false,attested:false}' > "$PROMOTION_EVIDENCE_OUT"
fi
