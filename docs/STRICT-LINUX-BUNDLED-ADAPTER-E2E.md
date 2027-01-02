# Linux bundled ELF 的真实宿主适配器实验

不开放 Linux 生产模式。此分支仅验证此前已测试发布的 exact ELF（394193424 bytes，SHA256 `7dfe7b2926f53361c09a27634784dd732dcd1afc2b62f10951a64dec6b8a4f27`）通过实际 Studio Rust adapter。发布来源为 [experimental-omp-v19.9.2-strict-phase11](https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase11)，原始 native bundled run 53229361748 和 promotion 53231126822 均实际通过；此前宿主 Windows 已验证。

仅 `cfg(test,target_os="linux")` 的测试 adapter 可在明确 GitHub-hosted disposable runner、独立 `dbus-run-session` Secret Service、runner temp 下私有 runtime dir 子作用域、明确 private-vault probe marker 下继承私有 D-Bus address/runtime dir。没有把 fixture bus 或 proxy 继承逻辑加入生产 build。测试 wrapper 检查真实 synthetic slot 初始不存在，在独立 provision profile 用实际发布 ELF 合成 master；只允许清理本次拥有的值。不会访问用户现有 Linux keyring、模型凭据或付费模型；所有非 localhost proxy request 拒绝且计数。Linux production pin 不存在，GUI_ENABLE 仍 false。

将 Linux exact asset 的本地 verified copy（仅测试内部 pin）执行权限置 0700、检查完整 hash，以真实严格 profile bootstrap/status/import/ready/staged read/write approvals/deny/vault loss 流程重新验证；不伪造 Linux 安装产品支持。独立 Linux CI 验收通过前不能声称 actual Rust bundled E2E 成功。基于同一严格 source 的本地 harness 6 常规 tests、Windows GNU all-targets typecheck 和 fmt 已通过。
