# Windows native strict setup, actual released Phase11 proof

**Passed**: [hosted Windows CI 53234449086](https://github.com/linzhelan/omp-studio-rust/actions/runs/53234449086), job 164854987209, source `88a34dbc1047ef156a7b0c5bd1b474c984112763`. Product code `ee8e702cf82e42dbdf1d921036d6d1731e9573fa` stayed unchanged across native harness retries. Full debug compilation, rustfmt, three semantic GUI gates and one install gate passed. Actual ignored native fixture 1 passed / 0 failed (131.37s). Artifact 18440505003 contains native captures and logs.

Verified the separately published experimental Windows PE [Phase11 release](https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase11), unsigned, 394653184 bytes, SHA256 `d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42`. The workflow independently verifies the exact published artifact and native positive/promotion provenance before execution.

Native GPUI prepaint coordinates were used to dispatch real Windows mouse and key events. The native Open picker receives the exact fixture path using its focused Edit and native Open button. Install preview and explicit confirmation produce an exact hashed managed copy, no replacement of ordinary runtime. A reviewed nonsecret route (loopback fixture), explicit profile bootstrap, native no-secret vault preflight, and separate user confirmation precede any masked field. Tests type only a known synthetic fixture value, test blocked clipboard paste/copy and undo, submit once, and require real native encrypted import. Explicit reopen of the same profile after revocation of the test-owned synthetic vault slot refuses key input. No real account, no production key, no commercial/model requests, no model-directory requests, no non-loopback proxy attempts. The fixture scans its persisted files for known synthetic key/master and confirms no match. Both production gates remain false.

Phase11 specifically uses an existing synthetic system-vault slot on an initially empty disposable hosted runner, provisioned and owned by the fixture and revoked only if unchanged. This does **not** prove fresh per-profile v2 vault creation, physical RAM isolation, signed binary, actual model collaboration from the GUI, or normal desktop user acceptance. Combined restricted session proof and hardened v2 are separate work. Initial attempts [53233278528](https://github.com/linzhelan/omp-studio-rust/actions/runs/53233278528) and [53234063956](https://github.com/linzhelan/omp-studio-rust/actions/runs/53234063956) stopped at automation picker encoding and subsequent screenshot HWND selection respectively; the third run repeated the full native flow rather than treating either attempt as a pass.

## Actual native screenshots

![strict-win-real-03-install-review.png](screenshots/strict-win-real-03-install-review.png)

![strict-win-real-04-install-verified.png](screenshots/strict-win-real-04-install-verified.png)

![strict-win-real-07-pinned-plan.png](screenshots/strict-win-real-07-pinned-plan.png)

![strict-win-real-08-actual-vault-preflight.png](screenshots/strict-win-real-08-actual-vault-preflight.png)

![strict-win-real-09-empty-mask.png](screenshots/strict-win-real-09-empty-mask.png)

![strict-win-real-10-actual-masked-key.png](screenshots/strict-win-real-10-actual-masked-key.png)

![strict-win-real-11-actual-encrypted-import.png](screenshots/strict-win-real-11-actual-encrypted-import.png)

![strict-win-real-12-explicit-existing-profile.png](screenshots/strict-win-real-12-explicit-existing-profile.png)

![strict-win-real-13-vault-loss-no-key.png](screenshots/strict-win-real-13-vault-loss-no-key.png)
