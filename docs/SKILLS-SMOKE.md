# 原生 Skills 端到端验收（OMP 19.9.2）

## 环境

实际运行 Studio 0.1.2 native Linux release（源码 b5d3f0dc8c6de0a37928f4d440a08ce80585116e），Xvfb 1440×900、X11 软件 Vulkan，使用 13 分类设置页和真实鼠标、键盘输入。使用官方 OMP 19.9.2、隔离 HOME/XDG/PI_CODING_AGENT_DIR/OMP_STUDIO_HOME、合成项目及合成 Skills。截图中路径均为本次临时测试目录，没有用户真实路径、凭据或历史。模型服务只绑定 127.0.0.1，其他 HTTP(S) 代理指向失败端口。没有生产模型调用、外部技能下载或脚本执行。

## 原版实际 GUI 和文件验证

| 场景 | 结果 | 截图 |
|---|---|---|
| 全局本地安装 | 默认关闭，安装 SKILL.md 和源文件逐字节 cmp 一致 | [全局安装](skills-smoke/global-installed.png) |
| 查看、编辑、保存 | 实际查看并把 SKILL.md 正文标记 V1 改为 V2，保存后关闭目录文件逐字节 cmp 一致 | [编辑](skills-smoke/global-edited.png) |
| 全局审核后启用 | 文件移动到全局 skills/studio-fixture-global；关闭目录原路径消失，V2 内容完整 | [全局开启](skills-smoke/global-enabled.png) |
| 当前项目安装、启用 | 文件先放到项目 .omp/.studio-disabled-skills，再移动到 .omp/skills；与源文件逐字节一致 | [项目开启](skills-smoke/project-enabled.png) |
| 全局再次关闭 | 全局文件移回 .studio-disabled-skills 并保留 V2，项目技能仍开启 | [关闭](skills-smoke/global-disabled.png) |

### 官方 OMP 真实发现与明确调用

在 GUI 操作后的同一隔离 profile 上，新建独立的原生 RPC 会话，通过官方 get_available_commands 查询实际命令，再发送 /skill:name 参数：

| GUI 目录状态 | 实际原生技能命令 | 结果 |
|---|---|---|
| 全局开，项目关 | skill:studio-fixture-global | 全局 V2 正文抵达 loopback 模型，PASS |
| 全局开，项目开 | skill:studio-fixture-global、skill:studio-fixture-project | 两个技能各独立会话调用，PASS |
| 全局关，项目开 | skill:studio-fixture-project | 项目 V1 正文抵达，PASS |

不是模拟的技能命令：localhost 模型服务断言 native OMP 的 **user 消息**中实际注入了 SKILL.md 的正文标记及禁止工具/脚本的行；原始提交的命令文本本身不含此正文标记。全部四次真实调用无工具请求或审批。

进一步实际操作 Studio 聊天：新建对话 → 只在合成项目显式开启工具模式（保持每次询问）→ 输入 /skill:studio-fixture-project STUDIO_NATIVE_PROBE_PROJECT → 点击发送。Studio 显示原生 OMP 模型回复 NATIVE_SKILL_PROJECT_OK、15 Tokens，任务结束；模型服务记录 MODEL_RECEIVED_NATIVE_SKILL_PROJECT，只有上述正文断言通过才返回此标记。

![真实 Studio 调用项目 skill](skills-smoke/gui-native-skill.png)

## 发现并修复

