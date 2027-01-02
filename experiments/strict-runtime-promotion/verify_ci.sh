#!/usr/bin/env bash
set -euo pipefail
repo=linzhelan/omp-studio-rust
run=53236226078
head=11a7a7ea65c56281d63f6ec72007992420fcb251
# Exact reviewed actual bundled Phase14 Windows Rust adapter and protected ACL proof.
# Root authorization of actual promotion remains separate.
adapter_run=53236828001
adapter_job=164862670371
adapter_head=e2fb96d4d1c4534c186c98bd227e58bda66ae03c
adapter_tree=573da26c4e653fd7b38fa923f372646d33c80009
adapter_workflow_blob=57bacbac424a03f76342351daff0c044b93b7488
adapter_pin_blob=421c2ae03ecc9438a4fcb8e786ceb415b9fbc96a
adapter_job_name=windows
adapter_proof=18439754246
adapter_proof_digest=cd6ed1f65ad736fdeae23d17929c61e9cbc90472f6c85c7d58d198f69c656340
adapter_proof_bytes=48268
# Separate exact fingerprint-compatible vendor fixture; reviewed pins later.
vendor_run=53236756429
vendor_head=92f554d5bc1191faf2ad817834f88a722517427b
vendor_tree=be29ec8cb5fb2cef4d1e3db93e819c192ebef17f
vendor_workflow_blob=e9683f81c58283a072839c72a25bfa9ed642fb9c
vendor_linux_job=164862443140
vendor_windows_job=164862442942
if [[ ! "$vendor_run" =~ ^[0-9]+$ || ! "$vendor_head" =~ ^[a-f0-9]{40}$ || ! "$vendor_linux_job" =~ ^[0-9]+$ || ! "$vendor_windows_job" =~ ^[0-9]+$ ]]; then
  echo "Promotion disabled: independently reviewed exact vendor fixture proof not pinned." >&2; exit 1
fi
if [[ ! "$adapter_run" =~ ^[0-9]+$ || ! "$adapter_job" =~ ^[0-9]+$ || ! "$adapter_head" =~ ^[a-f0-9]{40}$ || "$adapter_job_name" == UNAPPROVED || ! "$adapter_proof" =~ ^[0-9]+$ || ! "$adapter_proof_digest" =~ ^[a-f0-9]{64}$ || ! "$adapter_proof_bytes" =~ ^[0-9]+$ ]]; then
  echo "Promotion disabled: independently verified adapter E2E evidence not pinned." >&2; exit 1
fi
tree=74ca46f0848ee40924eb4ddb9767467d43abebd9
source="$(gh api "repos/$repo/git/commits/$head")"
jq -e --arg head "$head" --arg tree "$tree" '.sha==$head and .tree.sha==$tree' <<<"$source" >/dev/null
meta="$(gh api "repos/$repo/actions/runs/$run")"
jq -e --arg head "$head" '.head_sha==$head and .head_branch=="phase14-strict-literal-rpc-v2" and .event=="push" and .conclusion=="success" and .status=="completed" and .run_attempt==1' <<<"$meta" >/dev/null
jobs="$(gh api "repos/$repo/actions/runs/$run/jobs?per_page=100")"
jq -e '
 .total_count==5 and ([.jobs[] | {id,name,conclusion,status}] | sort_by(.id))==
 ([{id:164860745209,name:"cross-build"},{id:164860745571,name:"linux-build"},{id:164861199505,name:"windows-native"},{id:164861186954,name:"linux-positive"},{id:164861678276,name:"windows-positive"}] | map(.+{status:"completed",conclusion:"success"}) |sort_by(.id))' <<<"$jobs" >/dev/null
