# Dedicated strict-mode route presets

This module is a **non-secret form helper**, not a new runtime capability. It only
proposes labels, provider IDs and Base URLs for explicit
`openai-completions` / Chat Completions selections. No model IDs, credentials,
headers, logins, catalog lookups, model requests, model installation, profile
creation or runtime activation are performed. The user supplies the model ID,
context/output limits and later any dedicated credential. The existing actual
adapter `Selection::new`, reviewed route/profile fingerprint, runtime
verification and explicit creation/import/launch confirmation remain mandatory.
This branch does not add a UI entry or change any production gate.

| Preset | Provider ID | Base URL (not complete request URL) |
|---|---|---|
| OpenAI Chat Completions | `openai` | `https://api.openai.com/v1` |
| DeepSeek OpenAI-compatible | `deepseek` | `https://api.deepseek.com` |
| OpenRouter OpenAI-compatible | `openrouter` | `https://openrouter.ai/api/v1` |
| Gemini OpenAI-compatible, not native | `google` | `https://generativelanguage.googleapis.com/v1beta/openai` |
| Ollama, loopback OpenAI-compatible | `ollama-local` | `http://127.0.0.1:11434/v1` |
| Custom OpenAI-compatible | user-provided | user-provided |

These base paths are from the official
[OpenAI Chat API](https://developers.openai.com/api/reference/resources/chat),
[DeepSeek first API call](https://api-docs.deepseek.com/zh-cn/quick_start/your_first_api_call/),
[OpenRouter Chat API](https://openrouter.ai/docs/api/api-reference/chat/create-a-chat-completion),
[Gemini OpenAI compatibility](https://aistudio.google.com/docs/openai) and
[Ollama OpenAI compatibility](https://docs.ollama.com/api/openai-compatibility)
documentation. They are not a promise that every model supports this particular
protocol or that the user's key works. The module does not infer model availability.

Historical Phase13 actual hardened bundle
[synthetic vendor proof](https://github.com/linzhelan/omp-studio-rust/actions/runs/53235017949)
verified DeepSeek bare root, OpenRouter namespaced model/variant, and Gemini
OpenAI-compatible paths using named providers `deepseek`, `openrouter`,
`google`, local synthetic models, fake credentials, real native SSE, approvals,
denial and restart on both Linux and Windows. That was no real vendor API
test. OpenAI and Ollama here are documented compatible routes; no live vendor
or local Ollama process was exercised in this preset module. Phase14 runtime
pin/host-adapter and actual GUI validation are separate work. Native Anthropic
Messages, Responses, native Gemini GenerateContent/Vertex, OAuth and other
protocols are intentionally not choices here.

OpenRouter is a gateway which can forward the prompt and approved file content
to downstream providers; a selected network destination does not assert end to
end single-vendor routing. Ollama's preset is strictly a numeric loopback
endpoint: `127.0.0.1` or `[::1]`, `/v1`, configurable nonzero port,
HTTP or verified HTTPS. It does not accept hostname aliases (`localhost`
included for this preset), LAN or cloud endpoints. This does **not** ensure
offline inference, since a running local service may itself delegate to cloud
models. Choose an already installed local model and run Ollama yourself.
The local server often ignores OpenAI-compatible API-key values; the current
strict dedicated storage/import contract still requires an explicitly supplied
local-only value. No value is prefilled, and users should not reuse a real
external provider key. The distinct provider ID `ollama-local` does not select
stock OMP's native Ollama protocol.

## Integration contract

Use `StrictRoutePreset::ALL`, `label()`, `provider_id()`, `base_url()`,
`description()`. All fields are pure non-secret strings. The default is Custom
with empty provider and URL. Switching presets must not send anything or
create/import a profile; clear the previous model ID or require explicit
re-entry/confirmation because it may belong to a different provider. Never
reuse a prior provider credential or change an existing strict profile route.

Before creating or reopening an actual Selection, call
`preset.validate_route(raw_provider, raw_base_url)`, then the existing actual
adapter `Selection::new` on the same input and explicitly review its canonical
output. `validate_endpoint()` returns an optional normalized UI display
spelling via `Result<String>`; it does not produce an authorization or profile.
Treat the preset as fixed for an active review: any edit/cancel invalidates the
review, and choosing a different destination requires a fresh review. No
preset should be auto-mapped onto an existing profile; explicitly reopen a
matching reviewed profile or create a distinct new one.

Four vendor labels constrain both provider ID and normalized official Base
URL. Wrong host/path/provider IDs require switching to Custom and reviewing
the actual endpoint. Ollama adds the stronger literal address/path constraints.
Custom requires an explicit syntactically valid provider and URL; it inherits
the general strict route restrictions (HTTPS or explicit loopback HTTP, no
credentials/query/fragment/escapes/traversal/ambiguous path) and rejects a
complete `/chat/completions` URL to prevent appending the route twice. Errors
are fixed, non-echoing messages: mistakenly entered secret text must not
be embedded in errors. The validator is still supplemental to the authoritative
strict runtime/adapter checks, not a network firewall or OS sandbox.

## Test evidence

Four focused unit tests cover exact six preset identities, normalized official
paths, provider/destination changes, custom/raw route syntax and non-echoing
errors, and numeric-only Ollama loopback (IPv4/IPv6/HTTPS/ports, non-loopback
and aliases refused). Ran the exact pure module in a standalone Rust test
harness using the repository-pinned `url=2.5.9` and `anyhow=1.0.106`,
four tests passed; rustfmt and Clippy warnings-denied checks passed. No full
GPUI build or GUI validation claimed on this source-only branch; no model,
credential, server connection or network action is required to run the tests.
