# 专用严格 Runtime：审核固定资产下载与确认安装

这是独立的 `strict_download.rs` 数据下载模块，尚需接入严格 Runtime 安装设置页的显式操作。它不修改普通 OMP 下载/安装、密钥录入或严格 Runtime 生产运行门禁，也不将未审核实验构建加入固定 pin。

## 使用边界

1. 设置页显示 `strict::reviewed_runtime_release()` 给出的审核标签、资产名、大小、SHA-256、来源版本。用户明确点击下载后，后台 worker 调用 `strict_download::download(studio_home, release, cancel, progress)`。
2. 只接受当前编译时既有审核的 `RuntimeRelease`。调用前后、安装前均核对同一个审核指纹。URL 只能构造为本仓库的精确 GitHub release/download 对应资产，禁止任意 URL、路径成分、其他项目、降级 HTTP、跨目的地主机、URL 认证/端口绕行、环境代理、凭据或动态 latest。仅允许精确初始地址和 GitHub release CDN（`release-assets.githubusercontent.com`、`objects.githubusercontent.com`）的 HTTPS 重定向，最多五跳。
3. 64 KiB 有界流式读取并计算 SHA-256，最大资产 2 GiB。HTTP 响应大小、状态及续传起点必须匹配。200 的完整响应替代续传时，本次临时文件和 hash 从零重置；206 必须匹配确切 Content-Range 和剩余大小，拒绝重复或不符的声明。最多三次本次操作中的传输尝试，只重试网络错误、部分响应等可恢复情况，不因指纹/来源/协议不符盲目重试。
4. 使用现有 `zed-reqwest` blocking HTTPS 客户端（只在后台线程），连接 10 秒、阻塞 HTTP 操作 15 秒，另外显式单调时钟总限 30 分钟。取消在各次网络等待、流式读取/写入、重试、复核边界检查；若正在阻塞读取，可能需等该次操作超时。字节进度在完成续传前可能回到零；进度达到字节总量仍可能处于 SHA 复核，不能提前展示成功。
5. 每次新建 canonical Studio 目录下随机专用子目录，Windows 原子创建受保护 ACL（仅当前用户与 SYSTEM）、继承并复核临时文件 ACL；Windows 下载完成后保留只读且拒绝外部写/删除的文件 lease，目录 lease 阻止重命名。Unix 验证当前 UID、目录0700、文件0600、设备/inode/链接数。拒绝符号链接/重解析点和未知身份，不修改既有 ACL。下载文件使用非可执行后缀 `runtime.download`，不会在临时路径执行。
6. 完整字节数和 SHA-256 匹配后，在重新打开的只读 lease 下再次复核。成功返回不可克隆的 `VerifiedDownload`，不公开原始文件路径。设置页持有该对象并显示核验回执；普通下载**不会自动安装或执行 Runtime**。
7. 用户另外确认安装才把对象交给后台 worker：`VerifiedDownload::install_after_confirmation(self)`。再次验证当前审核 pin、源文件身份、大小和 hash，再由已有 `Manager::install_verified` 复制并复核受管理版本。无静默安装、自动运行、替换正在运行的普通 Runtime、回退其他 Runtime 或覆盖已存在不符文件。取消或拒绝安装只丢弃本次私有暂存。
8. 正常错误、取消、完成移交时，RAII 清理此次有明确目录/文件身份的暂存，不保留跨操作续传文件。为了不删除任意路径或未知文件，若权限、重解析点或身份已异常，拒绝破坏性清理；进程在后台操作完成前退出、异常终止或初始化后尚未记录身份，也可能留下非可执行后缀的私有暂存。绝不会递归清理用户目录，也不宣称可抵抗同用户/管理员控制的整个 OS。

## 真实测试

当前用于 data-only 验收的是**已有审核的 Phase11 实验发布**，没有改变 production launch/key gate：

- 标签 [experimental-omp-v19.9.2-strict-phase11](https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase11)
- 精确资产字节 394,653,184；SHA-256 `d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42`
- 初始 Windows hosted [CI #53235903917](https://github.com/linzhelan/omp-studio-rust/actions/runs/53235903917) 成功：Windows 格式、all-target check、5 项合成测试通过（包括真实 Windows 只读 lease 阻止另一写入或目录重命名），实际 HTTPS 完整下载和核验/独立确认的纯数据安装 1 项通过、34.35 秒。该耗时包含多次 SHA 复核及 Manager 复制安装，不等于所有用户网络速度。
- 最终源码 `025c7c8974f1e18a64f805685b9b7cc5fa5f016e` Linux 格式、all-target 检查通过，5 个合成测试通过、0 失败、2.24 秒，覆盖固定 pin 来源/重定向拒绝、精确续传和完整响应从零重启、错大小/错 SHA/网络/取消失败的私有暂存清理、未知文件不递归清理、同 inode 篡改复核拒绝和符号链接替换不误删。
- 最终进一步的 Windows 实际 active cancel/full download 见下节；测试不发模型请求，不读或写用户真实凭据，不执行下载的二进制。

```sh
cargo fmt --check
cargo check --all-targets --locked
cargo test --locked strict_download::tests -- --nocapture
```

实际 Windows 公开审核资产测试仅供 GitHub-hosted Windows x64 一次性 runner，要求 GITHUB_ACTIONS/RUNNER_ENVIRONMENT 指明 hosted，且 `OMP_STRICT_DOWNLOAD_TEST_ROOT` 位于 RUNNER_TEMP 下新建空目录，并由固定实际测试入口驱动。在人工确认之前只验证文件大小/SHA 和“尚未安装”；独立测试确认后才调用正常无执行 Manager 安装并核验清理。这不是将未审核候选 pin 或真实用户生产凭据投入测试。工作流 `.github/workflows/strict-verified-download.yml`。


### 最终 Windows 实际下载与取消复验

[Windows hosted CI #53236390450](https://github.com/linzhelan/omp-studio-rust/actions/runs/53236390450) 对最终源码完整成功：5 项合成测试通过、0 失败（2.26 秒），实际公开审核资产测试 1 项通过、0 失败（55.72 秒，包括主动取消、全量下载、双重确认和安装复制）。

- 首先使用实际受审 GitHub HTTPS 资产下载，于收到 **1,307,522 字节**时主动取消；确认专用私有暂存被清理、测试 Studio 根目录为空、未安装 Runtime。这次 runner 的取消信号到返回为 **3 ms**；不是对慢网络、阻塞读取或所有用户设备的保证。
- 然后新的显式下载操作从零下载准确的 **394,653,184 字节**，复核 SHA-256 `d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42`；确认 Manager 仍报告尚未安装。另一次测试显式确认后，已有 Manager 才完成纯数据安装并核验固定指纹，私有暂存删除。没有执行二进制、开启 production gate、发送模型请求或使用真实密钥。
- 现有普通 Runtime 安装和浏览器/manual 选择文件的方式仍可保留。后续经独立审核的发布 pin 可以由同一接口测试，其实际资产名称由 `RuntimeRelease` 决定（要求路径安全的 Windows .exe 名称），不需要在下载模块写入候选硬编码 pin。

```text
test result: ok. 5 passed; 0 failed; 1 ignored; 0 measured; 189 filtered out; finished in 2.26s
Actual HTTPS canceled after 1307522 bytes; owned stage cleaned, no install; cancel-to-return 3 ms
Verified exact reviewed Runtime bytes: 394653184, SHA-256 d607daef7e1ecc34322c1602f0f150585718a6b58873d2310a4f7e474957bf42; not installed or executed
Confirmed no-execution Manager install verified; private staging removed
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 194 filtered out; finished in 55.72s
```
