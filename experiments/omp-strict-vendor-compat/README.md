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

Native proof is **pending** the exact hardened runtime artifact and actual
Windows/Linux execution. Do not promote or activate a production runtime based
on the fixture's localhost self-test alone.
