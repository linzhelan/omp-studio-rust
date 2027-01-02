# 实验 v2 新建专用 Windows 配置的 ACL 边界

Phase12 public promotion 暂停（standalone model route hardening 待新的真实 bundle 和宿主 proof）。此独立 source 分支不 pin v2 发布、不启用 GUI/key/run，避免在已有用户目录上改 DACL。旧 Phase11 `strict-managed-v1` 仍保持原行为；新 v2 目录明确 `strict-managed-v2`，和 native 要求的 profile ID 父目录/agent leaf 一致。运行时安装 metadata 明确 download asset vs installed basename/managed path，后续 v2 发布可以用不同 basename；不覆盖旧 v1 二进制，manifest schema3/version pin 防止混用。

## Windows ACL 处理（仅 fresh dedicated-v2）

- 使用 [OpenProcessToken / GetTokenInformation primary token](https://learn.microsoft.com/en-us/windows/win32/secauthz/access-tokens) 的真实 TokenUser SID，而非环境用户名。获取 SID 失败或 LocalSystem service context 不支持即拒绝。
- 通过 [CreateDirectoryW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createdirectoryw) 传入 [明确 SDDL security attributes](https://learn.microsoft.com/en-us/windows/win32/secbp/creating-a-dacl)，原子创建新目录：owner 为 process token user SID，protected DACL，仅 current user + LocalSystem 两个 inheritable full-control ACE，非默认继承。CreateDirectory 已存在即拒；绝不调用 SetSecurityInfo 或改已有 user/stock/v1 ACL。
- v2 已有 base/runtime/profiles/profile root/host 子目录必须通过 canonical plain non-reparse dir + [handle GetSecurityInfo](https://learn.microsoft.com/en-us/windows/win32/secauthz/security-descriptor-operations)，owner exact current SID、DACL present/non-null/protected、恰好 current SID + SYSTEM allowed ACE、继承标志和 file mask 严格匹配。Native 创建的继承目录/数据库文件/sidecars/manifest/route/lock/runtime copy 允许相同两 ACE 的 inherited 版；native-created descendant owner 允许 user、LocalSystem 或 Builtin Administrators（系统/管理员原本具有高权限），不允许未知 owner/ACE。验证现有路径不写 ACL。
- Profile boot/import/status/RPC 每次 path verify 时检查。任何未知/额外权限、不安全 owner 或不支持 secure ACL 的文件系统 fail closed。明确说明不是 OS 沙箱；同一用户恶意程序、管理员、SYSTEM 或已有父目录删除/替换权限不被此 ACL 保证阻挡，也不保证阻止所有 TOCTOU，更不能将此宣传为完整的 OS-level 隔离。
- Unix 子进程专用 restrictive umask 077，源自实际 Linux Phase11 宿主验证中的失效/修复；不修改 Studio 进程或用户全局 umask。

## 验收

测试构造一次性 synthetic broad parent（包含 Everyone），真实 adapter install 创建新的 protected v2 root/runtime，验证 inherited runtime file/profile/database/.omp ACL。构造已有 broad v2 root，read-only status 拒绝、安装拒绝、marker/ACL 不变、不创建新 runtime、不触及 v1。只使用 temp 路径/测试文本 bytes，不执行 PE、无 OS vault/模型。独立 adapter harness 7 常规＋3 Python synthetic tests 通过，Windows GNU all-targets 校验通过，待 actual Windows job 结果；后续 hardened native v2 fixture 必须实际从已审核 PE 执行同样 protected root/vault/profile path 并验证完整链路。此分支仍生产 gate false。

## Actual Windows ACL fixture 与后续 session ACL 已完成源码

[run53234164666 / job164854051194](https://github.com/linzhelan/omp-studio-rust/actions/runs/53234164666/job/164854051194) 全 actual Studio Windows 测试 7 passed/0 failed，2 hosted secret tests ignored；tested source `19709b79905d2e256644dbc062f80052d892f4c8`。真实 Windows 证据：受保护 v2 根/runtime/agent directory/file 在 intentionally broad synthetic parent 下创建成功；existing broad ACL 被拒，不重写，原 marker 仍存在且未触及普通或 v1 root。Logs artifact 18439352585, SHA256 zip e45911f1e4b8a997a941d5160983b66342e303576ea9e54431c8bfc01de0fb45。

新增 journal 路径 ACL check：native validated new-session `get_state.sessionFile` 的 exact canonical parent chain，检查到 sessions root，不读取其他 history 内容；在启动、prompt、positive file approval 与 actual settlement recheck v2 directory/file ACL。测试 inherited native-created journal 与拒绝 intentionally broad journal ancestor。合并 UI agent `a6b2c5a65a032ef0006b4eafabdca48e62535cf1` 的 typed PromptAccepted / replay guard：只有 exact busy ID 成功 response 才确认用户 draft，duplicate/missing ack 拒绝，已决定 call 不允许重复 dialog。Local adapter checks 7 ordinary +4 synthetic actual subprocess tests / Windows GNU all-targets / fmt pass；新增 journal checks 将在新的 actual hardened artifact host E2E 中再验。

Native Phase13 route hardening 已 source proof，待真实 Windows/Linux bundled positive；只有新 exact artifact pin 文件添加才启动 hosted v2 Rust test。旧 Phase12 artifact proof 不被当作新 hardening proof，不公开发行或启用 v2 gate。
