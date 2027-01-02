# Strict OpenAI-compatible vendor-route acceptance fixtures

Test-only, independent of the dedicated v2 runtime source. These fixtures do not
enable providers in the UI, install or pin an executable, publish a release,
or contact a real vendor. They test the explicit Chat Completions transport
against a synthetic loopback endpoint with a random fake API key, never OAuth.
The model IDs are deliberately fictitious; no claim about availability of a
named vendor SKU or a real-account request is made.

| Scenario | Explicit provider/model | Base path | Exact allowed POST |
| --- | --- | --- | --- |
| DeepSeek-compatible | `deepseek/deepseek-fixture-chat` | empty | `/chat/completions` |
| OpenRouter-compatible | `openrouter/openai/fixture-chat:free` | `/api/v1` | `/api/v1/chat/completions` |
| Gemini OpenAI-compatible | `google/gemini-fixture-chat` | `/v1beta/openai` | `/v1beta/openai/chat/completions` |

The chosen provider and complete model ID, including OpenRouter's namespace and
variant suffix, must survive configuration, ready/get_state/get_available_models
and the actual body without a fallback or rewrite. Gemini here is the explicit
OpenAI-compatible route, **not** `google-generative-ai`, Vertex, native
GenerateContent, or another API. The fixture does not open the native Anthropic
Messages API. Official route references: [DeepSeek](https://api-docs.deepseek.com/zh-cn/quick_start/your_first_api_call/),
[OpenRouter](https://openrouter.ai/docs/api/api-reference/chat/create-a-chat-completion),
[Gemini OpenAI compatibility](https://aistudio.google.com/docs/openai).

## Local verification (no native runtime or vault access)

```sh
node --check compat-fixture.mjs
node --check verify-vendor-compat.mjs
node --check selftest-vendor-compat.mjs
node selftest-vendor-compat.mjs
```

The same fixture handler is exercised over an ephemeral localhost HTTP listener
with Node 24: exact path/auth/model/stream, fragmented SSE text/tool argument
deltas and usage, a read/write round trip, explicit denial result or a terminal
denial without another model request, and restoration history contents. Twelve
negative requests per vendor (36 total) reject GET/models, query strings,
unapproved path, wrong model, no streaming, body secret, wrong/extra auth,
unapproved tools/fallback model list/prompt/unrelated tool result. Local test
passed all three scenarios, including both denial termination shapes. This
is only a protocol fixture self-test, **not** a native OMP or vendor test.

## Actual native full test (only after reviewed hardened artifact)

Use a disposable GitHub-hosted Windows or Linux runner, pinned Bun 1.5.0,
the exact hardened dedicated-v2 executable and its reviewed build-evidence JSON
under `RUNNER_TEMP`. Require the known reviewed hardened patch SHA-256 as a
separate argument; the script checks its evidence identity, exact upstream
commit, Bun version, marker count, and executable size/SHA-256. It does not
substitute any stock or arbitrary OMP runtime. Linux must use the existing
isolated private D-Bus Secret Service setup from the Phase12 actual positive
fixture (its `XDG_RUNTIME_DIR` must be inside `RUNNER_TEMP`).

```sh
# STUDIO_DISPOSABLE_HOSTED_PROBE=1; Linux also STUDIO_PRIVATE_DBUS_VAULT=1
# and exact existing private D-Bus vault setup.
bun verify-vendor-compat.mjs "$RUNNER_TEMP/path/to/omp" \
    "$RUNNER_TEMP/path/to/build-evidence.json" "$REVIEWED_HARDENED_PATCH_SHA256"
```

Each scenario creates its own fresh random ID and actual dedicated v2 OS slot,
requires exact absent stock and owned synthetic slot, verifies genuine
bootstrap/readiness/import via stdin, and uses exclusively trusted local
fixture endpoint. The script checks exact provider/model/API/base URL and
selected-only roster. It prompts readonly text through actual SSE; denies a
shell and builtin; approves precise read and write calls using their actual
dialog IDs/tool names/arguments; explicitly denies a separate file write;
checks actual filesystem and completed settlement; restarts same UUID,
verifies bounded dedicated native history and sends a new prompt that must
carry approved prior interaction context on the wire. It asserts requests
arrive as POST to the exact path (no query), Bearer header is the generated fake
key, body model is exact, stream true, tools limited to read/write or none,
body never contains a credential, and actual ordered tool calls/results match.
No GET/HEAD directory or discovery probe and no proxy attempt is accepted.
There is no speculative fallback provider or client-side model switch.

The fixture scans bounded dedicated files for both fake API key and actual
test-generated master key, checks RPC frames/diagnostics, and removes only
known owned test slots on the disposable runner. The stock vault must stay
absent. Its ordinary-HTTP proxy trap is operational evidence of no observed
unapproved traffic, not an OS-level firewall; the hardened runtime's separate
transport routing negative tests cover bypass attempts. No actual vendor
endpoint, API key or paid service is contacted. No live vendor billing,
reasoning, model availability, native Windows GUI, or OS sandbox claim.

## Actual exact hardened bundle evidence (2027-01-02)

Both hosted jobs in [run 53235017949](https://github.com/linzhelan/omp-studio-rust/actions/runs/53235017949) succeeded: [Windows native PE, job 164856822489](https://github.com/linzhelan/omp-studio-rust/actions/runs/53235017949/job/164856822489), [Linux native ELF, job 164856822781](https://github.com/linzhelan/omp-studio-rust/actions/runs/53235017949/job/164856822781). Test-only source commit `f0a00d1fed106553a2fcc3080f251c4df59b66ec`, temporary proof workflow `5af12ccd7dc12b4b51746cb1123ffc029a1575c1` (not included in this clean source branch). Both jobs independently checked the retained exact artifacts from already all-green [hardened base run 53234495662](https://github.com/linzhelan/omp-studio-rust/actions/runs/53234495662), source `a34452b829c9434a3017e5ca05f020ebfcea7f3c`, upstream OMP 19.9.2 `7b1cdd452dae9650787ed1a42058ea1ee646d643`, Bun 1.5.0, strict route hardened v2 patch SHA-256 `5e03757afd7c7a93d55864b2c15922cc45eb7d68f9c8bd8a47b5a8bae4f45f47`, marker count 20. No runtime rebuild, source change, fallback or release.

| Retained artifact | Bytes | Executable SHA-256 | Artifact ZIP SHA-256 |
| --- | ---: | --- | --- |
| Windows PE 18438658995 | 394,693,632 | `112aab338288abe6371eaaad9f338966b8879eff7ebea7a09498b4e0abb7c092` | `c50e6995fc1ef3afb5489603381f71af59a5828ce814e87d8fe8824e25122e08` |
| Linux ELF 18439536961 | 394,234,384 | `a32e984696a1eff1d79302beabcce79e9a39cdf1e59cfa333ab2d13861e53709` | `52abc69a3d687cea5067a1094101e958ac8712bec5d683bd83a81be39976ee9e` |

Actual native executable accepted all three named-provider synthetic explicit paths on **both** OSes, including OpenRouter's exact slash/variant ID. Each made exactly eight approved local inference POSTs: `["text","read","read-result","write","write-result","deny","deny-result","restart"]`. Total 24/native OS, 48 across both. Actual streamed text and fragmented tool-call arguments, precise one-time approvals, actual read and write results, explicit denial (actual denied-tool result on both OSes; no denied file), restored same UUID and replayed previous approved context; zero discovery GET/HEAD or blocked proxy attempts. Actual RPC event types on each case: agent_end, agent_start, available_commands_update, extension_ui_request, message_end, message_start, message_update, prompt_result, ready, response, session_settled, tool_execution_end, tool_execution_start, turn_end, turn_start. All 36 negative local handler requests also passed on each hosted OS. Each dedicated synthetic slot and the stock-absent invariant checked, no fake API or master key found in bounded fixture files/frames/diagnostics, only known synthetic test slots cleaned. Both logs end with the explicit **PASS all 3 OpenAI-compatible vendor-route scenarios** marker.

This establishes the named OpenAI-compatible route shape through the exact actual hardened bundled runtime, with local synthetic traffic. No real vendor API, credentials, remote model, model SKU, billing or server-side vendor routing were tested. Native Anthropic and native Gemini protocols remain deliberately outside scope. No production pin or GUI enablement follows automatically from this evidence.
