# 原生模型目录与手动模型配置

Studio 的离线模型页仅读取当前 OMP 的 `models.yml` / `models.yaml`，不启动 Runtime、不评估凭据命令、不触发自动查询。用户明确确认在线查询一次后调用官方 v19.9.2 `omp models --json --no-extensions`（非 `models refresh`，官方关闭 !command 凭据解析；可能从缓存获得目录或联系多个已配置与内置提供商）。CLI 的提供商/搜索参数仅过滤展示结果，不是按提供商限制网络调用，所以 Studio 不伪装逐提供商隔离刷新。

## 目录资料与连接测试

- 仅识别合法、精确的 `provider/id` 和官方聊天模型条目，跳过重复、有歧义、无效或与原生 selector 不符的记录；名称去掉控制字符。在线查询时以原生返回为准合并已有手动定义：未出现者保留，并明确标为「本地配置 · 本次 OMP 目录未列出」。收到 stderr 诊断只报告存在，不保留原始可能含私密数据的输出。成功退出/非空列表不等于所有提供商发现成功。
- 模型卡显示上下文/最大输出上限；零或缺失显示「未提供」。详情仅展示官方宣称的输入类型与推理档位；不是实际传输能力的测试（兼容层可过滤图片等输入）。价格区分 fixed/free/included/variable/unknown，固定价目展示官方报告的基础费率 USD/百万 Token（输入、输出、缓存），不是实际结算；未提供价格或全零却标为未知，不代表免费。离线配置不伪装已解析价格。
- 测试仍须用户明确确认，在独立无工具 OMP 请求中发送固定短消息，真实响应必须符合被选择的 provider/model，非空回复或恰好 OK 分开显示。新增确认时绑定配置目录、实际 Runtime 二进制路径及模型配置文件的内存指纹；发起前重新检查，测试期间模型配置文件改变则结果不被当作当前配置连接证明。没有读取凭据 DB，不显示 raw config/兼容参数/原始诊断。新默认仅用于新会话，不切换现有 Agent 模型，收藏精确绑定原生模型键。

## 管理本地定义

- 单独编辑已选手动模型，模型 ID 与服务商不可被当作重命名（新增模型请选择「编辑 / 添加模型」）；拒绝重复 ID、读取后已改变的模型配置。上下文或输出留空移除手动覆盖，由原生 OMP 决定，不猜测 128K/8K。输入图片开关仅编辑 image 标记，保留已有其它输入类型、未编辑字段与其它模型。
- 单独删除原生手动模型需要再次确认精确 ID/配置指纹；只删除目标 models 条目，保留 provider、认证、其它模型、发现配置或覆盖规则，发现机制仍可能列出相同 ID。保护当前默认模型、运行中的/身份尚未明确的 Agent 及未完成的定时发送，原有历史模型引用不改动。现有服务商仍有手动模型时可仅更新服务商参数，无需伪造新模型。
- 自定义服务商 ID 规则与内置冲突检查继续沿用原实现，不强制已有 ID 改名。

## 预置测试

新增单元测试：目录真实字段、未知不免费、矛盾 selector/重复/非聊天条目拒绝、配置/目录合并、逐模型读写和并发保护。新增可复现、默认忽略的 `settings::native::tests::official_omp_discovery_catalog_and_probe_loopback`，与 `scripts/model-catalog-smoke.py` 搭配使用经校验的官方 OMP 二进制：隔离 profile、确定性 localhost 模型列表和聊天端点、关闭外部代理，无真实商业请求和凭据。

## 已验证（恢复后的真实本地 OMP）

- 恢复 Rust 1.101.0 后，在独立小型 harness 编译实际 Studio `settings_native`、`settings_model_catalog`、`settings_probe` 及原有 Skills/local/auth 模块（不共享主集成 target）。目录真实字段、重复/矛盾 selector 拒绝、矛盾免费价降级、目录与本地配置合并、旧配置保留、精确单模型编辑及删除、旧模型指纹失效拒绝、保留其它输入类型（audio）、已有模型连接测试识别的相关单元测试共 7 项通过。
- 实际官方 v19.9.2 运行时 SHA-256 `736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f`。在凭据空白的隔离 HOME/profile、外部 HTTP 代理指向关闭的本地端口、确定性 localhost 模型端点中，离线 inventory 只有手动 `my-fixture/manual-only`。明确在线读取官方 `models --json --no-extensions` 发现 `my-fixture/discovered-only`；真实目录返回 contextWindow=8192、maxTokens=1234、未知价格，工作台解析保持真实字段。随后实际原生连接测试选择同一精确模型，独立无工具请求返回指定 OK。忽略测试 `official_omp_discovery_catalog_and_probe_loopback` 实际通过，3.66 秒，fixture 记录两个 /models GET、一次正确模型 POST、零未预期请求。官方还对几个已知 localhost 服务说明/健康检查路径进行探测，fixture 安全返回 404，无任何真实账号、API Key 或商业模型。
- Rustfmt 已应用，Python fixture 语法检查通过。当前完整 GPUI 集成编译、真实点击及 Windows 实机仍待主集成验证，不把本地适配器测试声称为整个桌面验收。
