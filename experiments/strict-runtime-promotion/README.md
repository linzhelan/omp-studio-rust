# Manual strict Runtime promotion (disabled, no automatic release)
This standalone branch prepares promotion of the exact known tested phase11
CI artifacts, not a rebuild. **Not enabled:** verify_ci.sh contains explicit
UNAPPROVED pins; it fails before any network request. No release or tag created.
Only after independently reviewed exact-artifact Studio adapter E2E and explicit root
authorization may the pins be replaced by the immutable run ID, job ID/name and
head SHA. A reviewed success must establish the adapter actually used the same PE
fingerprint, not merely a green unrelated check. No arbitrary caller-provided pins.

The workflow is manual-dispatch-only on refs/heads/phase11-runtime-promotion,
requires exact confirmation string, and will fail closed while pins absent. GitHub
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

Local synthetic verifier test and bash syntax tests run. No actual promotion API
calls executed. No provider or user data touched.
