# 0.1.13 Windows 预览最终验收（2027-01-02）

发行源 SHA `0927200ec27731b3a21f64e625bc2b645547c9cb`，源码树 `8d2027310cbc1300dd9004d19392b461ddb5ebf5`；[发行](https://github.com/linzhelan/omp-studio-rust/releases/tag/windows-preview-0927200e) 标记准确指向该 SHA。Windows 和 Linux 的完整验收均成功，随后独立发行工作流仅发布通过测试的既有工件，无重新编译或主分支应用源码修改。

## 验收

| 验证 | 实际结果 |
| --- | --- |
| 本地 `cargo fmt --check` / `check --all-targets --locked` / `clippy --all-targets --locked` / `test --locked` / `build --release --locked` | 全部成功，274 通过、0 失败、31 忽略（专用原生测试由 CI 分别调用）；Clippy 存在既有警告 |
| [Windows CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53308427906) | 全部成功，260 通过、0 失败、31 忽略；托管 Windows 原生布局/快捷键、Shell API 接受与清除、可信外部编辑器隔离实测、官方固定运行时、插件、严格 v3 编辑与精确只读审查、真实 MSI 安装卸载与 0.1.12→0.1.13 升级通过 |
| [Linux CI](https://github.com/linzhelan/omp-studio-rust/actions/runs/53308427890) | 全部成功，274 通过、0 失败、31 忽略；实际 GPUI 复杂审批与独立窗口、官方 OMP 19.9.2 隔离回环 14/14 |
| [发行工作流](https://github.com/linzhelan/omp-studio-rust/actions/runs/53312123721) | 精确成功的两平台运行、工件身份与完整 SHA256、包清单、两安装文件完整摘要校验后发布预览 |
| 独立公开下载 | MSI、ZIP、SHA256SUMS 全部实际通过 HTTPS 完整下载并验证长度与下面的 SHA256，清单也独立核对 |

[Windows 原生编辑器证据](https://github.com/linzhelan/omp-studio-rust/actions/runs/53308427906/artifacts/18469644324)、[界面截图](https://github.com/linzhelan/omp-studio-rust/actions/runs/53308427906/artifacts/18469398965)、[严格编辑回归](https://github.com/linzhelan/omp-studio-rust/actions/runs/53308427906/artifacts/18470022291)、[性能数据](https://github.com/linzhelan/omp-studio-rust/actions/runs/53308427906/artifacts/18470506465) 为 GitHub Actions 工件，可能需登录。

## 下载与 SHA256

| 文件 | 字节 | SHA256 |
| --- | ---: | --- |
| [MSI（推荐）](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-0927200e/OMP-Studio-Windows-x64.msi) | 205910016 | `b81268445f376fec01d90cd87989bd6feff1af44f9d0ec723f8885661bde6e89` |
| [便携 ZIP](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-0927200e/OMP-Studio-Windows-x64.zip) | 209635220 | `35bef54833dcbd1d84e49b2d1924d287ecd8145a5633ba8c28118a3129ccb9e7` |
| [SHA256SUMS.txt](https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-0927200e/SHA256SUMS.txt) | 188 | `8b8b94af4e19169a1e71f8709a5eac4ad884d6a33b64e483641dd4f7eecb8f98` |

退出旧版后运行 MSI，隔离测试已验证升级保留原配置。性能数据为托管 Windows Server 2025、96 DPI、隔离空配置、无模型/项目负载、仅 Studio 主进程：首个可见窗口 138.3ms（不是首帧渲染），聚焦/非聚焦工作集约 52.21/52.30 MiB，CPU 相当于单逻辑核心的 0.823%/0.514%，正常关闭 40.8ms，退出码 0。不是实际用户设备或真实工作负载的性能保证。

仍不宣称支持原生协议未提供的独立 Agent 暂停/复活/重试、MCP 单服务实时 PID 或启停、严格认证逆操作，以及普通模式上游可能的明文凭据回退；大文件与二进制仅有限只读观察，不可恢复。用户 IDE GUI、实际中文 IME、多物理 DPI、macOS 和商业账号尚未完成真实用户设备验收。
