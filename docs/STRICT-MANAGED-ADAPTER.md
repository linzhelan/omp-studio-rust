# 专用严格 OMP 配置 adapter（实验源码，生产能力关闭）

**目前没有图形化 API Key 录入入口，也没有将实验 OMP 替换正式 Runtime。** 这是一套独立的 Rust 能力边界与临时进程验证，编译进入工作台，但正式入口 `Manager::production` 先判断已审核 Windows x64 发布 pin，当前硬编码 `None`，在访问配置、启动进程、分配密钥输入之前立即拒绝。设置页仅显示不可用原因。普通 Agent、现有 OMP 配置、模型设置和官方 Runtime 更新均保持不变。

## 与实验上游的对应

- 实际 Phase9 源实验 [phase9-strict-file-rpc](https://github.com/linzhelan/omp-studio-rust/tree/phase9-strict-file-rpc)，基于 OMP 19.9.2 上游固定提交 `7b1cdd452dae9650787ed1a42058ea1ee646d643`，已在 [Windows CI 实际 native 源 RPC 测试](https://github.com/linzhelan/omp-studio-rust/actions/runs/53225679102) 的独立合成 vault 槽中验证每次明确审批的 read/write、无 shell/MCP/host/extensions、已封存 API Key、SSE、历史和 vault 失效拒绝（源码 `d0a7f7b69e936fd4d7307c2ce97fdba1fea00943`，45/45 + 1/1）。
- 上述工作流的无实际 vault PE 启动样本并非签名发布产物，不能作为已批准 production pin。**现有实验二进制没有以下 status/ready capability extension**；普通 ready、版本号、命令行 help、自报 capability 或已通过局部源码测试均不能替代可信签名发布和精确 SHA-256。当前 adapter 会明确拒绝它。
- 固定协议实参来自已验证源码：仅在新的独立 profile，`PI_CODING_AGENT_DIR` 为专用 canonical agent-dir；首次 `auth bootstrap --require-encryption --studio-strict-id <64 lowercase hex>` 不设置 strict ID env，要求已经存在的 OS vault master，不创建/替换 master、不迁移库；后续明确设置公共标记 `OMP_STUDIO_STRICT_PROFILE_ID`，固定 `auth import --require-encryption -`，密钥仅在有界 stdin JSON 中传递；严格批准文件模式精确启动 `--mode rpc-ui --session-id <UUID> --no-tools --tools read,write --approval-mode always-ask --untrusted-project --no-extensions --no-skills --no-rules --no-context-files --no-lsp --no-title --thinking off --model <provider/id>`。无 `--no-ui`，文件读取/写入须单次 UI 批准。无任意命令、配置 setter、shell、MCP、host tool、图片或 prompt 排队。

## 未来的正向能力协议（与 runtime 实验协作约定的接口）

只有人工审核过的已签名发布产物、精确平台/大小/SHA-256、对应源码 commit，且完整 OS vault/profile/外部 provider 生命周期审计获准时才能调整硬编码 production pin。这不是可修改的配置、环境变量、CI artifact 或普通版本号。Rust 实际进行精确字节校验；签名发布与 provenance 审核是 pin 的前置条件，不是 adapter 自行声称已验签。

1. 在任何密钥输入和再次导入前执行专用无秘密查询（绝不使用普通 auth export/key 或试探性导入）：

   `omp auth studio-strict-status --require-encryption`

   精确单行有界 stdout JSON：

   ```json
   {"type":"studio_strict_status","capabilityVersion":1,"profileId":"<public 64-hex ID>","status":"ready_for_encrypted_import","keyStorage":"existing_os_vault_verified","capabilities":{"strictImport":true,"rpcModes":["readonly_text","approved_file_read_write"]}}
   ```

   仅 exit 0、空 stderr、精确 schema/公用 profile ID/能力/状态允许。此未来 command 需由 runtime 实际验证物理 DB 身份、schema、marker challenge、所有行封存、现有 OS master 且不写入/迁移任何凭据。其他状态、额外字段、截断、无 vault、身份不匹配均无 permit。当前上游未实现该命令。
2. RPC startup 的标准 ready 帧同时携带以下 `studioStrict`（未来字段，现有实验源无此字段），其本身不证明 provenance：

   ```json
   {"capabilityVersion":1,"profileId":"<public ID>","mode":"approved_file_read_write","provider":"selected-provider","modelId":"selected-model","sessionId":"<new UUID>","activeTools":["read","write"],"keyStorage":"existing_os_vault_verified"}
   ```

   宿主要求严格 ready、标准 RPC negotiation v2、相同 profile/model/new UUID、正好 read/write 工具、禁止 bash marker；随后关联 `get_state`，再验证 model、session UUID、settled/streaming/queue/pending、实际 dumpTools 和仅属于专用 agent 的新 lazy journal。启动未验证前没有用户 prompt。任何未核验或不认识的关键输出中止连接，不启动普通 OMP。

## 宿主边界与采用方式

- 父目录在 Studio home 下单独的 `strict-managed-v1`；运行时安装/验签服务未来需把批准的严格 Runtime 放入其 `runtime` 目录。只有显式确认、随机 ID、新目录才能初始化 profile。子目录具备独立 agent/home/config/data/cache/tmp/natives/sterile-cwd；已存在普通配置不作为输入。路径拒绝软链接、Windows reparse、project/profile 重叠、已有目录冒充 profile；host manifest 只有非秘密 profile ID、runtime release/source/hash、模型和项目路径，exclusive lock 防止此 adapter 的同时占用。重新打开用 ID 和严格 manifest/status，非任意路径。
- 子环境 `env_clear`，通过系统路径（Windows GetWindowsDirectoryW/GetSystemDirectoryW）和专用目录构造，不继承原进程 API Key、登录 token、任意 PATH、profile override、broker 或模型授权变量。bootstrap 不带 marker；后续 marker 是公共 ID。认证子进程使用 sterile cwd 及失败代理（非 OS 网络沙箱）。拒绝已知 project/profile dotenv、.omp/.pi/MCP 或自定义模型配置覆盖，仅检查名称而不读取 dotenv 内容。目前只准备固定 native provider/model，不提供任意 base URL 或 provider config 导入；未来发布须独立确认 provider 路由、外联和配置加载层，未宣称网络硬隔离。
- Windows 验证文件锁（拒绝写/delete sharing）与 Job Object kill-on-close（分配成功才允许写秘密），Unix 测试进程组；每次启动严格固定文件大小/hash，无普通 PATH fallback。只在 worker 使用操作；UI 不能在 Render 执行阻塞 I/O。
- `ImportReview` 提供精确 provider/专用目标预审；明确确认后才产生独占 `ImportEntry` 的固定容量 ASCII 缓冲。当前生产 gate 关闭、无 UI 实例化。未来确认后重新验证无秘密 status，stdin 借用序列化零化 buffer，固定 import argv；不写入 settings/host manifest/argv/env/剪贴板/普通 InputState，不把任意 stdout/stderr 或解析错误交给日志；输出有界并零化，未知/超时结果标记未确认，不自动重试/回退。零化是有限的最佳努力，不能声称 OS、运行时或中间库内所有内存副本都不可读取。
- 宿主使用独立 `StrictSession`，不是宽权限普通 Agent。仅新显式 session UUID、严格 literal 文本（暂不允许 @ 引用、slash/shell 前缀、图片、queue），一个 pending prompt；审批绑定真实 tool_execution_start 的 read/write 调用 ID、路径、完整内容摘要和精确 dialog ID，唯一 token 只能消费一次；仅接受 runtime 的 Approve Once/Approve + Deny 两项、默认 Deny。UI 未来必须展示完整 write 内容和路径才能确认；无 broad/folder/session 允准、无假造请求、无宿主工具实现。未批准的成功 tool result、vault/refusal、未知关键帧、EOF 触发停止；只允许显式 abort/idle close，不伪造成功，不重放。
- **本轮没有完整聊天/快照 UI 集成或严格历史恢复。** 每次启动是用户明确新建的专用 session，专用 profile 可经 ID/status 再开，但不将旧 Studio 会话、普通 OMP journal 和项目凭据拼接进去，后续须与 Phase8 verified journal 恢复机制整合。独立 profile 不意味着同一 OS 用户进程隔离：Windows Credential Manager 同一用户可以读取同名槽，OMP master 是现有用户全局 vault 项；普通用户手动操作/恶意同用户进程仍可能访问、删除或替换资源。目录/文件检查不是抗同用户并发篡改的 OS 沙箱。adapter 本身绝不在严格 profile 启动普通 runtime 或自动降级；发布前仍需验证所有 UI/普通 runtime 入口无法误路由此 profile。

## 本轮验收

使用独立小型 Rust harness，从正式源码逐字复用 `rpc::read_record`、`FrameDecoder` 与本 adapter 文件（不构建 GPUI），未运行正式 OMP、真实 vault 或任何外部模型。实际 Unix 合成 Python 子进程仅实现上述未来 status/ready contract，不能当作加密/vault 或真实 runtime 证明。

- 常规单测 2/2：production pin 缺失在任何路径创建前阻断；status schema/profile/vault/mode/多余字段或不完整行拒绝。
- 实际合成进程 2/2（1.27s）：确认后 fresh bootstrap、专用锁、无 secret argv/env；重复 preflight 在 vault-loss 时零发送，真实 stdin synthetic import，检查模拟 profile 无原 synthetic key 写入；新 session 精确 args/ready/state，真实 read/write 一次审批、明确 deny 不写文件、批准写入本地合成文件、idle EOF 正常退出；普通 ready/错误 profile、不相关审批或 broad option 拒绝；禁止 startup queue、slash/@、重放；修改二进制摘要、dotenv overlay、symlink 外部普通 profile 拒绝。
- Windows x86_64 GNU 目标 `cargo check --all-targets` 通过实际 Win32 path/file/Job Object 代码及测试源码。没有真实签名 PE + 未来 capability protocol + 正常 Windows vault 的生产适配器实测。
- `cargo fmt --check`、`git diff --check` 和 `cargo metadata --locked --offline --no-deps` 通过。

独立源码分支触发 Linux/Windows Studio 测试工作流，仅测试，不打包发布，不批准 production gate。实际 CI 结论以对应运行记录为准。

## Phase11 explicit model endpoint adaptation（仍禁用）

Phase11 实验 runtime 不再允许默默选择内置 provider 默认端点：只接受明确 models 配置中的指定 provider/model、`api: openai-completions`、HTTPS 或明确本机 loopback HTTP；选定 origin 与 `/models` / `/chat/completions` 的 fetch 路由受限。宿主相应改为先审核明确 canonical base URL、provider、model 及 context/max token 限值，再建立新专用 profile（manifest schema 2，不迁移旧实验记录）。

- 拒绝 URL userinfo/query/fragment、非 loopback HTTP、替代 loopback IP 拼写、转义/路径绕行和重复斜杠。明确显示规范化 URL；不会默默选取普通 OMP 默认模型/端点，也不声称 DNS、同 OS 用户进程或系统网络级硬隔离。
- bootstrap 成功之后、无秘密 status 之前，只生成属于此 managed profile 的确定性 `models.yml` / `config.yml`（OpenAI-completions，一个 provider/model、明确 base URL 和 token 限值，无 key/header/broker/OAuth）。记录精确 SHA-256，任何额外/篡改的模型或配置覆盖均拒绝；reopen 必须传入明确已审核同一 project/provider/model/endpoint/limits 并匹配 manifest 与文件摘要。无 route 修改、silent fallback、普通 profile 迁移入口。不为未知模型捏造定价，严格费用/UI 整合仍未启用。
- `get_state` 还必须报告同一 normalized base URL 和 `model.api=openai-completions`。实际 hosted bundled E2E 使用该相同 host route writer，仅闭环 refusal proxy 仍是 `cfg(all(test,windows))` 专用测试辅助；不再使用独立模型配置绕过例外。
- Windows GNU all-targets check、Linux 纯单测 3/3、真实 synthetic subprocess 2/2（含 route/hash 不匹配及 wrong API/endpoint 拒绝）、fmt/diff 通过。Phase11 完整 Windows/Linux bundled positive 尚待最终成功；正式 signed/reviewed artifact pin 继续 None。任何 unsigned 实验 artifact 仅在实际正向验收成功后可作为严格固定测试输入，而非发布签名/正式包。
