# OMP 原生会话断线恢复与 journal 身份核验

## 缺口与真实复现

老版本普通对话仅用 UUID 判断 OMP 恢复成功，`native_session_file` 主要由原生分支流程持久化。UUID 一致并不足以证明继续旧聊天的模型上下文。

用已校验的官方 OMP v19.9.2 Linux 二进制（394013200 字节，SHA-256 `736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f`），独立 HOME、OMP profile 和项目，以本地确定性 HTTP 模型、无真实凭据、全部外部代理指向关闭的 loopback 端口进行真实协议复现：

1. 新 UUID 的 `get_state` 返回绝对 .jsonl 会话路径，但文件尚不存在；这是实际 lazy journal，不应当在新会话建立前强行要求文件已存在。
2. 明确发送第一条合成用户消息；`prompt_result` 前实际创建 journal。文件含 title slot、session header（UUID/cwd）和两条原生 message，`get_state.messageCount=2`。
3. 在任务完成后对真实 OMP 进程执行 SIGKILL，实际退出码 -9；用同一 UUID 重新连接返回相同原生路径。
4. 仅在一次性测试目录中重命名旧 journal，再用同一 UUID 连接：OMP 仍报告相同 UUID，建立新的不同预期 .jsonl 路径，`messageCount=0`。旧 Studio 可能会在本地已有历史时把此错误地显示成恢复成功。

## 修复范围

- 分开保存「OMP 宣告但尚未真正创建的 journal 路径」与「已经核验真实普通文件、UUID、项目路径和分支来源的 canonical journal 路径」。不扫描猜测其他会话文件，不创建/改写原生 journal。
- 新连接可接受 lazy file；旧对话存在用户、模型、未完成回复或工具记录时，必须在启动握手中核验真实原生 journal 后才能将用户已排队命令写入 RPC。迁移旧版未绑定记录时同样验证原文件，不能仅凭相同 ID 把空上下文报告为恢复成功。
- 首次任务结束或已有 journal 的初始/空闲状态时验证 bounded header；现代 RPC 明确报告 `agentInvoked=true` 的成功任务却没有保存 journal，不把这次结果当作可恢复的成功结算。断线时可尝试核验本连接已经报告的文件，保存实际存在的有效绑定；不把未核验路径存成已恢复凭据。
- 对已绑定普通/分支会话，原始文件缺失、错误 UUID/cwd、路径变化时 fail closed。当前连接中原文件不可访问时拒绝添加新 prompt，仍允许停止/取消动作。
- 断线时立即关闭写队列，清除交互，不自动回复审批，不重放任务。明确区分一直留在启动队列、确定未写入 RPC 的任务与已送出但最终结果未知的任务。历史文字/附件展示不被删除，可人工检查和复制。
- 如原生文件丢失，原本的模型上下文无法从本地 Studio 展示记录冒充恢复。请恢复原 OMP profile/journal，或显式新建对话，手动复制所需文字并审阅项目状态。此变更不是备份系统，也不验证整个 journal 之后的所有字节、外部存储完整性或已发生的工具副作用。

## 验证入口

- 真实官方原生协议缺口复现见上。集成测试在 `src/rpc/recovery.rs`：包含本地合成进程崩溃（含未回答审批）、缓存/迁移、错误 header、断开/重连、启动队列阻断和虚假成功，以及官方原生 OMP 的实际 journal、进程终止、重启和两条明确用户任务的闭环验收。
- `scripts/rpc-recovery-smoke.py` 在一次性独立 profile 中执行 Rust 实际 Agent 测试；需提供官方二进制真实校验值和 `cargo test --no-run` 生成的 Studio 测试二进制。它验证 exactly 2 本地模型请求；任何自动重放或未通过恢复验证的发送会增加计数并失败。
- 独立 `phase8-runtime-recovery` 分支 workflow 仅在该分支测试，不发布安装包。执行结果需以工作流实际状态为准；不以原始协议探查代替修复后完整测试。

```sh
cargo test --locked --no-run
# Unix Python3 synthetic child test:
cargo test --locked rpc::recovery::synthetic_crash_reconnect_never_replays_and_fences_missing_journal -- --ignored --exact
# Verified official Linux x64 v19.9.2, explicitly supplied test binary:
python3 scripts/rpc-recovery-smoke.py /path/to/omp-linux-x64 \
  --sha256 736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f \
  --studio-test-binary /path/to/compiled/omp_studio_test
```

### 实际修复后验收（独立分支）

- 完整 GPUI Studio Linux 测试目标基于源码提交 `b0de6c5c541db5c122f93b550bb4651f1b6dddcc` 实际编译和链接；[GitHub Actions run 53224650062 / job 164823237603](https://github.com/linzhelan/omp-studio-rust/actions/runs/53224650062/job/164823237603) 成功。常规套件 **168 passed / 0 failed / 11 ignored**；独立真实 synthetic subprocess recovery **1 passed** (0.52s)；官方固定 OMP v19.9.2 本地回环恢复 **1 passed** (1.84s)。固定资产大小和 SHA-256 检验成功；真实测试明确打印 exactly 2 explicit loopback model requests，未发生自动重发、误发到空历史或审批自动答复。
- 本地恢复执行器后，用已格式化的同一 Rust RPC 代码、实际 Session 数据类型及独立文本-only media stand-in 编译小型回归 harness，避免重复重建 GPUI。实际合成崩溃恢复 **1/1** (0.61s)，真实官方 OMP 恢复 **1/1** (4.26s)，不涉及媒体的默认 RPC 回归 **19 passed / 0 failed**（8 个需夹具的测试 ignored、1 个媒体测试排除）；真实完整/历史节点/修改分支三项原生回归 **3 passed / 0 failed** (10.64s)。原生分支源文件、正确上下文和用量保护仍通过。完整 Studio 的媒体等普通测试由上述真实 hosted 完整套件覆盖。
- `cargo fmt --check` 与 `git diff --check` 本地通过。随后格式化调整不改变上述 Rust 语义。未进行 Windows 真实崩溃 GUI 点击测试，亦不声称跨 OMP 版本、损坏 journal、并发外部文件篡改或突然断电情况下所有已发生副作用可恢复。
