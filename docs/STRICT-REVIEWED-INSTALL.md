# Windows 专用实验严格运行时：已发布产物的验证安装

[实际 native packaged proof](https://github.com/linzhelan/omp-studio-rust/actions/runs/53229361748)；[实际 Windows Rust adapter proof](https://github.com/linzhelan/omp-studio-rust/actions/runs/53230014323/job/164840638540)；[经明确批准的单独 promotion](https://github.com/linzhelan/omp-studio-rust/actions/runs/53231126822/job/164844355613)。发布任务实际完成，重新核验构建与 Adapter 两项原始证明、Windows/Linux 字节指纹、全部 release asset size/hash 后才发布非 latest、非正式实验 prerelease。源码提交 `798ec2505c4da92381bef82c838e3a9551330c8e`，promotion authorization commit `45ea8b9890cba5a5876c890c3c2cca8593c1ddc8`。

[实验发布页面](https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase11) 的 Windows x64 文件 `omp-windows-x64.exe`，394653184 bytes，SHA256 `d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42`。未签名的实验产物（不是官方 OMP 发布），固定精确 provenance/hash，不伪造签名信任。不采用 latest、普通 OMP、用户 config/env/debug override。Linux native runtime 正向验证通过，但本宿主 Linux 完整 E2E 尚未完成，不开放 Linux pin。

## 只验证安装，不会执行

- `reviewed_runtime_release()` 仅 Windows x64 返回经过审核的静态 release option；提供 tag、文件名、大小、SHA256、source commit、固定 GitHub release URL 给 GUI 显示。没有自行联网或下载。
- GUI 需要用户明确选择已下载的本地 PE；worker 调用 `Manager::installed_state(studio_home)` 仅检查已存在的 dedicated path/普通非重解析文件/完整大小与 SHA，返回 Missing/Verified/Rejected。无目录写入或 vault 访问。
- 明确确认后 worker 调用 `Manager::install_verified(studio_home, source_exe)`, **只读源，不执行**；先校验 source 普通文件/父路径/长度/hash，确定匹配才创建专用 `strict-managed-v1/runtime`。临时文件有界复制、再次复核完整 hash、同步、`persist_noclobber`，安装结果必须通过同样的 `Runtime::verify`。已存在有效文件返回 AlreadyVerified，错误/其它文件拒绝、从不覆盖，普通 runtime 和普通 profile 未触及。没有同用户权限恶意程序隔离保证。
- `GUI_ENABLE = false` 与 install-only 审核是两道独立门禁：`Manager::production` 仍在任何目录/子进程/密钥访问前拒绝。待真实 integrated GUI 生命周期与逐次审批通过验收才可公开启用。安装不 bootstrap vault 或读取/修改已有 key，启动依然要求 existing verified OS vault、准确独立 profile marker、明确模型 endpoint 和用户确认。禁止 stock fallback、自动迁移及未确认重试。

本地独立 harness（真实 adapter、FrameDecoder 与 synthetic fixture，不编译整套 GUI）6 正常 tests、2 explicit synthetic process tests 全通过；Windows GNU all-targets typecheck、fmt check 通过。Windows actual installation/cross-tested runtime 新的 branch-only workflow 将从已发布 release 下载确切资产、核验 remote digest、promotion run + 本地字节和 manifest 后，以真实 Rust `install_verified` 入口验证安装/幂等再执行既有真实 Windows vault/SSE/file approvals/loss 路径。尚需实际新 CI 结果，不把 cross-typecheck 当成 Windows 安装 proof。

以前 [adapter design](STRICT-MANAGED-ADAPTER.md) 与 [bundled proof](STRICT-BUNDLED-ADAPTER-E2E.md) 的尚无批准发布说明是对应旧阶段的历史记录；本阶段仍未开放密钥/运行门禁。

## 实际已发布 Windows PE 安装 + 宿主端到端验收通过

[托管 run 53231601540 / Windows job 164845747668](https://github.com/linzhelan/omp-studio-rust/actions/runs/53231601540/job/164845747668) 已实际绿色，tested source `67a7ad3e3d953749b1adc3c060c88b484c736f8f`。GitHub release metadata/fingerprint 与 green promotion 核验通过后精确下载 **已发布** Windows PE （不是新构建），完整 Studio Rust test target 编译。5 常规 tests 通过，1 ignored dedicated hosted test 单独实际运行通过（184.65 秒）。`Manager::install_verified` 真实调用、已安装状态与再次安装幂等核验，未覆盖普通 runtime。日志确认 actual strict adapter bootstrap/status、encrypted import、ready/profile/session/tools、SSE、read/write 单次 explicit approval/deny、vault loss pending write 和后续 inference 拒绝。Runner disposable synthetic vault，未访问真实用户 key/模型，未持久化 synthetic key，zero blocked external proxy。Artifact 18439150469 (ZIP SHA-256 `4983c406024e97a9bb886d620dbe891d290fbde86415ec8da6ea4afb2ae53d6e`, 临时 CI 日志)。

本次验证完成已审阅发布字节与实际 Windows 安装/宿主链路。**GUI_ENABLE 仍 false**，不能把 test-only hosted slot 初始化当成 fresh-user production vault bootstrap；Phase11 生产路径仍需要已存在且已验证 OS vault，不能创建/覆盖普通槽。未来 Phase12 独立专用槽 bootstrap 需新 runtime proof。
