# Studio Rust Runtime 扩展（独立可选开发版）

本目录只维护官方 OMP v19.9.2 的小型、可审查接缝补丁，不引入 Electron、
原版 Host、Shell 自动化或额外工具执行接口。现有官方 Runtime 安装器和严格模式完全不变。
标准 Runtime 缺少扩展字段时，Studio 保持原有只读能力界面，不伪造连接状态。

固定源码：`can1357/oh-my-pi` 的 `7b1cdd452dae9650787ed1a42058ea1ee646d643`
（MIT），Bun 1.5.0；`patches/0001-studio-mcp-status.patch` 包含实际 Runtime RPC 接缝、
安全投影、测试、原生 wire 定义与由上游生成器生成的 SDK 文件。使用 OMP 原生
`MCPManager.listServers()` 和 `getServerRuntime()`，不额外连接服务，不发提示词、不调用 MCP 工具。
`studioMcp` 为 get_state 响应中的可选 schema 1；未观察到 manager、未知 schema 或无效内容均不代表在线。
连接状态由管理器当次读取，Host 的 PID、状态及共享连接数是最后一次报告，不是重新探测。
没有原始日志、错误文案、URL、命令、凭据、工具内容或提示词返回；最多显示 200 行。

## 单连接断开（明确审核）

设置中的「当前会话 MCP 能力」仅在真实、空闲的非共享管理器观察到已配置、已连接的 stdio 服务且上游仅报告一个连接时提供审核按钮。先取得原生一次性审核，再由用户明确确认。审核绑定当前原生会话、实际连接、配置对象及原生 PID 上报，30 秒内失效；Studio 本地进一步缩短有效期。失配、忙碌、共享、过期或重复请求均拒绝。取消不发送断开动作。只调用已核验的原生单连接断开，不以 PID 强制结束进程，不修改持久配置、不连接/启动/重启服务、不运行工具、无自动重试。未获明确结果须人工刷新，配置仍可能在重开会话时重新生效。官方 Runtime 无此扩展时维持只读与原有整会话正常重开功能。

## 单独构建（推荐）

在有 Git、Bun 1.5.0、Python 3 的 Windows/Linux x64 开发机中，使用新目录运行：

```sh
python scripts/build-studio-runtime-extension.py --workspace <new-disposable-directory>
```

脚本核对固定源码、补丁、官方原生依赖包 SHA512、官方 Bun 版本与 wire schema，
编译独立的 `omp-studio-runtime-19.9.2-studio.2-<platform>` 可执行文件，
输出独立的 SHA256 manifest 与许可证。不会安装、替换或发布。实际 Linux 已通过从独立
checkout 生成、类型核对、Schema 生成测试和编译，产物再通过本地合成 MCP 真实读取。
二次构建的字节摘要可能不同，需校验该次实际产物摘要。

## 源码和本地验收

1. 在独立临时目录克隆精确上游提交（不得在用户正常 OMP 配置/安装内操作）。
2. 用 `git apply --check <patch>` 验证后应用补丁；使用官方 Bun 1.5.0 和固定 lockfile，
   `bun install --frozen-lockfile --ignore-scripts`。
3. 执行 `bun --cwd=packages/collab-web run gen:export-viewer`；
   `bun run gen:rpc` 后确认生成文件与补丁一致。
4. `bun --cwd=packages/coding-agent run check:types`，及
   `bun test packages/coding-agent/test/studio-mcp-status.test.ts packages/coding-agent/test/studio-mcp-disconnect.test.ts packages/coding-agent/test/studio-mcp-maintenance.test.ts packages/coding-agent/test/rpc-wire/generated.test.ts`。
5. 原生 addon 采用官方 npm 发布的精确 19.9.2 对应平台版本，校验已记录的 SHA512，
   仅提取指定的 `pi_natives.<platform>-x64.node` 放入上游 `packages/natives/native/`。
   执行官方 `bun --cwd=packages/coding-agent run build`，产生单独的可审查开发版。
6. 用 `scripts/studio-mcp-status-smoke.py --runtime <开发版> --sha256 <SHA256>` 实测独立合成 MCP，
   不运行用户配置或真实模型。加 `--exercise-disconnect` 验证独立合成连接审核、断开和拒绝重放；用官方运行时加 `--stock` 验证兼容降级。

固定 native npm 完整 tarball SHA512（Base64 SRI，不是解压的 .node 文件哈希）：

- Linux x64 `@oh-my-pi/pi-natives-linux-x64@19.9.2`：`sha512-RyAW0cOBVI+Z9gGrx7/1arGTKGq48P0d/r0RT3xnXeU6a/UwaDtW9rDeIdH/4JA58xAz+ZhHl8zVKt2wW7Fzmw==`
- Windows x64 `@oh-my-pi/pi-natives-win32-x64@19.9.2`：`sha512-c+6r0BWhlQzrrpbYLWVVprZahMP6B2sYlqjylE0BCCgRRYeCsuEPTDl/GqbJlOBjJ6sJbCKm1g+B706i7MVAXg==`

此扩展开发版不是上游官方签名发行版；普通会话由用户明确选择独立 Runtime 路径才使用，
不得放入官方托管槽、替换默认 bundled OMP、启用严格模式或冒充官方签名。
单服务器变更需独立、明确审核的运行时能力支持，不能根据 PID 操作进程或以模型提示/工具执行模拟。

## 已配置单服务原生连接 / 重启（studio.2）

只对原生管理器仍掌握且无认证、无 OAuth、无环境覆盖的普通 stdio 配置提供二次确认连接/重启；不接受外部传入的命令、参数、环境或配置。连接要求已有原生配置但无连接和 Host 报告；重启要求空闲独立管理器、已就绪单链接和上次真实运行状态。审核绑定当前会话、名称、动作、原配置/连接对象与原生 PID 报告，30 秒有效，拒绝共享/挂载/忙碌、过期、重放、配置或动作改变。确认后仅调用原生管理器已有配置的连接/重启，不回放提示、发起工具调用、修改配置或自动重试。共享、HTTP/SSE、认证或含环境覆盖的配置、明确断开后原生管理器已忘记的配置不支持这个快捷入口；仍可由用户按原有原生流程处理。连接/重启会按既有配置启动所选服务，因此仅由用户主动明确确认。状态显示的是原生连接就绪确认，不以 PID 推断其他进程。实际 Linux 合成 fixture 已验证已连接服务重启、原生已知未连接服务连接、拒绝不匹配和重放以及原有断开。未使用真实服务/凭据。
