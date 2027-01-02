# Native installed plugin inventory

The Skills / 插件 settings section now has a separate installed-plugin report. It is **not** an online marketplace, or the active session's loaded extensions. It uses the pinned official OMP v19.9.2 [plugin manager CLI implementation](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/packages/coding-agent/src/cli/plugin-cli.ts) and [installer contract](https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/docs/plugin-manager-installer-plumbing.md).

Ordinary local Settings refresh still does not invoke an OMP plugin command. Clicking **读取原生插件** brings up a confirmation tied to the exact current project, native agent path and runtime setting. Only explicit confirmation starts a bounded background native `--version` check and then `plugin list --json` for the verified version 19.9.2. Different versions use the official terminal fallback rather than an unverified schema. Local runtime bootstrap can produce its own logs; Studio does not ask OMP to load or execute an extension, install/update/toggle a plugin, or query online catalogs. Cancel does not launch the query.

The native CLI returns its union of known npm/link packages and marketplace registry entries. Studio displays safe package/registry identifiers, reported versions, scope, enablement state, selected feature count and any native project-shadow indicator. It keeps distinct matching user/project rows instead of falsely collapsing them. The npm report includes project overrides in its state; marketplace entries are registrations (not proof that their on-disk packages are healthy). Mixed entry state is labeled rather than guessed. The result shows its query timestamp, offers scope filters, and can be explicitly refreshed. No raw JSON, plugin code, install path, manifest description/schema/default, settings values or raw subprocess diagnostics are shown or persisted. Unknown/malformed schema fails closed. A bounded selective serde parser discards nested unknown fields; error messages never embed the original response.

Native enable/disable, upgrade, uninstall and diagnostics remain through the official CLI handoff. This view does not imply direct mutation or live session restarts. Do not use an invented marketplace or loaded-state status.

## Validation

Read source at OMP 19.9.2 commit 7b1cdd452dae9650787ed1a42058ea1ee646d643. Before the cloud workspace reset, the locally verified official Linux executable (SHA-256 `736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f`) was actually invoked with isolated HOME, PI_CODING_AGENT_DIR, project, XDG directories, blocked external HTTP proxies, and synthetic native registries. The real command returned:
- package fixture-linked-plugin, version 1.2.3, enabled, default features;
- project fixture-plugin@synthetic-catalog, 2.0.0, enabled;
- user fixture-plugin@synthetic-catalog, 1.0.0, enabled, native shadowedBy project.

A harmless synthetic extension with a file-write sentinel was not imported. The raw **synthetic** CLI output contained a sentinel manifest credential default, proving that raw CLI JSON is unsuitable for UI exposure. This is why the parser whitelists metadata.

Reproduction: `python3 scripts/plugin-catalog-smoke.py /verified/omp --sha256 <official-checksum> --output /new/synthetic-plugin-fixture.json`. This script creates only temporary synthetic state and accepts **only a new output path**. Run the optional parser fixture test with `OMP_STUDIO_TEST_PLUGIN_FIXTURE=/new/synthetic-plugin-fixture.json cargo test actual_native_fixture_output_is_parsed_selectively -- --ignored`. Never use production plugin list output.

New Rust unit tests cover scope and shadow, mixed state, exact version/command gate, secret/default/path discard, invalid/duplicate/mismatched rows and bad version redaction. The cloud reset deleted the previously prepared local source and toolchain before these Rust tests could run, so full Rust build, GUI validation and the newly packaged smoke script are pending integration (not claimed here). The pre-reset native subprocess fixture evidence above is genuine.
