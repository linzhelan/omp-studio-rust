#!/usr/bin/env bash
set -euo pipefail
repo=linzhelan/omp-studio-rust
run=53232535900
head=1462b483a6d66cf4ea1d7181432f94f0c332732d
# Future exact reviewed actual bundled v2 Windows Rust adapter E2E pins.
# Fail-closed until the new independent host test is green and root reviews.
adapter_run=UNAPPROVED
adapter_job=UNAPPROVED
adapter_head=UNAPPROVED
adapter_job_name=UNAPPROVED
adapter_proof=UNAPPROVED
adapter_proof_digest=UNAPPROVED
adapter_proof_bytes=UNAPPROVED
if [[ ! "$adapter_run" =~ ^[0-9]+$ || ! "$adapter_job" =~ ^[0-9]+$ || ! "$adapter_head" =~ ^[a-f0-9]{40}$ || "$adapter_job_name" == UNAPPROVED || ! "$adapter_proof" =~ ^[0-9]+$ || ! "$adapter_proof_digest" =~ ^[a-f0-9]{64}$ || ! "$adapter_proof_bytes" =~ ^[0-9]+$ ]]; then
  echo "Promotion disabled: independently verified adapter E2E evidence not pinned." >&2; exit 1
fi
tree=c7c9ece9606f0d7c5798f964ad6be8d1279f6adb
source="$(gh api "repos/$repo/git/commits/$head")"
jq -e --arg head "$head" --arg tree "$tree" '.sha==$head and .tree.sha==$tree' <<<"$source" >/dev/null
meta="$(gh api "repos/$repo/actions/runs/$run")"
jq -e --arg head "$head" '.head_sha==$head and .head_branch=="phase12-strict-dedicated-v2" and .event=="push" and .conclusion=="success" and .status=="completed" and .run_attempt==1' <<<"$meta" >/dev/null
jobs="$(gh api "repos/$repo/actions/runs/$run/jobs?per_page=100")"
jq -e '
 .total_count==5 and ([.jobs[] | {id,name,conclusion,status}] | sort_by(.id))==
 ([{id:164848729131,name:"cross-build"},{id:164848729484,name:"linux-build"},{id:164849112842,name:"windows-native"},{id:164849141564,name:"linux-positive"},{id:164849601746,name:"windows-positive"}] | map(.+{status:"completed",conclusion:"success"}) |sort_by(.id))' <<<"$jobs" >/dev/null
adapter="$(gh api "repos/$repo/actions/runs/$adapter_run")"
jq -e --arg head "$adapter_head" '.head_sha==$head and .head_branch=="phase12-strict-adapter-e2e" and .conclusion=="success" and .status=="completed" and (.event=="push" or .event=="workflow_dispatch")' <<<"$adapter" >/dev/null
aj="$(gh api "repos/$repo/actions/jobs/$adapter_job")"
jq -e --arg name "$adapter_job_name" --argjson run "$adapter_run" --argjson id "$adapter_job" '.id==$id and .run_id==$run and .name==$name and .status=="completed" and .conclusion=="success"' <<<"$aj" >/dev/null
# Check the adapter's committed test pin, not merely a green job.
pin="$(gh api "repos/$repo/contents/experiments/strict-adapter/verified-test-artifact.json?ref=$adapter_head" --jq .content | base64 -d)"
jq -e --arg head "$head" --arg run "$run" '
 .sha=="26a611534947277298b8cfe0dbd6d60a31c799696ad843d5f4bc8de7e93b2621" and
 .size==394667520 and .workflow==$run and .commit==$head and
 .patch=="0ccb91931d196c87c2a94fdb58912a3d27847859a42adc1779101f1387e954bb" and
 .upstream=="7b1cdd452dae9650787ed1a42058ea1ee646d643" and
 .positiveJob=="164849601746" and .linuxPositiveJob=="164849141564" and
 .artifactId=="18439062348" and .artifactDigest=="sha256:4310ca54db4dc25a266148f717c1f820362f39fc881125a786022d4cd59d0386" and
 .artifactName=="experimental-strict-dedicated-v2-omp-windows-x64-no-release" and .branch=="phase12-strict-dedicated-v2"' <<<"$pin" >/dev/null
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
  jq -n --arg tree "$tree" --argjson adapterProof "$adapter_proof" --argjson adapterProofBytes "$adapter_proof_bytes" --arg adapterProofDigest "$adapter_proof_digest" --arg head "$head" --arg adapterHead "$adapter_head" --arg adapterName "$adapter_job_name" --argjson run "$run" --argjson adapterRun "$adapter_run" --argjson adapterJob "$adapter_job" --argjson jobs "$(jq '[.jobs[]|{id,name,status,conclusion}]' <<<"$jobs")"    '{verifiedBuild:{runId:$run,headSha:$head,sourceTreeSha:$tree,jobs:$jobs,artifacts:[{id:18439062348,archiveSha256:"4310ca54db4dc25a266148f717c1f820362f39fc881125a786022d4cd59d0386"},{id:18438863293,archiveSha256:"aebfe574a3898d147e2912b78ea9c529ea538a1ef70afed086f40c3a87b90214"}]},reviewedAdapter:{runId:$adapterRun,jobId:$adapterJob,name:$adapterName,headSha:$adapterHead,proofArtifactId:$adapterProof,proofArchiveBytes:$adapterProofBytes,proofArchiveSha256:$adapterProofDigest,testedExecutableSha256:"26a611534947277298b8cfe0dbd6d60a31c799696ad843d5f4bc8de7e93b2621"},signed:false,attested:false}' > "$PROMOTION_EVIDENCE_OUT"
fi