vendorSource="$(gh api "repos/$repo/git/commits/$vendor_head")"
jq -e --arg head "$vendor_head" --arg tree "$vendor_tree" '.sha==$head and .tree.sha==$tree' <<<"$vendorSource" >/dev/null
vendorFile="$(gh api "repos/$repo/contents/.github/workflows/experimental-phase14-vendor-compat-proof.yml?ref=$vendor_head")"
jq -e --arg blob "$vendor_workflow_blob" '.sha==$blob and .type=="file"' <<<"$vendorFile" >/dev/null
vendor="$(gh api "repos/$repo/actions/runs/$vendor_run")"
jq -e --arg head "$vendor_head" '.head_sha==$head and .head_branch=="phase14-vendor-compat-proof" and .conclusion=="success" and .status=="completed"' <<<"$vendor" >/dev/null
vendorJobs="$(gh api "repos/$repo/actions/runs/$vendor_run/jobs?per_page=100")"
jq -e --argjson linux "$vendor_linux_job" --argjson win "$vendor_windows_job" '.total_count==2 and ([.jobs[]|select(((.id==$linux and .name=="linux-vendor") or (.id==$win and .name=="windows-vendor")) and .status=="completed" and .conclusion=="success")]|length==2)' <<<"$vendorJobs" >/dev/null
# Actual job logs (no proof artifact emitted) are checked without printing.
# Exact immutable workflow blob pins retained native artifact IDs and hashes.
vendorLog="$(mktemp)"
trap 'rm -f -- "$vendorLog"' EXIT
for job in "$vendor_linux_job" "$vendor_windows_job"; do
 # GitHub runner gh rejects ANSI-containing logs by default, even redirected.
 # This exact read goes only into a private temporary file and is never shown.
 gh api --allow-escape-sequences "repos/$repo/actions/jobs/$job/logs" > "$vendorLog"
 if [[ "$job" == "$vendor_linux_job" ]];then vdig=e7b9e6fd88878b67267426606150058a4f85e3fc31877ed121f20d5ef3162a2c;else vdig=303a3483d12d5b894f611498407bb6b4965459a4e160e7a5fdb1f699f3baa19d;fi
 grep -Fq "SHA256 digest of downloaded artifact is $vdig" "$vendorLog"
 test "$(grep -Fc 'PASS vendor-compatible ' "$vendorLog")" = 3
 grep -Fq 'PASS: all 3 OpenAI-compatible vendor-route scenarios on exact bundled native executable; synthetic endpoints only, no real providers or keys.' "$vendorLog"
 for provider in deepseek openrouter gemini-compat;do grep -F "PASS vendor-compatible $provider " "$vendorLog" | grep -Fq 'zero directory/proxy attempts; requests=["text","read","read-result","write","write-result","deny","deny-result","restart"]';done
done
rm -f -- "$vendorLog"
trap - EXIT
adapterSource="$(gh api "repos/$repo/git/commits/$adapter_head")"
jq -e --arg head "$adapter_head" --arg tree "$adapter_tree" '.sha==$head and .tree.sha==$tree' <<<"$adapterSource" >/dev/null
adapterFile="$(gh api "repos/$repo/contents/.github/workflows/strict-dedicated-v2-adapter-e2e.yml?ref=$adapter_head")"
jq -e --arg blob "$adapter_workflow_blob" '.sha==$blob and .type=="file"' <<<"$adapterFile" >/dev/null
adapter="$(gh api "repos/$repo/actions/runs/$adapter_run")"
jq -e --arg head "$adapter_head" '.head_sha==$head and .head_branch=="phase14-strict-route-secret-host" and .conclusion=="success" and .status=="completed" and (.event=="push" or .event=="workflow_dispatch")' <<<"$adapter" >/dev/null
aj="$(gh api "repos/$repo/actions/jobs/$adapter_job")"
jq -e --arg name "$adapter_job_name" --argjson run "$adapter_run" --argjson id "$adapter_job" '.id==$id and .run_id==$run and .name==$name and .status=="completed" and .conclusion=="success"' <<<"$aj" >/dev/null
# Check the adapter's committed test pin, not merely a green job.
pinFile="$(gh api "repos/$repo/contents/experiments/strict-adapter/verified-literal-v2-test-artifact.json?ref=$adapter_head")"
jq -e --arg blob "$adapter_pin_blob" '.sha==$blob and .type=="file"' <<<"$pinFile" >/dev/null
pin="$(jq -r .content <<<"$pinFile" | base64 -d)"
jq -e --arg head "$head" --arg run "$run" --arg tree "$tree" '
 (keys|length)==15 and .sourceTree==$tree and .capabilityVersion==2 and .patchMarkers==23 and
 .sha=="8c37b4c3886e4028fd36d5273634584b4e98912448009428db0702554ea8174f" and
 .size==394700800 and .workflow==$run and .commit==$head and
 .patch=="12c5043d1702313c0e874cc4d0657fb156f0d5ee30e9e675c17a7a3c71295370" and
 .upstream=="7b1cdd452dae9650787ed1a42058ea1ee646d643" and
 .positiveJob=="164861678276" and .linuxPositiveJob=="164861186954" and
 .artifactId=="18440353844" and .artifactDigest=="sha256:303a3483d12d5b894f611498407bb6b4965459a4e160e7a5fdb1f699f3baa19d" and
 .artifactName=="experimental-strict-literal-rpc-v2-omp-windows-x64-no-release" and .branch=="phase14-strict-literal-rpc-v2"' <<<"$pin" >/dev/null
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
    assert "DEDICATED V2 ADAPTER E2E VERIFIED: actual Windows PE, native dedicated master bootstrap, zero stock provisioning, SSE, one empty POST without replay, file approvals and vault loss." in text
    assert "actual native empty-output warning and terminal settlement verified; next request is explicit" in text
    assert "actual v2 dedicated master created natively without stock provisioning" in text
    assert "actual bundled strict adapter verified vault loss refused file write and subsequent inference" in text
    assert "1 passed; 0 failed" in text
    gates=z.getinfo("bundled-adapter-gates.log")
    assert 0<gates.file_size<1024*1024
    data=z.read(gates)
    text=data.decode("utf-16" if data.startswith((b"\xff\xfe",b"\xfe\xff")) else "utf-8-sig")
    assert "8 passed; 0 failed" in text
    assert "actual_masked_key_must_not_appear_in_public_route ... ok" in text
    assert "dedicated_v2_protects_new_acl_from_broad_parent_and_rejects_existing_broad_acl ... ok" in text
