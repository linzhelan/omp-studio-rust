# Manual strict Runtime promotion (reviewed pins, no automatic release)
This standalone branch prepares promotion of the exact known tested phase11
CI artifacts, not a rebuild. Root authorized preparing exact adapter pins, not
dispatching yet. No release or tag created. Reviewed actual Windows Rust adapter
run 53230014323, job 164840638540 (windows), head
8f3e0c4efdf6b10811bfd53a4070029ddd67c154, proof artifact 18438081929
(size 48008 bytes, SHA256 7237d647548d08b79aefc90f8716707073b3809e04a003f81bb352cc618ec926;
expires 2027-01-09 01:38:15Z). Actual 139.20s test passed on exact
Phase11 Windows PE 394653184 B SHA256 d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42;
archive digest verified by adapter workflow. Actual synthetic strict bootstrap,
status/import, SSE, approved read/write and deny, loss of vault blocked write
and subsequent inference, no persisted synthetic key. Source/test pin:
https://github.com/linzhelan/omp-studio-rust/blob/8f3e0c4efdf6b10811bfd53a4070029ddd67c154/experiments/strict-adapter/verified-test-artifact.json
Adapter run: https://github.com/linzhelan/omp-studio-rust/actions/runs/53230014323
Original build run: https://github.com/linzhelan/omp-studio-rust/actions/runs/53229361748
The preflight verifies actual immutable pin and proof ZIP positive marker.

The workflow is manual-dispatch-only on refs/heads/phase11-runtime-promotion,
requires exact confirmation string and fails closed if any immutable evidence differs. GitHub
workflow_dispatch requires the workflow file be present on the default branch to
be dispatchable. This independent branch is deliberately not merged; root can
select the branch only after deliberate default-branch workflow enablement or
equivalent explicitly approved invocation. No push/scheduled trigger.
 
Read-only preflight verifies exact successful original run 53229361748, expected
5 green jobs including Windows and Linux actual positive; checks adapter run/job;
retrieves the exact known artifact IDs via API, verifies metadata, archive size/digest,
manifest pinned build inputs and exe size/digest, safely extracts only exact member
names and rechecks before promotion. Promotion repeats checks; contents:write scope
only this job. Explicit confirmation and pinned checks precede release actions.
Build artifacts expire January 9 UTC; if expired or metadata/digests differ, fail
and re-establish exact evidence, never silently rebuild or replace. Source package
contains pinned upstream MIT licenses, CLI/native third-party notices, pinned Bun
LICENSE.md and relink/source links, combined patch and exact tested build recipe.
Bun statically links LGPL JavaScriptCore/WebKit; review upstream notice/relink
requirements before redistribution. These instructions are not a legal conclusion.

Release is a distinct draft/non-latest prerelease tag
experimental-omp-v19.9.2-strict-phase11. Existing release/tag refused, no overwrite.
Uploads exact binary names, original manifests, patch, combined notice/recipe asset,
reviewed build+adapter promotion evidence JSON and SHA256SUMS. Checks GitHub-returned asset SHA256 and size for each, publishes only
after all match. A failed upload leaves a draft to inspect; never overwrites a draft
or stable stock or Studio releases. No signing, Sigstore/GitHub attestation or trusted
publisher identity claimed. GitHub artifact attestations would require an intentional
trusted runner and job permissions id-token:write and attestations:write, verified
attestation output; none requested here and none exists. The original proven build
artifact digest and immutable workflow/job provenance are retained in the evidence doc.

Local synthetic verifier test and bash syntax tests run. Actual proof archive check is part of the unexecuted promotion preflight. No actual promotion API
calls executed. No provider or user data touched.
