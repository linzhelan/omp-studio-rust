# 独立严格配置 → 严格会话组合原型

组合分支采用已实际 Linux GPUI 验收的独立严格设置模块、独立严格会话 e9fd604b（包括 native 精确 prompt 确认、防重复审批、空闲/停止/取消状态、紧凑布局）和已发布 Windows Phase11 严格 adapter 固定安装流程。生产三个独立启用门槛仍全部关闭；此分支不自动发布、不修改普通 Studio Store、Runtime、Agent、模型默认或已有账号。

- 完成独立严格 API Key 录入后，可明确选择打开独立严格对话，仍须在该窗口进一步确认会话启动；如既有专用配置已审核精确 ID/route/vault，则可以选择不修改密钥而打开独立会话。未录入凭据的新空配置不会自动启动对话。
- 打开前撤销未使用的独立 ImportReview permit 以释放原 lease，向独立窗口仅交接非秘密专用路径、项目、配置 ID 与实际审核 Selection。由其后台 worker 重新 `Manager::open_existing` / `start_new_session`，绝不交接 API Key 或普通 OMP Agent。启动、文件读写逐次审批与停止仍按照真实严格协议，不支持未验证的 readonly 模式、不加载 shell/MCP/扩展/OAuth。
- 额外的 test-only hosted Windows 固定模式 `session-ui` 仅接受同一个经审核实验发布 PE 与 disposable synthetic vault，实际 install/GUI 密钥录入后由原生窗口显式进入独立严格会话；独立会话 verifier 驱动实际 HWND native 控件与 GPUI Enter 输入，检查明确文本、读文件、拒绝写、批准写、合成 vault 丢失后的拒绝、源文件不变与无明文持久化。不允许外部任意测试名或生产 pin 覆盖。另一个原有 import-only fixture 仍不运行模型。
- 现阶段源文件格式检查完成，独立模块各自已有真实/合成验收；组合的完整编译及实际 hosted Windows session 流程尚未运行，不声称通过，也不作为生产启用或新用户 vault 初始化证明。Phase12 专用新 vault 及 ACL 确切证据/新 pin 需要独立审核并适配该组合。
