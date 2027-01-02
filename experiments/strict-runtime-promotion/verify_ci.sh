#!/usr/bin/env bash
set -euo pipefail
repo=linzhelan/omp-studio-rust
run=53229361748
head=798ec2505c4da92381bef82c838e3a9551330c8e
# Promotion intentionally disabled until a trusted human records the exact
# independently verified adapter E2E run, job, and tested head below.
adapter_run=UNAPPROVED
adapter_job=UNAPPROVED
adapter_head=UNAPPROVED
adapter_job_name=UNAPPROVED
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
jq -e --arg head "$adapter_head" '.head_sha==$head and .conclusion=="success" and .status=="completed" and (.event=="push" or .event=="workflow_dispatch")' <<<"$adapter" >/dev/null
aj="$(gh api "repos/$repo/actions/jobs/$adapter_job")"
jq -e --arg head "$adapter_head" --arg name "$adapter_job_name" --argjson run "$adapter_run" '.head_sha==$head and .run_id==$run and .name==$name and .status=="completed" and .conclusion=="success"' <<<"$aj" >/dev/null
# The trusted review establishing adapter proof must verify actual test log
# and exact bundled fingerprint separately before replacing the pins above.
printf 'Verified immutable build run %s and reviewed adapter run %s job %s.\n' "$run" "$adapter_run" "$adapter_job"

if [[ -n "${PROMOTION_EVIDENCE_OUT:-}" ]]; then
  jq -n --arg head "$head" --arg adapterHead "$adapter_head" --arg adapterName "$adapter_job_name" --argjson run "$run" --argjson adapterRun "$adapter_run" --argjson adapterJob "$adapter_job" --argjson jobs "$(jq '[.jobs[]|{id,name,status,conclusion}]' <<<"$jobs")"    '{verifiedBuild:{runId:$run,headSha:$head,jobs:$jobs,artifacts:[{id:18437862014,archiveSha256:"fed471a05750a4e0c93030c13c9b6f50013c462503b6fe442f36903d4f654574"},{id:18437456564,archiveSha256:"793aaf72a60b0e045099f0e0170d58e14c9c1dea2d74a9e960ecef511a848e80"}]},reviewedAdapter:{runId:$adapterRun,jobId:$adapterJob,name:$adapterName,headSha:$adapterHead},signed:false,attested:false}' > "$PROMOTION_EVIDENCE_OUT"
fi
