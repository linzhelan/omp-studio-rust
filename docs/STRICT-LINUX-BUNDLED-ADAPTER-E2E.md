# Linux bundled ELF 的真实宿主适配器实验

不开放 Linux 生产模式。此分支仅验证此前已测试发布的 exact ELF（394193424 bytes，SHA256 `7dfe7b2926f53361c09a27634784dd732dcd1afc2b62f10951a64dec6b8a4f27`）通过实际 Studio Rust adapter。发布来源为 [experimental-omp-v19.9.2-strict-phase11](https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase11)，原始 native bundled run 53229361748 和 promotion 53231126822 均实际通过；此前宿主 Windows 已验证。

仅 `cfg(test,target_os="linux")` 的测试 adapter 可在明确 GitHub-hosted disposable runner、独立 `dbus-run-session` Secret Service、runner temp 下私有 runtime dir 子作用域、明确 private-vault probe marker 下继承私有 D-Bus address/runtime dir。没有把 fixture bus 或 proxy 继承逻辑加入生产 build。测试 wrapper 检查真实 synthetic slot 初始不存在，在独立 provision profile 用实际发布 ELF 合成 master；只允许清理本次拥有的值。不会访问用户现有 Linux keyring、模型凭据或付费模型；所有非 localhost proxy request 拒绝且计数。Linux production pin 不存在，GUI_ENABLE 仍 false。

将 Linux exact asset 的本地 verified copy（仅测试内部 pin）执行权限置 0700、检查完整 hash，以真实严格 profile bootstrap/status/import/ready/staged read/write approvals/deny/vault loss 流程重新验证；不伪造 Linux 安装产品支持。独立 Linux CI 验收通过前不能声称 actual Rust bundled E2E 成功。基于同一严格 source 的本地 harness 6 常规 tests、Windows GNU all-targets typecheck 和 fmt 已通过。

## 实际 Linux 已发布 ELF + Rust adapter 验收通过

第一次 [run 53231865699](https://github.com/linzhelan/omp-studio-rust/actions/runs/53231865699/job/164846583429) 实际 full Studio compile + regular/synthetic tests 绿，但 bootstrap 后 profile permission check 安全拒绝；没有放宽路径/私有权限要求。后续修复 Unix 子进程 `pre_exec` 仅在子进程使用 `umask(077)`，未修改 Studio 进程或用户全局 umask；合成 native fixture mkdir 回归测试绿。

[run 53232206614 / Linux job164847667853](https://github.com/linzhelan/omp-studio-rust/actions/runs/53232206614/job/164847667853) 完整 green，tested source `59b387f71a2c47c58fc93ef610a511674b19b3f3`。实际发布 ELF digest/size/source/promotion verification、真实 full Studio 6 regular tests、2 explicit synthetic tests、1 actual bundled native test（65.91s）全通过。测试在 runner temp 创建私有 DBus Secret Service/gnome-keyring，仅使用 disposable synthetic vault，实际 strict profile bootstrap/status/encrypted import/ready 验证、SSE model text、read/write 单次 approval 与拒绝、vault loss pending write 与后续 inference 拒绝、无 persisted synthetic key、zero blocked external proxy。Log artifact ID18439370944 ZIP SHA `b7c172bbae4b8f087c0b95169ce486ed989ae99594f3fe05413691395ddcddf8`（临时 CI evidence）。

这是实际 Linux host adapter + 已发布 ELF 的证据，不是生产 GUI 或用户 session vault lifecycle 验收。Linux test-only DBus 环境继承和测试 runtime executable setup 不进入生产，Linux production pin 仍 unavailable，Phase11 Windows-only explicit reviewed install 不变。未来 Phase12 dedicated vault 需其独立 artifact/host/GUI proof。
