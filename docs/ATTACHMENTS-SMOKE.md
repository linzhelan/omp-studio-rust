# Attachment transport and native smoke (OMP 19.9.2)

The official `v19.9.2` [RPC contract](https://github.com/can1357/oh-my-pi/blob/v19.9.2/docs/rpc.md) advertises `maxFrameBytes=1048576`, `maxReassembledFrameBytes=67108864`, and protocol v2. The documented chunk transport is for runtime stdout only, not client stdin. Input is one JSON Lines request; the official client recommendation is at most the physical limit. A local diagnostic verified the runtime accepts a 2,561,533-byte unchunked request, but Studio deliberately keeps the negotiated recommended 1 MiB budget instead of relying on undocumented oversized input. It reserves request ID/newline headroom and accounts for escaped JSON text and base64 overhead exactly.

Oversized image import uses a bounded background worker. It produces a separately shown candidate with original and resulting thumbnails, dimensions, sizes and format. Only explicit acceptance adds the candidate to the draft; it is never sent automatically. The candidate may use PNG or lossy JPEG with a white background for transparency, as shown before acceptance. The model-capability result comes from official model input metadata; unknown is not represented as confirmed support. Final sending revalidates the current negotiated state, model and actual serialized size. Unknown capability does not imply a positive guarantee.

Oversized text files can instead be referred to via a verified project-relative `@` token. Only the path is submitted in the RPC frame; OMP can expand a limited preview (also in its `--no-tools` mode). Project boundaries, sensitive paths and stale/symlink checks remain in force. The preview is not the entire large file; additional tool reads, where available, follow OMP permissions.

## Verification

`python3 scripts/attachment-smoke.py /verified/path/omp` uses deterministic generated PNGs, a disposable isolated project/config/session and a loopback-only mock OpenAI-compatible provider, never user files or production credentials. Optional `--prepared-payload` and `--original-image` accept *synthetic* Rust preparation output; `--probe-unrecommended-large` separately exercises diagnostic oversized input.

Actual 19.9.2 local smoke results with the Rust attachment generation/preparation pipeline:
- Model input metadata advertised vision for the synthetic vision model, text-only for the synthetic text model.
- 1,921,013-byte generated PNG; explicitly prepared 760,835-byte candidate; input JSONL 1,014,630/1,048,576 bytes; the native provider received a valid 412,396-byte image (OMP normalized it).
- Diagnostic only: runtime accepted 2,561,533-byte unchunked input.
- 1,100,043-byte generated text file; 129-byte RPC frame referring to it; native model received its actual marker in a 123-byte truncated `<file>` preview, no tool call. Confirmed in both tool and `--no-tools` modes.

Independent offline attachment unit harness verified real image/serde/base64 libraries (GPUI data containers stubbed only) and passed 5/5 checks including exact JSON budgeting, candidate consent, bounded/corrupt image rejection and large-file references. Rustfmt --check passed on changed source. Full application compile, native GUI interaction and packaged Windows testing are not claimed by this isolated smoke.