- 实际复现：全局打开详情后切换「当前项目」，项目列表已空，页面底部却仍可编辑全局 SKILL.md。[项目列表空](skills-smoke/scope-before-list.png) · [旧全局预览](skills-smoke/scope-before-stale.png)。修复在作用域切换时清理详情、确认和暂存状态，异步结果核对项目、Runtime、范围和上下文代号；未保存编辑不能被切范围或打开另一详情悄悄覆盖；明确显示安装目标与详情所属范围。
- 官方 native scanner 使用 YAML frontmatter 的 name（缺省才使用目录名），要求 description，enabled:false 会跳过技能。旧 GUI 只用目录名作为显示名，逐行匹配 description，本地安装不验证格式。修复区分文件夹身份和真实原生名称，支持 YAML 折叠描述，校验本地安装、保存和启用时的元数据；无效旧文件仍允许管理，禁止误启用，并对 enabled:false 明确提示。全新的原生测试用不同的项目目录名与 frontmatter 名，验证实际命令使用后者。
- GitHub 下载仍限公开 HTTPS 同来源，不提供本地 Git URL 的网络更新路径。离线 Rust 回归实际创建两个本机 Git commits、检查祖先关系与 tree、checkout、暂存、指纹、备份、应用更新并恢复旧版；验证无效祖先拒绝、新版保持关闭、恢复仍关闭且新版也被备份。此处没有伪造为真实 GitHub 下载或真实 Windows GUI 操作。

## 修复版 GUI 复验及 Rust 测试

实际编译并运行本修复的 debug GUI（相同 Xvfb、相同合成 profile）：打开全局预览显示「范围：全局」；输入一个未保存字符后尝试切换项目，明确提示未保存并阻止切换，磁盘 SKILL.md 仍逐字节与 V2 一致；选择明确的放弃修改并关闭按钮后磁盘仍与 V2 一致。再次打开干净的全局预览，直接切换项目后，项目列表只有项目技能，安装目标为「当前项目」，滚动到底没有残留全局详情。

[未保存阻止切换](skills-smoke/scope-fixed-dirty.png) · [显式放弃修改](skills-smoke/scope-fixed-discard.png) · [修复后项目页底部](skills-smoke/scope-fixed-bottom.png)

完整 cargo check、cargo build 与 rustfmt/diff-check 通过；cargo test --locked --offline skill **7/7 PASS**，含真实本地 Git commit ancestry/stage/update/restore 和原生技能 metadata 校验。新脚本默认全新 fixture 的官方 OMP 19.9.2 三阶段实测也全部 PASS（包含目录别名及实际正文注入）。

## 复现

使用本机已核验的官方 OMP 19.9.2。新脚本默认自动新建并清理合成 profile 与项目：两者关闭 → 两者启用（项目使用不同目录别名）→ 仅项目启用。测试服务不发 tool call，不读取真实用户 profile。

```sh
python3 scripts/skills-smoke.py /absolute/path/to/verified/omp
cargo test --locked --offline skill
```

GUI 联调只能使用显式标记的合成 fixture。先用 scripts/gui-fixture.py 新建 <fixture>/ui，创建 <fixture>/agent、<fixture>/global-source/SKILL.md、<fixture>/project-source/SKILL.md，name 分别为 studio-fixture-global、studio-fixture-project；合法非空 description，正文分别包含 STUDIO_SKILL_GLOBAL_V2、STUDIO_SKILL_PROJECT_V1 以及 Never invoke tools or run commands.。在对应范围通过 GUI 安装并审查启用。可执行：

```sh
python3 scripts/skills-smoke.py /absolute/path/to/verified/omp --init-gui-fixture /tmp/my-disposable-skills
python3 scripts/skills-smoke.py /absolute/path/to/verified/omp --fixture /tmp/my-disposable-skills --expect both
python3 scripts/skills-smoke.py /absolute/path/to/verified/omp --serve-gui /tmp/my-disposable-skills
```

最后命令提供 localhost 测试模型。Studio 使用同一隔离 HOME/XDG/OMP_STUDIO_HOME、PI_CODING_AGENT_DIR=<fixture>/agent、官方 OMP runtime 和 studio/test 模型，仅在合成项目开启工具模式（每次询问）后发送上述实际 skill 命令。不要在真实用户 profile 添加合成标记或将该静态模型当作生产模型。

## 限制

本验收为 Linux 实际桌面、真实原生 OMP 和实际本地文件/Git。未测试真实公开 GitHub 下载、任意第三方技能、生产模型质量或 Windows 桌面。原始 0.1.2 GUI 安装/编辑/启用/停用、原生聊天调用和本修复版 GUI 范围保护均已实测。所有操作均在新建可丢弃 fixture 内，没有网络技能下载或执行技能中任何命令。
