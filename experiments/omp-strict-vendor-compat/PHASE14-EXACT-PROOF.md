# Phase14 dedicated v2 exact vendor-compatible native proof

The historical Phase13 evidence remains attached to its own compiled bytes and
does not constitute evidence for Phase14. This is a new, download-only hosted
retest of the hardened Phase14 executable for three named OpenAI-compatible
providers. No runtime source change, rebuild, stock fallback, release, production
selection, vendor connection, paid request or real credential was involved.

## Exact provenance

* Native source commit: `11a7a7ea65c56281d63f6ec72007992420fcb251`
  (tree `74ca46f0848ee40924eb4ddb9767467d43abebd9`).
* Upstream OMP19.9.2 commit `7b1cdd452dae9650787ed1a42058ea1ee646d643`, Bun1.5.0.
* Strict literal RPC v2 patch SHA256:
  `12c5043d1702313c0e874cc4d0657fb156f0d5ee30e9e675c17a7a3c71295370`,
  marker count 23.
* Native source run [53236226078](https://github.com/linzhelan/omp-studio-rust/actions/runs/53236226078):
  all five jobs succeeded before this retest was triggered, including both
  bundled positive integrations.
* Vendor retest source commit `92f554d5bc1191faf2ad817834f88a722517427b`
  (tree `be29ec8cb5fb2cef4d1e3db93e819c192ebef17f`); exact source and
  [workflow](https://github.com/linzhelan/omp-studio-rust/blob/92f554d5bc1191faf2ad817834f88a722517427b/.github/workflows/experimental-phase14-vendor-compat-proof.yml).
  Test-only workflow intentionally remains on its independent branch
  `phase14-vendor-compat-proof`, not a production release workflow.

| Platform | Retained native artifact ID | Executable bytes | Executable SHA256 | Archive SHA256 |
| --- | --- | ---: | --- | --- |
| Linux x64 | 18439299031 | 394242576 | `83c71740c6ae84a611267a08f54abfa5948abd7333dbd3544977f63bdb3a706d` | `e7b9e6fd88878b67267426606150058a4f85e3fc31877ed121f20d5ef3162a2c` |
| Windows x64 | 18440353844 | 394700800 | `8c37b4c3886e4028fd36d5273634584b4e98912448009428db0702554ea8174f` | `303a3483d12d5b894f611498407bb6b4965459a4e160e7a5fdb1f699f3baa19d` |

The workflow verifies each retained artifact's metadata (ID/name, non-expired,
archive digest, producing run and source SHA) before download by exact run ID and
name using the pinned GitHub artifact action, then verifies executable byte
count, executable SHA256, patch SHA256 and marker count; the fixture independently
hashes the file and validates build evidence. No build fallback is defined.
The source branch does not produce a new executable or proof artifact.

## Observed hosted results

[Run 53236756429](https://github.com/linzhelan/omp-studio-rust/actions/runs/53236756429),
both jobs succeeded and logs were inspected:

* [Linux actual native, job 164862443140](https://github.com/linzhelan/omp-studio-rust/actions/runs/53236756429/job/164862443140):
  private D-Bus Secret Service, exact ELF executable.
* [Windows actual native, job 164862442942](https://github.com/linzhelan/omp-studio-rust/actions/runs/53236756429/job/164862442942):
  disposable hosted Credential Manager, exact PE executable.

Each platform ran the same three local synthetic HTTP/SSE preflight scenarios
and 36 rejected negative fixture requests (12 per provider). The actual
executable then completed all three named provider routes with explicit
fictional model IDs. Every route saw exactly eight accepted requests
`["text","read","read-result","write","write-result","deny","deny-result","restart"]`
(48 actual native-generated localhost POSTs across two platforms).
For every route: exact configured URL/path, auth and body model; streamed text
and fragmented tool arguments; per-call read/write approval, denied write
absent; approved file contents preserved; denied shell and unsupported host
tool/slash command; same UUID restart and restored journal; no directory or
proxy attempts; no synthetic credential in bounded RPC/diagnostics/fixture
tree; dedicated test slots verified and cleaned, stock slot absent. The
underlying fixture uses only already-compatible literal prompt strings and
does not relax Phase14's stricter literal prompt admission.

| Named provider | Synthetic native selected model | Accepted exact HTTP route |
| --- | --- | --- |
| DeepSeek | `deepseek/deepseek-fixture-chat` | `/chat/completions` |
| OpenRouter | `openrouter/openai/fixture-chat:free` | `/api/v1/chat/completions` |
| Google/Gemini compatible | `google/gemini-fixture-chat` | `/v1beta/openai/chat/completions` |

Each platform's actual log contains all three
`PASS vendor-compatible <name> synthetic explicit endpoint:` lines,
each reporting exact model/auth/SSE, approved read/write, deny, restart,
zero directory/proxy attempts, and the eight requests above. Both conclude:

```
PASS: all 3 OpenAI-compatible vendor-route scenarios on exact bundled native executable; synthetic endpoints only, no real providers or keys.
```

This verifies the named OpenAI-compatible profiles against local synthetic
endpoints, not vendor availability, production SKU compatibility, real
authentication, billing, gateway downstream handling, Google native Gemini,
Anthropic native or untested endpoints. It does not by itself authorize a
production artifact or release. The separate native source run covers strict
literal RPC and no automatic empty replay; this regression reuses the previously
reviewed exact synthetic vendor fixture without editing it.
