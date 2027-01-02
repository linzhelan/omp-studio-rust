# 0.1.12 最终验收与发行（2027-01-02）

正式 Windows 预览：[下载页面](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-bea1974b)。对应源码提交 `bea1974b34e916a3fc2a55eb8dfb7a63f235b131`；此记录是在该版本已通过门禁并发出后补录的文档，不改变安装包或应用源码。

## 最终验收

- 本地恢复后的完整生产源码格式、全目标编译、Clippy、常规测试、发行构建五项均通过，264 项常规测试通过、0 失败、31 忽略；最终独立窗口验收测试的修订也实际重新通过格式、全目标及常规测试。Clippy 有既有风格警告，退出成功，不称零警告。
- [最终 Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53299106277)：五项门禁、264 项常规测试、真实主窗口和独立窗口审批 1/1（9.65 秒）、隔离网络中固定官方 OMP 19.9.2 的 14/14 真实协议 fixture 全部通过。实际输入、编辑、多选、表单、自定义答案、请求 ID 重用拒绝过期回复以及秘密输入拒绝与取消；主/独立窗口独立草稿、精确到达身份和实际本地 stdio 应答均通过。早期 Xvfb 启动超时及未激活窗口的测试失败已修复，没有跳过原有测试。
- [最终 Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53299106397)：五项门禁、250 项常规测试通过、0 失败、30 忽略；真实原生快捷键/分栏/终端焦点及布局、Shell 通知接收/删除、固定 Runtime 安装、插件范围、严格 v3 合成模型/vault 精确编辑与只读审查、打包程序 v2/v3 可选入口、正常退出、真实 MSI 安装卸载及 0.1.11→0.1.12 升级替换并保留本地合成配置均通过。未自动下载、未创建任何专用或普通凭据、零代理尝试；项目与固定 runtime 不变。没有使用真实商业模型账号。
- [实际 Windows 界面截图](https://github.com/linzhelan/omp-studio-rust/actions/runs/53299106397/artifacts/18466881017)、[严格入口截图](https://github.com/linzhelan/omp-studio-rust/actions/runs/53299106397/artifacts/18465299666)、[真实严格 v3 回归](https://github.com/linzhelan/omp-studio-rust/actions/runs/53299106397/artifacts/18467090247)、[候选性能数据](https://github.com/linzhelan/omp-studio-rust/actions/runs/53299106397/artifacts/18465809375)。Actions 工件可能需登录且按 GitHub 保留期到期。实际候选空配置、无模型负载的 96 DPI Windows Server 2025 跑分：首次窗口可见 110.7 ms（不是首帧），进程工作集约 52.2 MiB；前景/非焦点 15 秒采样 CPU 均约单逻辑核心 0.206%，正常 WM_CLOSE 退出 25.6 ms。仅一个 hosted 设备，不代表所有机器或负载。
- [最终发行作业](https://github.com/linzhelan/omp-studio-rust/actions/runs/53301513111) 在上述精确主分支两个成功的 push run 后执行，一次性发布分支没有更改主分支应用源码。重新验证主分支 SHA、两次成功 run、已测工件 ID 18467475178、完整 ZIP 摘要和 MSI/便携包摘要后，发布同一份已实际测试的工件，未另行构建未验证的安装包。正式发布后独立完整下载三个公开文件、比对大小及 SHA256SUMS，三者匹配，标签与验收提交完全相同。

## 下载与校验

| 文件 | 字节 | SHA256 |
| --- | ---: | --- |
| [MSI 安装包](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-bea1974b/OMP-Studio-Windows-x64.msi) | 205885440 | `6b5b960ea78cca4c1f9b2c00acb930a21704557e01321aec5a3c15b6e0b49489` |
| [ZIP 便携版](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-bea1974b/OMP-Studio-Windows-x64.zip) | 209610324 | `534eb77ea347c4a82df3ac038a7e5c482b6208b69d905003745999acaffcc2cf` |
| [SHA256SUMS.txt](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-bea1974b/SHA256SUMS.txt) | 188 | `c8c63aec28c3f1ce1e135d79736f536957012062dc21ca6d9ac10db3ab730ded` |

退出旧版后可以直接运行 MSI 升级；从 0.1.11 实际验证会保留本地配置。便携版解压后运行 `omp-studio.exe`。这是 Windows 预览版。

## 明确边界

严格 v3 是 Windows x64 明确选择的有限安全模式，不是整个操作系统沙箱；只审查最后一次已真实核验的编辑旧/新内容，缺少原生认证逆操作，不允许宿主绕过严格授权写回或重放。普通模式仍具有已验证的安全快照恢复。后台系统通知默认关闭，实际 Windows Shell API 接受/清除通过，未确认用户系统真实横幅展示。已实现可信外部 IDE 与快照储存审核的安全边界和相关测试，Windows 实际外部 IDE GUI 调用仍需真实用户设备验证。多物理 DPI、真实用户中文 IME、macOS 完整运行和真实付费模型账户未在本次托管验收中实测；未支持的原生协议能力保持明确降级，不虚构完成。
