# 0.1.2 第五轮：原生消息节点分支 GUI 实际验收

## 环境与范围

- 综合 Rust 源代码：`68ea57b00615a9450007995e8fe72f5623ac38ca`，远端对应集成基线 `0c840ecdfeda0a9cee70ac82a75a18331ae5d26a`（后续脚本提交不改变本次使用的 Rust 源码）。
- 实际运行 GPUI Linux debug 可执行文件，SHA-256：`d81057bc7ee893a2d7a24bf4aaf192a851d66402f92c617f1b16d500288eec4a`。
- 官方 OMP v19.9.2 Linux 可执行文件 SHA-256：`736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f`。
- 独立 Xvfb 1280×900（Mesa lavapipe 软件 Vulkan），专用 Studio 配置、专用 OMP profile、独立临时项目和仓库 `scripts/rpc-smoke.py` 的 localhost model fixture。外部 HTTP(S)/ALL_PROXY 均指向不可达 loopback 端口（localhost 除外）；没有使用真实账号、密钥、付费模型或生产会话。所有截图只含合成测试数据。
- 父会话种入 14 轮合成 OMP 消息，28 条 Studio 消息、210 Tokens，另留有两个不同的未发送本地草稿。原生父 UUID `d6d88ff2-e535-4c95-81df-88215136e735`，最早 assistant 的原生 entry ID `53019122`。

## 实际点击与文件核验

| 步骤 | 结果 | 截图 |
| --- | --- | --- |
| 左侧会话菜单 → 从原生消息节点分支 | 进入专用节点选择页面；未触发模型请求 | [菜单](screenshots/phase5-entry-fork/03-menu.png) |
| 连接 OMP → 读取最新节点 | 最新页 24 原生记录，22 可选 user/assistant 消息 | [最新分页](screenshots/phase5-entry-fork/06-latest-page.png) |
| 点击更早一页 | 11 原生记录，6 可选消息，显示真实 ID 和时间；选定最早 assistant `53019122` | [更早分页](screenshots/phase5-entry-fork/07-older-page.png) |
| 明确点击选定节点、确认创建节点分支 | 确认区与选中行显示准确 ID；原始父仍在，新增独立子 UUID `01a2d382-0ad8-76d1-9536-43c44068be17` | [确认](screenshots/phase5-entry-fork/08-confirm-node.png)、[创建成功](screenshots/phase5-entry-fork/09-fork-created.png) |
| 打开新子会话 | 仅新分支通知、空草稿、0 新 Tokens；原生继承基线 15 Tokens | [子会话初始](screenshots/phase5-entry-fork/10-child-before.png) |
| 在子会话 composer 实际发送 `PHASE5_CHECK_PREFIX` | 重新启动并绑定已验证的子原生文件，localhost fixture 明确要求请求中的早期上下文存在、后续原始提示不存在，实际回复 `Prefix preserved.`；子 Studio 新 Tokens=15 | [子重连与 prefix 验证](screenshots/phase5-entry-fork/12-child-prefix.png) |
| 子会话菜单 → 查看分支来源 → 上下文 → 连接 OMP | 父会话可独立重连，显示 OMP 已连接、28 条原始消息、210 Tokens、原草稿 `PARENT_DRAFT_KEEP` | [来源菜单](screenshots/phase5-entry-fork/13-child-source-menu.png)、[父重连](screenshots/phase5-entry-fork/16-parent-reconnected.png) |

文件级检查（仅合成测试数据）：

- 子原生 journal header 的 id 与 Studio 新 UUID 一致、parentSession 解析为准确父原生 JSONL 文件、forkTrigger=fork；首次创建后只有目标消息及其祖先的两条原生消息，选中真实 ID 与界面一致。
- 执行叉分前（已完成原会话连接和真实读取）保存父文件 SHA-256 `f25c01a231658a708bb8691d161f3bc2ecc2b418d2905c0ba1c1c6b6b100a4be`。点击确认后、子会话真实新请求完成后，父 journal SHA 都与该值完全一致；子 journal 为 4 条消息。
- 父 Studio 历史始终为 28 条、210 Tokens，原输入框和独立窗口草稿 `PARENT_DRAFT_KEEP` / `PARENT_POPOUT_KEEP` 均保持不变。随后**明确通过 GUI 重连父会话**，OMP 按自身规则追加 activation 元数据，既有 28 条原生消息的 ID、role、content 仍全部一致；profile 仍只有父子两份原生 JSONL，未误创建额外会话。

## 验收中发现并修复的显示问题

- 确认截图中的短文本摘要显示为省略号。取消不正确的 `.truncate()`，使用本来就有 140 字符上限的摘要，在固定可用宽度内换行并限制为 2 行。选取及验证流程不改动。
- 已支持完整原生和按节点分支，但旧上下文面板仍提示“不支持”。更新上下文/被阻止的原生斜杠命令说明，引导使用经过 UUID/文件/节点验证的会话菜单。**原生斜杠命令的原安全阻止逻辑完全不变**。
- 上述截图采自修补前的综合 debug，真实功能烟测通过；两处文本表现修补后需在最终版本重新构建/截图核验。
