# Actual native plugin inventory GUI smoke

**Integrated eighth-round debug executable** SHA-256 `8aa3897895e82d0309c6fd8310af1c7302b5c7cf48777dd70373e5aa25558584`; integrated source initially 179 tests passed. Linux GPUI/X11/Xvfb, software Vulkan, 1440×1000. Verified official OMP 19.9.2 Linux binary SHA-256 `736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f`. A fixture-only executable wrapper counts just the exact version and plugin-list command forms, then execs the actual native runtime unchanged. All OMP responses come from the real runtime. The profile, native registry, project and plugin manifest are generated temporary state, external HTTP proxies blocked, no real credentials, accounts or workspaces.

## Explicit consent, not automatic plugin loading

Entering Settings → Skills / 插件 automatically refreshes only local settings. The plugin card remained “尚未查询”; the wrapper counted **zero** native plugin-list commands. Clicking 读取原生插件 only displayed an independent local CLI consent card. Clicking cancel returned to the prior state with zero list commands.

![No automatically launched plugin query](screenshots/plugins/03-no-auto-query.png)

![Exact command and data scope confirmation](screenshots/plugins/04-confirm.png)

![Canceled without executing list](screenshots/plugins/05-canceled.png)

A normal local settings refresh also did not run the plugin query. Only an explicit second click on 确认读取本地列表 caused the native CLI list. The official 19.9.2 response displayed **three real registry records**: the package 1.2.3 reporting enabled, the project marketplace 2.0.0 reporting enabled, and the global marketplace 1.0.0 reporting enabled but shadowed by the project. The report includes query timestamp, explicitly states it is not live monitoring or proof of current-session loading, and shows no plugin install paths, manifest description, schema or stored/default secret values.

![Actual native registered rows and scope precedence](screenshots/plugins/06-native-results.png)

Scope filters used the same stored result, not a new runtime call. Project filter produced the single project marketplace record; global filter produced two global records. The wrapper count remained one throughout.

![Project-only native registration](screenshots/plugins/07-project-scope.png)

![Global records and native project-shadow indicator](screenshots/plugins/08-global-scope.png)

## Re-query after genuine changed synthetic project configuration

An external fixture operation changed only the generated project marketplace registration to disabled and wrote a generated project plugin override disabling the global package in the current project. The prior result remained clearly labeled a snapshot, not a continuously updated truth. Explicitly confirmed another native query. Actual native OMP returned both newly disabled states and the global marketplace row stayed enabled, with project shadow indication removed. The global runtime lock was unchanged.

![Actual re-query reporting project disabled, package override and unshadowed global registration](screenshots/plugins/12-refreshed-native.png)

Final machine checks: exactly **two** deliberately confirmed `plugin list --json` calls and zero unexpected CLI commands. Native version probes are tracked separately. The synthetic extension's write sentinel was absent; no synthetic secret/default/description sentinel in the GUI process log or persisted Studio profile. Before test-controlled project change all fixture registry, lock and manifest hashes matched original; afterwards all global files remained identical. No GUI panic observed. The packaged `scripts/plugin-catalog-smoke.py` also reproduces native disabled-project and package override semantics independently, without changing global settings.

Scope: actual Linux GUI and stock OMP query, not Windows or real provider tests. The interface reports native installed registration state; official CLI handoff remains for mutable plugin management and diagnostics. No claim of running-session plugin load status.
