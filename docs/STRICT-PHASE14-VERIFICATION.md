# 独立严格凭据 / 原生 Runtime 最终候选验收

此页记录实际独立候选，不代表主程序已开放真实密钥。普通 OMP 保持原样，独立安全模式不宣称操作系统沙箱、不启用 Shell/MCP/扩展、不自动迁移既有凭据，也未测试真实商业模型或用户设备。

## 已验证的原生二进制

- 独立实验性非 latest [Phase14 release](https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase14)，按实际源 `11a7a7ea65c56281d63f6ec72007992420fcb251`、树 `74ca46f0848ee40924eb4ddb9767467d43abebd9`、源码 patch SHA256、原始 CI 工件精确映射，不重新构建或替换。原生 [Windows/Linux 五项打包验收](https://github.com/linzhelan/omp-studio-rust/actions/runs/53236226078) 实际通过；[完整原生证据](https://github.com/linzhelan/omp-studio-rust/blob/0874e321c4edbcee2282a20418d0ffbf0d90593f/docs/EXPERIMENTAL-STRICT-LITERAL-RPC-V2-BUNDLED-EVIDENCE.md)。
- 独立 [Windows 实际宿主基线](https://github.com/linzhelan/omp-studio-rust/actions/runs/53236828001/job/164862670371)（170.33s）、[Windows 优化宿主](https://github.com/linzhelan/omp-studio-rust/actions/runs/53237516612/job/164864890138)（48.74s）均以同一确切未发布时的原始 PE 完成真实专用系统密钥库创建、加密录入、流式输出、单次读写审批和拒绝、空输出一次实际 POST 后明确结束、凭据失效拒绝。两次测试运行器不同，不能作为对比生产启动性能。优化版本真实测试的独立步骤为校验安装 29.237s、首次 bootstrap/status 8.353s、录入 0.416s、native ready/profile/session/tools 10.485s；保留首轮完整 SHA 和受保护文件与目录身份核验。
- [精确二进制兼容端点测试](https://github.com/linzhelan/omp-studio-rust/actions/runs/53236756429)双平台合计 48 次实际本地合成 POST，通过三个 Chat Completions 兼容路由、流式、逐次审批、拒绝、历史重开、无其它目录/代理尝试。没有调用真实 DeepSeek/OpenRouter/Gemini 或收集真实密钥；不是原生 Anthropic/Gemini 协议的验收。
- [独立发行 CI 53238037040](https://github.com/linzhelan/omp-studio-rust/actions/runs/53238037040) verify 164866549364 与 publish 164866829744 成功，源、原始工件 ZIP 与成员、二进制完整 SHA/尺寸、独立宿主及兼容端点证据、源码补丁及许可证核验通过，先创建草稿核验远端摘要再标记非最新预发行。未签名，不声称第三方签名。第十一阶段的历史实验发行附加了 [警告](https://github.com/linzhelan/omp-studio-rust/actions/runs/53236202921)，原有文件、校验值、记录保留。

### 发布后独立完整流式下载验证

| 文件 | 字节数 | SHA256 |
| --- | ---: | --- |
| omp-windows-x64.exe | 394700800 | 8c37b4c3886e4028fd36d5273634584b4e98912448009428db0702554ea8174f |
| omp-linux-x64 | 394242576 | 83c71740c6ae84a611267a08f54abfa5948abd7333dbd3544977f63bdb3a706d |
| windows-bundle-evidence.json | 903 | 7b2fc814f12f8bec7fa369e069de8ab0c8c8aed0f665ffaaa7187cf5ee536969 |
| linux-bundle-evidence.json | 862 | 390792604c83943ffaac33990ea1146802fe110508395d8d6d52a24f8dfbf865 |
| promotion-evidence.json | 2239 | 6a9af33c3d1b5913aba88a83a903e506500a0b74d1438eeee025ed52ff9cfac8 |
| strict-literal-rpc-v2.patch | 208886 | 12c5043d1702313c0e874cc4d0657fb156f0d5ee30e9e675c17a7a3c71295370 |
| strict-runtime-source-recipe-and-notices.tar.gz | 152540 | a93c89b97fbceceea29d32a40c1f997b41032b1a64c60c98857758dc60983f41 |
| SHA256SUMS | 652 | 0cc0d200be9da68604539e25fe43580e64ec483b637651afd175ea45e9a8af17 |

八份文件均实际完整读取，独立 SHA-256 与清单/精确测试工件一致。两个原生 manifest 中的确切源、patch、23 markers 及二进制摘要同时核验；promotion manifest 记录确切 native / host / vendor CI。

## 主工作台合并预验（未启用安全入口）

主仓库 0.1.8 当前源码与经过真实测试的独立 GUI/优化 host 合并（来源 `9f96721b50eee824da0e31ba29a40e427675ab68`，合并本地源码树 `d4215ed79e095c2f66121ab7dd59e59402757b92`，移除分支专用 CI 和多余尾部空行）。Linux 本地 formatter、all-target check、Clippy、test 全部通过：**217 passed / 0 failed / 24 ignored**。另外明确执行 6 个隔离 synthetic Rust subprocess tests，6/6，及真实 Xvfb 原生 GPUI 会话验收 1/1（14.86s）：启动确认、组合输入、审批关联、拒绝写入、精确确认写入、旧审批拒绝、正常关闭、未确认草稿保留以及审批期间停止。此 native GUI 使用隔离合成子进程，不代表完整真实 Phase14 Windows GUI 验收。

后续门禁：独立正式发行字节的 Windows 真实安装/新用户专用 vault、实际 GUI 自愿下载/校验/确认安装/密钥遮蔽录入、真实原生对话/审批、拒绝回退及凭据失效；最终 Windows 平台门禁单独明确审核，包内普通 Runtime 与既有工作台不改变。