CHECK
printf 'Verified immutable build run %s and reviewed adapter run %s job %s.\n' "$run" "$adapter_run" "$adapter_job"

if [[ -n "${PROMOTION_EVIDENCE_OUT:-}" ]]; then
  jq -n --arg tree "$tree" --argjson adapterProof "$adapter_proof" --argjson adapterProofBytes "$adapter_proof_bytes" --arg adapterProofDigest "$adapter_proof_digest" --arg head "$head" --arg adapterHead "$adapter_head" --arg adapterTree "$adapter_tree" --arg adapterWorkflowBlob "$adapter_workflow_blob" --arg adapterPinBlob "$adapter_pin_blob" --arg adapterName "$adapter_job_name" --argjson run "$run" --argjson vendorRun "$vendor_run" --arg vendorHead "$vendor_head" --arg vendorTree "$vendor_tree" --arg vendorWorkflowBlob "$vendor_workflow_blob" --argjson vendorLinux "$vendor_linux_job" --argjson vendorWindows "$vendor_windows_job" --argjson adapterRun "$adapter_run" --argjson adapterJob "$adapter_job" --argjson jobs "$(jq '[.jobs[]|{id,name,status,conclusion}]' <<<"$jobs")"    '{verifiedBuild:{runId:$run,headSha:$head,sourceTreeSha:$tree,jobs:$jobs,artifacts:[{id:18440353844,archiveSha256:"303a3483d12d5b894f611498407bb6b4965459a4e160e7a5fdb1f699f3baa19d"},{id:18439299031,archiveSha256:"e7b9e6fd88878b67267426606150058a4f85e3fc31877ed121f20d5ef3162a2c"}]},reviewedAdapter:{runId:$adapterRun,jobId:$adapterJob,name:$adapterName,headSha:$adapterHead,sourceTreeSha:$adapterTree,workflowBlobSha:$adapterWorkflowBlob,pinBlobSha:$adapterPinBlob,proofArtifactId:$adapterProof,proofArchiveBytes:$adapterProofBytes,proofArchiveSha256:$adapterProofDigest,testedExecutableSha256:"8c37b4c3886e4028fd36d5273634584b4e98912448009428db0702554ea8174f"},reviewedVendorFixture:{runId:$vendorRun,headSha:$vendorHead,sourceTreeSha:$vendorTree,workflowBlobSha:$vendorWorkflowBlob,linuxJobId:$vendorLinux,windowsJobId:$vendorWindows,evidenceCommit:"3aa6f1f78ec627e5059c4fe96a3d3cee00657286"},signed:false,attested:false}' > "$PROMOTION_EVIDENCE_OUT"
fi
