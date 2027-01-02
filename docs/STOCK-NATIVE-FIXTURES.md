# Actual stock OMP v19.9.2 Linux regression suite

**Verified on the gated integration source `04ae8666331d7d0ac15528d7a7ccaf71543b4f22`.** The test-only
commit [`9e2610079a1da2cd03e95ec72054ca6998c15c84`](https://github.com/linzhelan/omp-studio-rust/commit/9e2610079a1da2cd03e95ec72054ca6998c15c84) adds the
wrapper and a branch-only workflow, without modifying app code, strict
credentials/runtime gates, or release packaging.

[Actual hosted Ubuntu 24.04 run 53240989263, job 164875968196](https://github.com/linzhelan/omp-studio-rust/actions/runs/53240989263/job/164875968196)
completed successfully. The branch-only workflow compiled the actual Studio
test executable using `cargo test --locked --no-run --message-format=json`,
downloaded the official OMP Linux x64 artifact, verified its exact
394013200-byte size and SHA-256
`736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f`, and ran
the fixture suite from 03:19:21 to 03:20:06 UTC (about 45 seconds).
Every fixture emitted the one-test completion marker and the wrapper reported
`STOCK OMP 19.9.2: 14/14 exact fixtures verified`.

| Actual fixture | Result |
| --- | --- |
| Native entry fork | PASS |
| Native whole-session fork | PASS |
| Native edit branch | PASS |
| Standard local OMP prompt/settled | PASS |
| Git commit assistant (staged content only) | PASS |
| Native MCP inventory / graceful restart | PASS |
| Native Agent Hub task, parent tool-call identity, live child/completion | PASS |
| Native crash/recovery and journal binding | PASS; exactly two explicit local model requests, no replay |
| Native model catalog/discovery/probe | PASS; 2 discovery GETs, 1 selected-model POST, 0 invalid |
| Scoped native plugin mutation | PASS; Rust test-body proof file verified |
| Synthetic plugin catalog native output parser | PASS |
| Synthetic crash/reconnect / missing-journal guard | PASS |
| Native MCP diagnostic history | PASS; synthetic fixture scopes/cancel/failure |
| Official stock runtime install/diagnose | PASS; separate installed inode, `omp/19.9.2` |

This is a stock runtime regression, not a strict GUI, vault, or isolated
arbitrary shell security test. The actual test source is the indicated
integration base; a final release must run this suite again on its exact source.

## Final Linux CI integration

Copy the unchanged verified `scripts/stock-runtime-fixtures.py` into the
integrated tree and add the final three executable steps from the
[tested branch-only workflow](https://github.com/linzhelan/omp-studio-rust/blob/9e2610079a1da2cd03e95ec72054ca6998c15c84/.github/workflows/stock-native-fixtures.yml)
to the existing Linux job after its usual checks/tests. Do not replace them or
enable the branch-only workflow on main. Include `iproute2 util-linux` in
the existing native dependencies if not present. Upload
`stock-native-fixtures.log` as an always-run artifact. A failed namespace
setup or fixture must fail the CI (never fall back to host networking).

The steps use the actual compiled test executable selected from Cargo's
compiler-artifact JSON, download the fixed official GitHub release asset
over HTTPS and verify exact size/SHA before execution. They run all tests
inside a fresh Linux network and PID namespace, with only loopback and
unprivileged children, empty inherited environment, and scoped temporary
HOME/XDG/Studio/agent/project roots. Existing fixture scripts already enforce
local deterministic providers, expected native protocol responses, and
synthetic-only files. No real keys, production profiles, paid providers or
external model requests are used. The namespace is a test isolation boundary,
not a product security guarantee. Run only on a disposable hosted Linux
runner with the explicit `STUDIO_DISPOSABLE_HOSTED_PROBE=1` test marker;
do not use a real user OS or credential store.

Verify the final exact marker and all individual 14 PASS lines. Do not treat
a zero-test filter, a skipped ignored test, or an unverified download as a pass.
